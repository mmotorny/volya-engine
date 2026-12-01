// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! Platform-free WebXR pose conversions, off-centre eye projections,
//! stationary theatre-quad placement and controller-ray picking
//! (docs/architecture/vr.md).
//!
//! Engine world space is metres, `+y` up, left-handed (`+z` forward;
//! docs/behavior/world-coordinates.md §1). WebXR poses are metres, `+y` up,
//! right-handed (`-z` forward; W3C WebXR Device API §4).

use crate::world::{Mat4, frustum_planes, multiply, push_mat};

/// Theatre screen width in metres (`4:3` at `1024 × 768`).
pub const THEATRE_WIDTH: f32 = 1.6;
/// Theatre screen height in metres.
pub const THEATRE_HEIGHT: f32 = 1.2;
/// Distance from the viewer's initial head pose to the theatre quad, metres.
pub const THEATRE_DISTANCE: f32 = 1.8;

/// Logical UI screen dimensions (`1024 × 768`) mapped onto the theatre quad for
/// quad placement and controller-ray hit-testing.
pub const UI_WIDTH: f32 = 1024.0;
pub const UI_HEIGHT: f32 = 768.0;

/// Offscreen colour-target dimensions (`1600 × 1200`, `4:3`) for rendering the
/// world-space UI quad with `_1600` high-DPI fonts and trilinear mipmaps
/// (docs/architecture/vr.md §World-space UI).
pub const XR_UI_TARGET_WIDTH: u32 = 1600;
pub const XR_UI_TARGET_HEIGHT: u32 = 1200;

/// Near and far clip planes for theatre-space rendering, metres.
pub const XR_NEAR: f32 = 0.05;
pub const XR_FAR: f32 = 50.0;
/// Default near clip plane for stereo world rendering in XR (`0.1 m` for close
/// objects; docs/architecture/vr.md §Stereo rendering).
pub const XR_WORLD_NEAR: f32 = 0.1;

/// Conservative outward margin applied to the enclosing head frustum's tangents
/// and near/far bounds so boundary points of either eye's frustum stay strictly
/// inside after single-precision view-projection transforms.
const ENCLOSING_MARGIN: f32 = 1e-3;

/// Distance ahead of `targetRaySpace`'s origin where the drawn controller beam begins, metres.
pub const RAY_START_OFFSET: f32 = 0.05;
/// Drawn length of the controller beam when the ray misses the theatre quad, metres.
pub const RAY_MISS_LENGTH: f32 = 2.5;
/// Half-width of the 3D controller beam ribbon, metres.
pub const RAY_HALF_WIDTH: f32 = 0.004;

/// Horizontal UV margin (`4` texels of `1600 × 1200`) added around each
/// translucent HUD sub-quad so bilinear/trilinear mip sampling never clips an edge.
pub const HUD_UV_MARGIN_X: f32 = 4.0 / XR_UI_TARGET_WIDTH as f32;
/// Vertical UV margin (`4` texels of `1600 × 1200`) added around each
/// translucent HUD sub-quad.
pub const HUD_UV_MARGIN_Y: f32 = 4.0 / XR_UI_TARGET_HEIGHT as f32;
/// Maximum disjoint 3D sub-quads emitted for the translucent XR HUD.
pub const MAX_HUD_SUBQUADS: usize = 8;

/// Bytes per XR vertex (`position: [f32; 3]`, `uv: [f32; 2]`, `color: [u8; 4]`).
pub const XR_VERTEX_BYTES: u64 = 24;
/// Maximum vertices emitted per eye (`MAX_HUD_SUBQUADS * 6` quad + `6` beam = `54`).
pub const XR_MAX_VERTICES: u64 = (MAX_HUD_SUBQUADS as u64 + 1) * 6;
/// Uniform buffer size (`view_projection: Mat4`, `view_projection_right: Mat4`).
pub const XR_UNIFORM_BYTES: u64 = 128;

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn add(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn scale(a: [f32; 3], s: f32) -> [f32; 3] {
    [a[0] * s, a[1] * s, a[2] * s]
}

fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn normalize(v: [f32; 3]) -> Option<[f32; 3]> {
    let len2 = dot(v, v);
    if !len2.is_finite() || len2 <= 1e-12 {
        return None;
    }
    let inv = 1.0 / len2.sqrt();
    Some([v[0] * inv, v[1] * inv, v[2] * inv])
}

fn normalize_quat([x, y, z, w]: [f32; 4]) -> [f32; 4] {
    let len2 = x * x + y * y + z * z + w * w;
    if !len2.is_finite() || len2 <= 1e-12 {
        return [0.0, 0.0, 0.0, 1.0];
    }
    let inv = 1.0 / len2.sqrt();
    [x * inv, y * inv, z * inv, w * inv]
}

fn rotate_vec([qx, qy, qz, qw]: [f32; 4], v: [f32; 3]) -> [f32; 3] {
    let qv = [qx, qy, qz];
    let t = scale(cross(qv, v), 2.0);
    add(add(v, scale(t, qw)), cross(qv, t))
}

fn mul_quat([ax, ay, az, aw]: [f32; 4], [bx, by, bz, bw]: [f32; 4]) -> [f32; 4] {
    normalize_quat([
        aw * bx + ax * bw + ay * bz - az * by,
        aw * by - ax * bz + ay * bw + az * bx,
        aw * bz + ax * by - ay * bx + az * bw,
        aw * bw - ax * bx - ay * by - az * bz,
    ])
}

/// A rigid pose in engine left-handed coordinates (`+x` right, `+y` up, `+z` forward, metres).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    pub position: [f32; 3],
    /// Unit quaternion `[qx, qy, qz, qw]`.
    pub orientation: [f32; 4],
}

impl Default for Pose {
    fn default() -> Self {
        Self {
            position: [0.0, 0.0, 0.0],
            orientation: [0.0, 0.0, 0.0, 1.0],
        }
    }
}

impl Pose {
    /// Converts a WebXR right-handed `XRRigidTransform` (`+y` up, `-z` forward)
    /// into engine left-handed space (`+y` up, `+z` forward): `(x, y, -z)` and
    /// `(-qx, -qy, qz, qw)` (docs/architecture/vr.md §Stereo rendering).
    pub fn from_webxr(position: [f32; 3], orientation: [f32; 4]) -> Self {
        Self {
            position: [position[0], position[1], -position[2]],
            orientation: normalize_quat([
                -orientation[0],
                -orientation[1],
                orientation[2],
                orientation[3],
            ]),
        }
    }

    /// Converts an engine left-handed pose back to WebXR right-handed coordinates.
    pub fn to_webxr(self) -> ([f32; 3], [f32; 4]) {
        let q = normalize_quat(self.orientation);
        (
            [self.position[0], self.position[1], -self.position[2]],
            [-q[0], -q[1], q[2], q[3]],
        )
    }

    /// Stage origin pose at `feet` rotated horizontally by `yaw` radians around `+y`
    /// (`yaw = 0` faces `+z`, positive `yaw` turns right toward `+x`).
    pub fn from_feet_yaw(feet: [f32; 3], yaw: f32) -> Self {
        let (sy, cy) = (yaw * 0.5).sin_cos();
        Self {
            position: feet,
            orientation: [0.0, sy, 0.0, cy],
        }
    }

    /// Transforms a stage-local pose `local` by this stage-to-world pose (`self · local`).
    pub fn transform_pose(self, local: Self) -> Self {
        Self {
            position: add(self.position, rotate_vec(self.orientation, local.position)),
            orientation: mul_quat(self.orientation, local.orientation),
        }
    }

    /// Unit `+x` right axis in engine space.
    pub fn right(self) -> [f32; 3] {
        rotate_vec(self.orientation, [1.0, 0.0, 0.0])
    }

    /// Unit `+y` up axis in engine space.
    pub fn up(self) -> [f32; 3] {
        rotate_vec(self.orientation, [0.0, 1.0, 0.0])
    }

    /// Unit `+z` forward axis in engine space (corresponds to WebXR `-z`).
    pub fn forward(self) -> [f32; 3] {
        rotate_vec(self.orientation, [0.0, 0.0, 1.0])
    }

    /// Unit horizontal facing (`y = 0`) in engine space, recovering facing from
    /// [`Pose::up`] when looking straight up or down.
    pub fn horizontal_forward(self) -> [f32; 3] {
        let f = self.forward();
        normalize([f[0], 0.0, f[2]])
            .or_else(|| {
                let u = self.up();
                let sign = if f[1] >= 0.0 { -1.0 } else { 1.0 };
                normalize([u[0] * sign, 0.0, u[2] * sign])
            })
            .unwrap_or([0.0, 0.0, 1.0])
    }

    /// Horizontal yaw in radians (`0` faces `+z`, positive turns right toward `+x`).
    pub fn horizontal_yaw(self) -> f32 {
        let f = self.horizontal_forward();
        f[0].atan2(f[2])
    }

    /// Row-vector view matrix (`docs/behavior/view-projection.md` §1.1)
    /// preserving full 6DoF roll.
    pub fn view_matrix(self) -> Mat4 {
        let r = self.right();
        let u = self.up();
        let d = self.forward();
        let e = self.position;
        [
            [r[0], u[0], d[0], 0.0],
            [r[1], u[1], d[1], 0.0],
            [r[2], u[2], d[2], 0.0],
            [-dot(e, r), -dot(e, u), -dot(e, d), 1.0],
        ]
    }
}

/// Signed tangent half-angles `(left, right, up, down)` of an asymmetric `XRView` frustum.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FovTangents {
    pub left: f32,
    pub right: f32,
    pub up: f32,
    pub down: f32,
}

impl FovTangents {
    /// Extracts signed tangent half-angles from WebXR's column-major OpenGL
    /// `XRView.projectionMatrix`.
    pub fn from_webxr_projection(m: &[f32; 16]) -> Option<Self> {
        if !m.iter().all(|v| v.is_finite()) || m[0].abs() <= 1e-6 || m[5].abs() <= 1e-6 {
            return None;
        }
        let left = (m[8] - 1.0) / m[0];
        let right = (m[8] + 1.0) / m[0];
        let down = (m[9] - 1.0) / m[5];
        let up = (m[9] + 1.0) / m[5];
        if right <= left || up <= down {
            return None;
        }
        Some(Self {
            left,
            right,
            up,
            down,
        })
    }

    /// Vertical field of view spanned by `(down .. up)`, degrees.
    pub fn fov_y_degrees(self) -> f32 {
        (self.up.atan() - self.down.atan()).to_degrees()
    }

    /// Left-handed row-vector off-centre projection (`z/w` in `0 … 1`;
    /// docs/architecture/vr.md §Stereo rendering).
    pub fn projection_matrix(self, near: f32, far: f32) -> Mat4 {
        let w = self.right - self.left;
        let h = self.up - self.down;
        let d = far - near;
        [
            [2.0 / w, 0.0, 0.0, 0.0],
            [0.0, 2.0 / h, 0.0, 0.0],
            [
                -(self.right + self.left) / w,
                -(self.up + self.down) / h,
                far / d,
                1.0,
            ],
            [0.0, 0.0, -near * far / d, 0.0],
        ]
    }
}

/// Stationary world-space theatre screen (`1.6 m × 1.2 m` at `1.8 m` ahead of
/// the viewer's initial horizontal yaw and eye height).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TheatreQuad {
    pub center: [f32; 3],
    /// Unit horizontal axis pointing right across the screen as seen by the viewer.
    pub right: [f32; 3],
    /// Unit vertical axis (`+y` up).
    pub up: [f32; 3],
    /// Unit horizontal axis pointing from the viewer into the screen.
    pub forward: [f32; 3],
    pub width: f32,
    pub height: f32,
}

impl TheatreQuad {
    /// Places a level `width × height` quad `distance` metres ahead of `viewer`'s
    /// horizontal yaw at `viewer.position[1]` eye height.
    pub fn anchor_sized(viewer: Pose, width: f32, height: f32, distance: f32) -> Self {
        let forward = viewer.horizontal_forward();
        let up = [0.0, 1.0, 0.0];
        let right = [forward[2], 0.0, -forward[0]];
        let center = add(viewer.position, scale(forward, distance));
        Self {
            center,
            right,
            up,
            forward,
            width,
            height,
        }
    }

    /// Places the standard `1.6 m × 1.2 m` theatre quad `1.8 m` ahead of `viewer`.
    pub fn anchor(viewer: Pose) -> Self {
        Self::anchor_sized(viewer, THEATRE_WIDTH, THEATRE_HEIGHT, THEATRE_DISTANCE)
    }

    /// Corners `[top_left, top_right, bottom_left, bottom_right]` in engine metres.
    pub fn corners(&self) -> [[f32; 3]; 4] {
        self.subquad_corners(UvRect::FULL)
    }

    /// 3D corners `[top_left, top_right, bottom_left, bottom_right]` of normalized
    /// sub-rectangle `rect` (`[0, 1]²`, `+u` right, `+v` down) on this quad.
    pub fn subquad_corners(&self, rect: UvRect) -> [[f32; 3]; 4] {
        let point = |u: f32, v: f32| {
            let dx = scale(self.right, (u - 0.5) * self.width);
            let dy = scale(self.up, (0.5 - v) * self.height);
            add(add(self.center, dx), dy)
        };
        [
            point(rect.u0, rect.v0),
            point(rect.u1, rect.v0),
            point(rect.u0, rect.v1),
            point(rect.u1, rect.v1),
        ]
    }
}

/// Normalized `[u0, v0, u1, v1]` sub-rectangle (`[0, 1]²`, `+u` right, `+v` down)
/// of a [`TheatreQuad`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UvRect {
    pub u0: f32,
    pub v0: f32,
    pub u1: f32,
    pub v1: f32,
}

impl UvRect {
    /// Full `[0, 1]²` quad.
    pub const FULL: Self = Self {
        u0: 0.0,
        v0: 0.0,
        u1: 1.0,
        v1: 1.0,
    };

    pub const fn new(u0: f32, v0: f32, u1: f32, v1: f32) -> Self {
        Self { u0, v0, u1, v1 }
    }

    pub fn area(self) -> f32 {
        (self.u1 - self.u0).max(0.0) * (self.v1 - self.v0).max(0.0)
    }

    pub fn overlaps_or_touches(self, other: Self) -> bool {
        self.u0 <= other.u1 && other.u0 <= self.u1 && self.v0 <= other.v1 && other.v0 <= self.v1
    }

    pub fn union(self, other: Self) -> Self {
        Self {
            u0: self.u0.min(other.u0),
            v0: self.v0.min(other.v0),
            u1: self.u1.max(other.u1),
            v1: self.v1.max(other.v1),
        }
    }
}

/// Returns the clipped `[x0, y0, x1, y1]` UI-space bounding box in `[0..UI_WIDTH, 0..UI_HEIGHT]`
/// of a [`crate::Quad`]'s geometry, or `None` when completely transparent (`alpha == 0`),
/// degenerate, or outside the `1024 × 768` UI screen.
pub fn hud_quad_bounds(
    rect: crate::Rect,
    corners: Option<[[f32; 2]; 4]>,
    color: [u8; 4],
    corner_colors: Option<[[u8; 4]; 4]>,
) -> Option<[f32; 4]> {
    let transparent = match corner_colors {
        Some(cc) => cc.iter().all(|c| c[3] == 0),
        None => color[3] == 0,
    };
    if transparent {
        return None;
    }
    let (x0, y0, x1, y1) = match corners {
        Some(pts) => {
            if !pts.iter().all(|p| p[0].is_finite() && p[1].is_finite()) {
                return None;
            }
            let x0 = pts.iter().map(|p| p[0]).fold(f32::INFINITY, f32::min);
            let x1 = pts.iter().map(|p| p[0]).fold(f32::NEG_INFINITY, f32::max);
            let y0 = pts.iter().map(|p| p[1]).fold(f32::INFINITY, f32::min);
            let y1 = pts.iter().map(|p| p[1]).fold(f32::NEG_INFINITY, f32::max);
            (x0, y0, x1, y1)
        }
        None => {
            if !(rect.x.is_finite()
                && rect.y.is_finite()
                && rect.width.is_finite()
                && rect.height.is_finite())
            {
                return None;
            }
            let bx = rect.x + rect.width;
            let by = rect.y + rect.height;
            (
                rect.x.min(bx),
                rect.y.min(by),
                rect.x.max(bx),
                rect.y.max(by),
            )
        }
    };
    let cx0 = x0.max(0.0);
    let cy0 = y0.max(0.0);
    let cx1 = x1.min(UI_WIDTH);
    let cy1 = y1.min(UI_HEIGHT);
    (cx1 > cx0 && cy1 > cy0).then_some([cx0, cy0, cx1, cy1])
}

fn merge_overlapping_uv_rects(rects: &mut Vec<UvRect>) {
    loop {
        let mut merged_any = false;
        let mut i = 0;
        while i < rects.len() {
            let mut j = i + 1;
            while j < rects.len() {
                if rects[i].overlaps_or_touches(rects[j]) {
                    rects[i] = rects[i].union(rects[j]);
                    rects.swap_remove(j);
                    merged_any = true;
                } else {
                    j += 1;
                }
            }
            i += 1;
        }
        if !merged_any {
            break;
        }
    }
}

/// Converts clipped `[x0, y0, x1, y1]` UI-space rects (`1024 × 768`) into at most
/// [`MAX_HUD_SUBQUADS`] strictly disjoint normalized [`UvRect`]s expanded by
/// `4 / 1600` horizontally and `4 / 1200` vertically.
pub fn cluster_hud_ui_rects(ui_bounds: &[[f32; 4]]) -> Vec<UvRect> {
    let mut rects: Vec<UvRect> = ui_bounds
        .iter()
        .filter_map(|&[x0, y0, x1, y1]| {
            let cx0 = x0.max(0.0);
            let cy0 = y0.max(0.0);
            let cx1 = x1.min(UI_WIDTH);
            let cy1 = y1.min(UI_HEIGHT);
            if !(cx1 > cx0 && cy1 > cy0) {
                return None;
            }
            Some(UvRect {
                u0: (cx0 / UI_WIDTH - HUD_UV_MARGIN_X).clamp(0.0, 1.0),
                v0: (cy0 / UI_HEIGHT - HUD_UV_MARGIN_Y).clamp(0.0, 1.0),
                u1: (cx1 / UI_WIDTH + HUD_UV_MARGIN_X).clamp(0.0, 1.0),
                v1: (cy1 / UI_HEIGHT + HUD_UV_MARGIN_Y).clamp(0.0, 1.0),
            })
        })
        .collect();

    merge_overlapping_uv_rects(&mut rects);

    while rects.len() > MAX_HUD_SUBQUADS {
        let mut best_pair = (0usize, 1usize);
        let mut best_cost = f32::INFINITY;
        for i in 0..rects.len() {
            for j in (i + 1)..rects.len() {
                let u = rects[i].union(rects[j]);
                let cost = u.area() - rects[i].area() - rects[j].area();
                if cost < best_cost {
                    best_cost = cost;
                    best_pair = (i, j);
                }
            }
        }
        let (i, j) = best_pair;
        rects[i] = rects[i].union(rects[j]);
        rects.swap_remove(j);
        merge_overlapping_uv_rects(&mut rects);
    }

    rects.sort_by(|a, b| a.v0.total_cmp(&b.v0).then_with(|| a.u0.total_cmp(&b.u0)));
    rects
}

/// Computes tight, pairwise-disjoint normalized [`UvRect`]s (`<= 8`) covering
/// the visible translucent HUD `quads`.
pub fn hud_uv_rects(quads: &[crate::Quad]) -> Vec<UvRect> {
    let mut bounds = Vec::with_capacity(quads.len());
    for q in quads {
        if let Some(b) = hud_quad_bounds(q.rect, q.corners, q.color, q.corner_colors) {
            bounds.push(b);
        }
    }
    cluster_hud_ui_rects(&bounds)
}

/// Active controller's pointing ray in engine coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ControllerRay {
    pub origin: [f32; 3],
    /// Unit ray direction.
    pub direction: [f32; 3],
}

impl ControllerRay {
    /// Builds a ray from an engine-space `targetRaySpace` pose.
    pub fn from_pose(pose: Pose) -> Self {
        let direction = normalize(pose.forward()).unwrap_or([0.0, 0.0, 1.0]);
        Self {
            origin: pose.position,
            direction,
        }
    }
}

/// Intersection of a controller ray with the plane of a [`TheatreQuad`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct QuadHit {
    /// Ray parameter `t > 0` (`origin + direction * distance`).
    pub distance: f32,
    /// 3D hit point on the quad plane in engine metres.
    pub point: [f32; 3],
    /// Unclamped normalized quad coordinates (`[0, 1]²` lies on the quad).
    pub uv: [f32; 2],
    /// Whether the hit falls inside the quad's `width × height` bounds.
    pub inside: bool,
    /// Unclamped `1024 × 768` UI coordinates (`+x` right, `+y` down).
    pub ui: [f32; 2],
    /// Clamped `1024 × 768` UI coordinates within `[0, 1024) × [0, 768)`.
    pub clamped_ui: [f32; 2],
}

/// Intersects `origin + t * direction` (`t > 0`, front-facing) with `quad`.
pub fn ray_intersect_quad(
    origin: [f32; 3],
    direction: [f32; 3],
    quad: &TheatreQuad,
) -> Option<QuadHit> {
    let dir = normalize(direction)?;
    let denom = dot(dir, quad.forward);
    if denom <= 1e-6 {
        return None;
    }
    let distance = dot(sub(quad.center, origin), quad.forward) / denom;
    if !distance.is_finite() || distance <= 0.0 {
        return None;
    }
    let point = add(origin, scale(dir, distance));
    let rel = sub(point, quad.center);
    let u = dot(rel, quad.right) / quad.width + 0.5;
    let v = 0.5 - dot(rel, quad.up) / quad.height;
    let inside = (0.0..=1.0).contains(&u) && (0.0..=1.0).contains(&v);
    let ui = [u * UI_WIDTH, v * UI_HEIGHT];
    // Keep clamped coordinates strictly inside `(0..UI_WIDTH)` × `(0..UI_HEIGHT)`
    // so edge clicks pass half-open picture bounds checks.
    let max_x = UI_WIDTH - 1e-3;
    let max_y = UI_HEIGHT - 1e-3;
    let clamped_ui = [
        (u.clamp(0.0, 1.0) * UI_WIDTH).min(max_x),
        (v.clamp(0.0, 1.0) * UI_HEIGHT).min(max_y),
    ];
    Some(QuadHit {
        distance,
        point,
        uv: [u, v],
        inside,
        ui,
        clamped_ui,
    })
}

/// One eye's view, projection and `XRWebGLLayer` viewport for an XR frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct XrEyeView {
    pub eye: [f32; 3],
    pub view: Mat4,
    pub projection: Mat4,
    /// `[x, y, width, height]` in `XRWebGLLayer.framebuffer` pixels.
    pub viewport: [i32; 4],
}

impl XrEyeView {
    /// Builds a reference-space eye view from a parsed [`StereoEyeInput`].
    pub fn from_input(input: StereoEyeInput) -> Self {
        Self {
            eye: input.pose.position,
            view: input.pose.view_matrix(),
            projection: input.fov.projection_matrix(XR_NEAR, XR_FAR),
            viewport: input.viewport,
        }
    }

    /// Builds an eye view from WebXR's `XRView.transform` (position + quaternion
    /// in `local` space) and column-major `XRView.projectionMatrix`.
    pub fn from_webxr(
        position: [f32; 3],
        orientation: [f32; 4],
        projection_col_major: &[f32; 16],
        viewport: [i32; 4],
    ) -> Option<Self> {
        Some(Self::from_input(StereoEyeInput::from_webxr(
            position,
            orientation,
            projection_col_major,
            viewport,
        )?))
    }

    /// Packed uniform bytes (`view · projection` in both eye slots, 128 bytes).
    pub fn uniform_bytes(&self) -> Vec<u8> {
        Self::multiview_uniform_bytes(self, self)
    }

    /// Packed uniform bytes (`left` in slot 0, `right` in slot 1; 128 bytes)
    /// for single-pass stereo `vs_xr_mv`.
    pub fn multiview_uniform_bytes(left: &Self, right: &Self) -> Vec<u8> {
        let mut out = Vec::with_capacity(XR_UNIFORM_BYTES as usize);
        push_mat(&mut out, &multiply(&left.view, &left.projection));
        push_mat(&mut out, &multiply(&right.view, &right.projection));
        debug_assert_eq!(out.len(), XR_UNIFORM_BYTES as usize);
        out
    }
}

/// Per-eye pose, asymmetric tangent half-angles and destination viewport before
/// building projections for a level's `(near, far)` clip planes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StereoEyeInput {
    pub pose: Pose,
    pub fov: FovTangents,
    /// `[x, y, width, height]` in `XRWebGLLayer.framebuffer` pixels.
    pub viewport: [i32; 4],
}

impl StereoEyeInput {
    /// Converts a WebXR `XRView` (`transform` position + quaternion in right-handed
    /// space, column-major OpenGL `projectionMatrix`, and `XRWebGLLayer` viewport)
    /// into engine left-handed space.
    pub fn from_webxr(
        position: [f32; 3],
        orientation: [f32; 4],
        projection_col_major: &[f32; 16],
        viewport: [i32; 4],
    ) -> Option<Self> {
        Some(Self {
            pose: Pose::from_webxr(position, orientation),
            fov: FovTangents::from_webxr_projection(projection_col_major)?,
            viewport,
        })
    }
}

/// One eye's world-space camera, off-centre projection and destination viewport
/// for stereo world rendering (docs/architecture/vr.md §Stereo rendering).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EyeView {
    pub eye: [f32; 3],
    pub forward: [f32; 3],
    pub fov_y_degrees: f32,
    pub view: Mat4,
    pub projection: Mat4,
    pub view_projection: Mat4,
    /// `[x, y, width, height]` in `XRWebGLLayer.framebuffer` pixels.
    pub viewport: [i32; 4],
}

impl EyeView {
    /// Builds an eye view for `(near, far)` clip planes in engine world space.
    pub fn new(pose: Pose, fov: FovTangents, near: f32, far: f32, viewport: [i32; 4]) -> Self {
        let view = pose.view_matrix();
        let projection = fov.projection_matrix(near, far);
        let view_projection = multiply(&view, &projection);
        Self {
            eye: pose.position,
            forward: pose.forward(),
            fov_y_degrees: fov.fov_y_degrees(),
            view,
            projection,
            view_projection,
            viewport,
        }
    }

    /// Viewport dimensions `(width, height)` clamped to non-negative integers.
    pub fn viewport_size(&self) -> (u32, u32) {
        (
            self.viewport[2].max(0) as u32,
            self.viewport[3].max(0) as u32,
        )
    }
}

/// Enclosing head camera/frustum and per-eye [`EyeView`]s for single-pass stereo
/// world visibility and two-pass stereo world drawing
/// (docs/architecture/vr.md §Stereo rendering).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StereoViews {
    /// Viewer head pose in engine left-handed world space (including 6DoF roll).
    pub head: Pose,
    /// Enclosing tangent half-angles in `head` space.
    pub head_fov: FovTangents,
    /// Conservative vertical FoV in degrees (`min` of the two eyes' vertical FoVs
    /// so screen-space size thresholds never cull what either eye keeps).
    pub fov_y_degrees: f32,
    /// Shared single-eye offscreen target dimensions `(max(w0, w1), max(h0, h1))`.
    pub target_size: (u32, u32),
    /// `head.view_matrix()`.
    pub view: Mat4,
    /// Off-centre projection in `head` space strictly enclosing every point in
    /// either eye's `[near, far]` frustum.
    pub projection: Mat4,
    /// `view · projection`.
    pub view_projection: Mat4,
    /// Normalised frustum planes `(a, b, c, d)` (`a·x + b·y + c·z + d >= 0` inside)
    /// of `view_projection`: `[left, right, bottom, top, near, far]`.
    pub planes: [[f32; 4]; 6],
    /// Left and right eye views.
    pub eyes: [EyeView; 2],
}

impl StereoViews {
    /// Builds stereo [`EyeView`]s and a single conservative enclosing head frustum
    /// from `head` and `eyes` across `[near, far]`.
    ///
    /// Because both each eye's frustum and the head's frustum are convex polyhedra
    /// bounded by linear half-spaces, projecting all 16 eye-frustum corners (`2`
    /// eyes × `{near, far}` × `4` tangent corners) into `head` space and taking the
    /// widened tangent/depth extrema guarantees that every point inside either
    /// eye's `[near, far]` frustum lies strictly inside the enclosing head frustum,
    /// across asymmetric FoVs, baseline offsets (IPD, vertical, depth), slight eye
    /// cant angles, and full 6DoF head yaw/pitch/roll.
    pub fn new(head: Pose, eyes: [StereoEyeInput; 2], near: f32, far: f32) -> Option<Self> {
        if !near.is_finite() || !far.is_finite() || near <= 1e-4 || far <= near {
            return None;
        }
        let r_h = head.right();
        let u_h = head.up();
        let f_h = head.forward();

        let mut min_tx = f32::INFINITY;
        let mut max_tx = f32::NEG_INFINITY;
        let mut min_ty = f32::INFINITY;
        let mut max_ty = f32::NEG_INFINITY;
        let mut min_z = near;
        let mut max_z = far;

        for input in &eyes {
            if input.fov.right <= input.fov.left || input.fov.up <= input.fov.down {
                return None;
            }
            let r_e = input.pose.right();
            let u_e = input.pose.up();
            let f_e = input.pose.forward();
            for z_e in [near, far] {
                for tx in [input.fov.left, input.fov.right] {
                    for ty in [input.fov.down, input.fov.up] {
                        let ray = add(add(scale(r_e, tx), scale(u_e, ty)), f_e);
                        let world_pt = add(input.pose.position, scale(ray, z_e));
                        let rel = sub(world_pt, head.position);
                        let hx = dot(rel, r_h);
                        let hy = dot(rel, u_h);
                        let hz = dot(rel, f_h);
                        if !hz.is_finite() || hz <= 1e-4 {
                            return None;
                        }
                        let tx_h = hx / hz;
                        let ty_h = hy / hz;
                        min_tx = min_tx.min(tx_h);
                        max_tx = max_tx.max(tx_h);
                        min_ty = min_ty.min(ty_h);
                        max_ty = max_ty.max(ty_h);
                        min_z = min_z.min(hz);
                        max_z = max_z.max(hz);
                    }
                }
            }
        }

        let head_fov = FovTangents {
            left: min_tx - ENCLOSING_MARGIN,
            right: max_tx + ENCLOSING_MARGIN,
            down: min_ty - ENCLOSING_MARGIN,
            up: max_ty + ENCLOSING_MARGIN,
        };
        let head_near = (min_z * (1.0 - ENCLOSING_MARGIN)).max(1e-4);
        let head_far = max_z * (1.0 + ENCLOSING_MARGIN);
        if head_far <= head_near {
            return None;
        }

        let built_eyes = eyes.map(|e| EyeView::new(e.pose, e.fov, near, far, e.viewport));
        let (w0, h0) = built_eyes[0].viewport_size();
        let (w1, h1) = built_eyes[1].viewport_size();
        let target_size = (w0.max(w1).max(1), h0.max(h1).max(1));
        let fov_y_degrees = built_eyes[0]
            .fov_y_degrees
            .min(built_eyes[1].fov_y_degrees)
            .max(1.0);
        let view = head.view_matrix();
        let projection = head_fov.projection_matrix(head_near, head_far);
        let view_projection = multiply(&view, &projection);
        let planes = frustum_planes(&view_projection);

        Some(Self {
            head,
            head_fov,
            fov_y_degrees,
            target_size,
            view,
            projection,
            view_projection,
            planes,
            eyes: built_eyes,
        })
    }
}

fn push_vertex(out: &mut Vec<u8>, pos: [f32; 3], uv: [f32; 2], color: [u8; 4]) {
    for c in pos {
        out.extend_from_slice(&c.to_le_bytes());
    }
    for c in uv {
        out.extend_from_slice(&c.to_le_bytes());
    }
    out.extend_from_slice(&color);
}

fn push_quad(
    out: &mut Vec<u8>,
    [tl, tr, bl, br]: [[f32; 3]; 4],
    [[u0, v0], [u1, v1]]: [[f32; 2]; 2],
    color: [u8; 4],
) {
    push_vertex(out, tl, [u0, v0], color);
    push_vertex(out, bl, [u0, v1], color);
    push_vertex(out, tr, [u1, v0], color);
    push_vertex(out, tr, [u1, v0], color);
    push_vertex(out, bl, [u0, v1], color);
    push_vertex(out, br, [u1, v1], color);
}

/// Appends the theatre quad's 6 vertices and, when `ray` is present, the 3D
/// controller beam ribbon (terminating at `quad` on hit). Returns
/// `(quad_vertex_count, overlay_vertex_count)`.
pub fn theatre_vertices(
    quad: &TheatreQuad,
    eye: [f32; 3],
    ray: Option<ControllerRay>,
    out: &mut Vec<u8>,
) -> (u32, u32) {
    theatre_subquad_vertices(quad, &[UvRect::FULL], eye, ray, out)
}

/// Appends 6 vertices per sub-rectangle in `subquads` (up to
/// [`MAX_HUD_SUBQUADS`]) mapped linearly onto `quad`, followed by the 3D
/// controller beam ribbon (terminating at `quad` on hit) when `ray` is present.
/// Returns `(quad_vertex_count, overlay_vertex_count)`.
pub fn theatre_subquad_vertices(
    quad: &TheatreQuad,
    subquads: &[UvRect],
    eye: [f32; 3],
    ray: Option<ControllerRay>,
    out: &mut Vec<u8>,
) -> (u32, u32) {
    out.clear();
    let count = subquads.len().min(MAX_HUD_SUBQUADS);
    for &rect in &subquads[..count] {
        push_quad(
            out,
            quad.subquad_corners(rect),
            [[rect.u0, rect.v0], [rect.u1, rect.v1]],
            [255, 255, 255, 255],
        );
    }
    let quad_verts = (count * 6) as u32;
    let mut overlay = 0;
    if let Some(ray) = ray
        && let Some(dir) = normalize(ray.direction)
    {
        let hit = ray_intersect_quad(ray.origin, dir, quad).filter(|h| h.inside);
        let end_t = hit.map_or(RAY_MISS_LENGTH, |h| h.distance);
        if end_t > RAY_START_OFFSET {
            let start = add(ray.origin, scale(dir, RAY_START_OFFSET));
            let end = hit.map_or_else(|| add(ray.origin, scale(dir, RAY_MISS_LENGTH)), |h| h.point);
            let mid = scale(add(start, end), 0.5);
            let side_dir = normalize(cross(sub(mid, eye), dir))
                .or_else(|| normalize(cross([0.0, 1.0, 0.0], dir)))
                .unwrap_or([1.0, 0.0, 0.0]);
            let hw = scale(side_dir, RAY_HALF_WIDTH);
            push_quad(
                out,
                [sub(end, hw), add(end, hw), sub(start, hw), add(start, hw)],
                [[0.5, 0.5], [0.5, 0.5]],
                [160, 225, 255, 230],
            );
            overlay += 6;
        }
    }
    (quad_verts, overlay)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn approx3(a: [f32; 3], b: [f32; 3]) -> bool {
        (0..3).all(|i| (a[i] - b[i]).abs() < 1e-4)
    }

    fn approx4(a: [f32; 4], b: [f32; 4]) -> bool {
        (0..4).all(|i| (a[i] - b[i]).abs() < 1e-4)
    }

    fn apply_row(v: [f32; 4], m: &Mat4) -> [f32; 4] {
        std::array::from_fn(|c| (0..4).map(|k| v[k] * m[k][c]).sum())
    }

    /// Standard OpenGL column-major off-axis frustum (`XRView.projectionMatrix`).
    fn webxr_gl_frustum(l: f32, r: f32, d: f32, u: f32, n: f32, f: f32) -> [f32; 16] {
        let w = r - l;
        let h = u - d;
        let depth = f - n;
        [
            2.0 / w,
            0.0,
            0.0,
            0.0,
            0.0,
            2.0 / h,
            0.0,
            0.0,
            (r + l) / w,
            (u + d) / h,
            -(f + n) / depth,
            -1.0,
            0.0,
            0.0,
            -2.0 * f * n / depth,
            0.0,
        ]
    }

    #[test]
    fn pose_from_webxr_converts_handedness_and_round_trips() {
        // Identity WebXR viewer at `(0.2, 1.65, -0.4)` looking along WebXR `-z`.
        let pose = Pose::from_webxr([0.2, 1.65, -0.4], [0.0, 0.0, 0.0, 1.0]);
        assert!(approx3(pose.position, [0.2, 1.65, 0.4]));
        assert!(approx3(pose.right(), [1.0, 0.0, 0.0]));
        assert!(approx3(pose.up(), [0.0, 1.0, 0.0]));
        assert!(approx3(pose.forward(), [0.0, 0.0, 1.0]));

        let (xr_pos, xr_rot) = pose.to_webxr();
        assert!(approx3(xr_pos, [0.2, 1.65, -0.4]));
        assert!(approx4(xr_rot, [0.0, 0.0, 0.0, 1.0]));

        let s = std::f32::consts::FRAC_1_SQRT_2;
        // WebXR 90° right turn (`-90°` around `+y` in right-handed space: `qy = -s, qw = s`)
        // looks along `+x` in both coordinate systems.
        let yaw_right = Pose::from_webxr([0.0; 3], [0.0, -s, 0.0, s]);
        assert!(approx3(yaw_right.forward(), [1.0, 0.0, 0.0]));
        assert!(approx3(yaw_right.up(), [0.0, 1.0, 0.0]));
        assert!(approx3(yaw_right.right(), [0.0, 0.0, -1.0]));

        // WebXR 90° pitch up (`+90°` around `+x`: `qx = +s, qw = s`) looks along `+y`.
        let pitch_up = Pose::from_webxr([0.0; 3], [s, 0.0, 0.0, s]);
        assert!(approx3(pitch_up.forward(), [0.0, 1.0, 0.0]));
        assert!(approx3(pitch_up.right(), [1.0, 0.0, 0.0]));

        // WebXR 90° head tilt right (`-90°` around `+z`: `qz = -s, qw = s`) maps `+y` up to `+x`.
        let roll_right = Pose::from_webxr([0.0; 3], [0.0, 0.0, -s, s]);
        assert!(approx3(roll_right.forward(), [0.0, 0.0, 1.0]));
        assert!(approx3(roll_right.up(), [1.0, 0.0, 0.0]));

        // Stage composition (`from_feet_yaw` + `transform_pose`): stage at `(-246, -24, -135)`
        // facing `+x` (`yaw = +pi/2`) transforms a local viewer at `(0.1, 1.65, 0.3)` pitched up.
        let stage = Pose::from_feet_yaw([-246.0, -24.0, -135.0], std::f32::consts::FRAC_PI_2);
        assert!(approx3(stage.forward(), [1.0, 0.0, 0.0]));
        assert!(approx3(stage.right(), [0.0, 0.0, -1.0]));
        let local = Pose {
            position: [0.1, 1.65, 0.3],
            orientation: pitch_up.orientation,
        };
        let world = stage.transform_pose(local);
        assert!(approx3(world.position, [-245.7, -22.35, -135.1]));
        assert!(approx3(world.forward(), [0.0, 1.0, 0.0]));
        assert!(approx3(world.right(), [0.0, 0.0, -1.0]));
    }

    #[test]
    fn asymmetric_off_center_projection_matches_frustum_bounds() {
        // Left eye with wider outer (left) FoV than nasal (right) FoV, and asymmetric vertical FoV.
        let gl_proj = webxr_gl_frustum(-1.25, 0.85, -1.05, 0.95, 0.1, 100.0);
        let t = FovTangents::from_webxr_projection(&gl_proj).expect("valid projection");
        assert!(
            approx4([t.left, t.right, t.down, t.up], [-1.25, 0.85, -1.05, 0.95]),
            "tangents {t:?}"
        );

        let p = t.projection_matrix(0.1, 50.0);
        // Check frustum corners on the near (`z = 0.1`) and far (`z = 50.0`) planes.
        let near_tl = apply_row([-1.25 * 0.1, 0.95 * 0.1, 0.1, 1.0], &p);
        assert!(approx4(
            [
                near_tl[0] / near_tl[3],
                near_tl[1] / near_tl[3],
                near_tl[2] / near_tl[3],
                near_tl[3]
            ],
            [-1.0, 1.0, 0.0, 0.1]
        ));

        let far_br = apply_row([0.85 * 50.0, -1.05 * 50.0, 50.0, 1.0], &p);
        assert!(approx4(
            [
                far_br[0] / far_br[3],
                far_br[1] / far_br[3],
                far_br[2] / far_br[3],
                far_br[3]
            ],
            [1.0, -1.0, 1.0, 50.0]
        ));

        // Degenerate matrices are rejected cleanly.
        assert!(FovTangents::from_webxr_projection(&[0.0; 16]).is_none());
    }

    #[test]
    fn theatre_quad_locks_to_horizontal_yaw_and_eye_height() {
        // Viewer pitched down 30° and rolled 15° while facing 90° right (`+x` in engine space).
        // Quad must stay upright (`up = +y`) at `1.8 m` along `+x`, at viewer's `y = 1.62`.
        let yaw = std::f32::consts::FRAC_PI_2;
        let pitch = 0.5f32;
        let (sy, cy) = (yaw * 0.5).sin_cos();
        let (sp, cp) = (pitch * 0.5).sin_cos();
        // q = q_yaw * q_pitch in engine left-handed space.
        let q = [cy * sp, sy * cp, -sy * sp, cy * cp];
        let viewer = Pose {
            position: [0.3, 1.62, -0.5],
            orientation: normalize_quat(q),
        };
        let quad = TheatreQuad::anchor(viewer);
        assert!(approx3(quad.forward, [1.0, 0.0, 0.0]));
        assert!(approx3(quad.up, [0.0, 1.0, 0.0]));
        assert!(approx3(quad.right, [0.0, 0.0, -1.0]));
        assert!(approx3(quad.center, [0.3 + 1.8, 1.62, -0.5]));
        assert_eq!((quad.width, quad.height), (1.6, 1.2));

        let [tl, tr, bl, br] = quad.corners();
        // Facing `+x`, viewer's left is `+z` and viewer's right is `-z`.
        assert!(approx3(tl, [2.1, 1.62 + 0.6, -0.5 + 0.8]));
        assert!(approx3(tr, [2.1, 1.62 + 0.6, -0.5 - 0.8]));
        assert!(approx3(bl, [2.1, 1.62 - 0.6, -0.5 + 0.8]));
        assert!(approx3(br, [2.1, 1.62 - 0.6, -0.5 - 0.8]));
    }

    #[test]
    fn ray_intersect_quad_maps_center_corners_and_misses() {
        let viewer = Pose {
            position: [0.0, 1.65, 0.0],
            orientation: [0.0, 0.0, 0.0, 1.0],
        };
        let quad = TheatreQuad::anchor(viewer);

        // Straight ahead hits exact center `(512, 384)` at `t = 1.8 m`.
        let center = ray_intersect_quad([0.0, 1.65, 0.0], [0.0, 0.0, 1.0], &quad).unwrap();
        assert!(center.inside);
        assert!((center.distance - 1.8).abs() < 1e-5);
        assert!(approx3(center.point, [0.0, 1.65, 1.8]));
        assert!((center.ui[0] - 512.0).abs() < 1e-3 && (center.ui[1] - 384.0).abs() < 1e-3);

        // Aiming from right hand `(0.2, 1.3, 0.0)` at top-left corner `(-0.8, 2.25, 1.8)`.
        let tl_dir = sub([-0.8, 2.25, 1.8], [0.2, 1.3, 0.0]);
        let tl = ray_intersect_quad([0.2, 1.3, 0.0], tl_dir, &quad).unwrap();
        assert!(tl.inside);
        assert!(tl.ui[0].abs() < 1e-3 && tl.ui[1].abs() < 1e-3);

        // Aiming at bottom-right corner `(+0.8, 1.05, 1.8)`.
        let br_dir = sub([0.8, 1.05, 1.8], [0.2, 1.3, 0.0]);
        let br = ray_intersect_quad([0.2, 1.3, 0.0], br_dir, &quad).unwrap();
        assert!(br.inside);
        assert!((br.ui[0] - 1024.0).abs() < 1e-3 && (br.ui[1] - 768.0).abs() < 1e-3);
        assert!(br.clamped_ui[0] < 1024.0 && br.clamped_ui[1] < 768.0);

        // Aiming off to the right (`+1.2 m` at `z = 1.8`) reports `inside == false` and clamps UI x.
        let miss = ray_intersect_quad([0.0, 1.65, 0.0], [1.2, 0.0, 1.8], &quad).unwrap();
        assert!(!miss.inside);
        assert!(miss.ui[0] > 1024.0);
        assert!((miss.clamped_ui[0] - (1024.0 - 1e-3)).abs() < 1e-3);

        // Ray pointing away from the quad or starting past the quad returns `None`.
        assert!(ray_intersect_quad([0.0, 1.65, 0.0], [0.0, 0.0, -1.0], &quad).is_none());
        assert!(ray_intersect_quad([0.0, 1.65, 2.5], [0.0, 0.0, 1.0], &quad).is_none());

        // Vertex packing emits 6 quad vertices alone, and 12 (`6` quad + `6` beam,
        // with no hit square) on both quad hits and off-quad misses.
        let decode_vertex = |bytes: &[u8], idx: usize| -> ([f32; 3], [u8; 4]) {
            let base = idx * (XR_VERTEX_BYTES as usize);
            let pos = std::array::from_fn(|i| {
                f32::from_le_bytes(bytes[base + i * 4..base + (i + 1) * 4].try_into().unwrap())
            });
            let color: [u8; 4] = bytes[base + 20..base + 24].try_into().unwrap();
            (pos, color)
        };

        let mut buf = Vec::new();
        assert_eq!(
            theatre_vertices(&quad, viewer.position, None, &mut buf),
            (6, 0)
        );
        assert_eq!(buf.len() as u64, 6 * XR_VERTEX_BYTES);

        let hit_ray = ControllerRay {
            origin: [0.2, 1.3, 0.0],
            direction: [0.0, 0.0, 1.0],
        };
        let expected_hit = ray_intersect_quad(hit_ray.origin, hit_ray.direction, &quad).unwrap();
        assert!(expected_hit.inside);
        assert_eq!(
            theatre_vertices(&quad, viewer.position, Some(hit_ray), &mut buf),
            (6, 6)
        );
        assert_eq!(buf.len() as u64, 12 * XR_VERTEX_BYTES);
        for idx in 6..12 {
            let (pos, color) = decode_vertex(&buf, idx);
            assert_eq!(color, [160, 225, 255, 230]);
            assert!(pos[2] <= expected_hit.point[2] + 1e-5);
        }
        let (tl_hit, _) = decode_vertex(&buf, 6);
        let (bl_hit, _) = decode_vertex(&buf, 7);
        let (tr_hit, _) = decode_vertex(&buf, 8);
        let (br_hit, _) = decode_vertex(&buf, 11);
        assert!(approx3(scale(add(tl_hit, tr_hit), 0.5), expected_hit.point));
        assert!(approx3(
            scale(add(bl_hit, br_hit), 0.5),
            add(hit_ray.origin, scale(hit_ray.direction, RAY_START_OFFSET))
        ));

        let miss_ray = ControllerRay {
            origin: [0.2, 1.3, 0.0],
            direction: normalize([1.2, 0.0, 1.0]).unwrap(),
        };
        assert_eq!(
            theatre_vertices(&quad, viewer.position, Some(miss_ray), &mut buf),
            (6, 6)
        );
        assert_eq!(buf.len() as u64, 12 * XR_VERTEX_BYTES);
        let (tl_miss, _) = decode_vertex(&buf, 6);
        let (tr_miss, _) = decode_vertex(&buf, 8);
        assert!(approx3(
            scale(add(tl_miss, tr_miss), 0.5),
            add(miss_ray.origin, scale(miss_ray.direction, RAY_MISS_LENGTH))
        ));
    }

    fn quat_mul([ax, ay, az, aw]: [f32; 4], [bx, by, bz, bw]: [f32; 4]) -> [f32; 4] {
        normalize_quat([
            aw * bx + ax * bw + ay * bz - az * by,
            aw * by - ax * bz + ay * bw + az * bx,
            aw * bz + ax * by - ay * bx + az * bw,
            aw * bw - ax * bx - ay * by - az * bz,
        ])
    }

    fn euler_quat(yaw: f32, pitch: f32, roll: f32) -> [f32; 4] {
        let (sy, cy) = (yaw * 0.5).sin_cos();
        let (sp, cp) = (pitch * 0.5).sin_cos();
        let (sr, cr) = (roll * 0.5).sin_cos();
        let qy = [0.0, sy, 0.0, cy];
        let qp = [sp, 0.0, 0.0, cp];
        let qr = [0.0, 0.0, sr, cr];
        quat_mul(quat_mul(qy, qp), qr)
    }

    #[test]
    fn off_center_left_handed_projection_properties() {
        let fov = FovTangents {
            left: -1.30,
            right: 0.82,
            up: 1.05,
            down: -1.18,
        };
        let (near, far) = (XR_WORLD_NEAR, 280.0);
        let p = fov.projection_matrix(near, far);

        // Row-vector left-handed projection: `w = +z`, optical centre offset in row 2.
        assert_eq!(p[2][3], 1.0);
        assert_eq!(p[3][3], 0.0);
        let want_cx = -(fov.right + fov.left) / (fov.right - fov.left);
        let want_cy = -(fov.up + fov.down) / (fov.up - fov.down);
        assert!((p[2][0] - want_cx).abs() < 1e-6);
        assert!((p[2][1] - want_cy).abs() < 1e-6);

        // Optical axis `(0, 0, z)` maps to `(want_cx, want_cy)` at every depth, with
        // `z/w = 0` on `near` and `z/w = 1` on `far`.
        for (z, want_ndc_z) in [
            (near, 0.0),
            (1.0, (1.0 - near) / (far - near) * far),
            (far, 1.0),
        ] {
            let c = apply_row([0.0, 0.0, z, 1.0], &p);
            assert!((c[3] - z).abs() < 1e-5);
            assert!((c[0] / c[3] - want_cx).abs() < 1e-5);
            assert!((c[1] / c[3] - want_cy).abs() < 1e-5);
            let expected_z = if z == 1.0 {
                (far / (far - near)) - (near * far / (far - near)) / z
            } else {
                want_ndc_z
            };
            assert!((c[2] / c[3] - expected_z).abs() < 1e-5);
        }

        // Symmetric 90° vertical FoV (`up = 1, down = -1`) reports 90°.
        let sym = FovTangents {
            left: -1.0,
            right: 1.0,
            up: 1.0,
            down: -1.0,
        };
        assert!((sym.fov_y_degrees() - 90.0).abs() < 1e-4);
    }

    #[test]
    fn enclosing_head_frustum_strictly_contains_both_asymmetric_rolled_eye_frustums() {
        let near = XR_WORLD_NEAR;
        let far = 300.0;
        let left_fov = FovTangents {
            left: -1.28,
            right: 0.84,
            up: 0.96,
            down: -1.14,
        };
        let right_fov = FovTangents {
            left: -0.84,
            right: 1.28,
            up: 0.98,
            down: -1.12,
        };

        // 1. Canonical parallel-eye baseline (`±ipd/2`): verify analytical widened tangents.
        let ipd = 0.064f32;
        let head0 = Pose {
            position: [12.5, 1.65, -8.2],
            orientation: [0.0, 0.0, 0.0, 1.0],
        };
        let parallel = StereoViews::new(
            head0,
            [
                StereoEyeInput {
                    pose: Pose {
                        position: [
                            head0.position[0] - ipd * 0.5,
                            head0.position[1],
                            head0.position[2],
                        ],
                        orientation: head0.orientation,
                    },
                    fov: left_fov,
                    viewport: [0, 0, 1680, 1760],
                },
                StereoEyeInput {
                    pose: Pose {
                        position: [
                            head0.position[0] + ipd * 0.5,
                            head0.position[1],
                            head0.position[2],
                        ],
                        orientation: head0.orientation,
                    },
                    fov: right_fov,
                    viewport: [1680, 0, 1696, 1760],
                },
            ],
            near,
            far,
        )
        .expect("valid parallel stereo views");

        let want_left = left_fov.left - (ipd * 0.5) / near - ENCLOSING_MARGIN;
        let want_right = right_fov.right + (ipd * 0.5) / near + ENCLOSING_MARGIN;
        assert!((parallel.head_fov.left - want_left).abs() < 1e-5);
        assert!((parallel.head_fov.right - want_right).abs() < 1e-5);
        assert_eq!(parallel.target_size, (1696, 1760));

        // 2. Sweep across multiple 6DoF yaw/pitch/roll poses, IPDs, eye offsets, and eye cant.
        let cases = [
            // Level upright, standard 64 mm IPD, zero cant.
            ([0.0, 1.65, 0.0], [0.0, 0.0, 0.0], 0.064, [0.0, 0.0], 0.0),
            // Pitched down, yawed, and rolled 28° right, wide 72 mm IPD, slight 5° outward eye cant.
            (
                [-246.7, -23.2, -134.4],
                [1.15, 0.42, 0.49],
                0.072,
                [0.004, 0.008],
                5.0f32.to_radians(),
            ),
            // Steep upward pitch + left head tilt (-42° roll), asymmetric eye vertical/depth offsets.
            (
                [35.2, 12.8, 108.6],
                [-2.1, -0.78, -0.73],
                0.068,
                [-0.005, -0.006],
                3.5f32.to_radians(),
            ),
        ];

        for (pos, [yaw, pitch, roll], ipd, [dy, dz], cant) in cases {
            let head = Pose {
                position: pos,
                orientation: euler_quat(yaw, pitch, roll),
            };
            let rh = head.right();
            let uh = head.up();
            let fh = head.forward();

            let make_eye = |sign: f32, fov: FovTangents, vx: i32| {
                let offset = add(
                    add(scale(rh, sign * ipd * 0.5), scale(uh, sign * dy)),
                    scale(fh, dz),
                );
                let cant_q = euler_quat(sign * cant, 0.0, 0.0);
                StereoEyeInput {
                    pose: Pose {
                        position: add(head.position, offset),
                        orientation: quat_mul(head.orientation, cant_q),
                    },
                    fov,
                    viewport: [vx, 0, 1680, 1760],
                }
            };

            let inputs = [make_eye(-1.0, left_fov, 0), make_eye(1.0, right_fov, 1680)];
            let stereo = StereoViews::new(head, inputs, near, far).expect("valid stereo rig");

            // Check every corner, edge, face, and interior sample of both eyes across [near, far].
            for (eye_idx, input) in inputs.iter().enumerate() {
                let re = input.pose.right();
                let ue = input.pose.up();
                let fe = input.pose.forward();
                for &z_e in &[near, 0.15, 0.5, 2.5, 25.0, far] {
                    for &u in &[0.0f32, 0.25, 0.5, 0.75, 1.0] {
                        let tx = input.fov.left + (input.fov.right - input.fov.left) * u;
                        for &v in &[0.0f32, 0.25, 0.5, 0.75, 1.0] {
                            let ty = input.fov.down + (input.fov.up - input.fov.down) * v;
                            let ray = add(add(scale(re, tx), scale(ue, ty)), fe);
                            let p = add(input.pose.position, scale(ray, z_e));

                            for (plane_idx, pl) in stereo.planes.iter().enumerate() {
                                let signed = pl[0] * p[0] + pl[1] * p[1] + pl[2] * p[2] + pl[3];
                                assert!(
                                    signed > 0.0,
                                    "eye {eye_idx} point (z={z_e}, u={u}, v={v}) outside plane {plane_idx}: {signed}"
                                );
                            }

                            let clip = apply_row([p[0], p[1], p[2], 1.0], &stereo.view_projection);
                            assert!(clip[3] > 0.0, "non-positive clip.w {}", clip[3]);
                            let ndc = [clip[0] / clip[3], clip[1] / clip[3], clip[2] / clip[3]];
                            assert!(
                                ndc[0] > -1.0
                                    && ndc[0] < 1.0
                                    && ndc[1] > -1.0
                                    && ndc[1] < 1.0
                                    && ndc[2] > 0.0
                                    && ndc[2] < 1.0,
                                "eye {eye_idx} point (z={z_e}, u={u}, v={v}) not strictly inside head NDC: {ndc:?}"
                            );
                        }
                    }
                }
            }
        }

        // Reject invalid near/far planes.
        assert!(
            StereoViews::new(
                head0,
                [StereoEyeInput {
                    pose: head0,
                    fov: left_fov,
                    viewport: [0, 0, 64, 64],
                }; 2],
                0.0,
                100.0
            )
            .is_none()
        );
    }

    #[test]
    fn xr_ui_target_dimensions_keep_4_by_3_aspect_and_logical_ui_units() {
        assert_eq!((UI_WIDTH, UI_HEIGHT), (1024.0, 768.0));
        assert_eq!((XR_UI_TARGET_WIDTH, XR_UI_TARGET_HEIGHT), (1600, 1200));
        assert_eq!(XR_UI_TARGET_WIDTH * 3, XR_UI_TARGET_HEIGHT * 4);
        assert!(
            ((THEATRE_WIDTH / THEATRE_HEIGHT)
                - (XR_UI_TARGET_WIDTH as f32 / XR_UI_TARGET_HEIGHT as f32))
                .abs()
                < 1e-6
        );
        assert_eq!(XR_UI_TARGET_WIDTH.max(XR_UI_TARGET_HEIGHT).ilog2() + 1, 11);

        let viewer = Pose {
            position: [0.0, 1.65, 0.0],
            orientation: [0.0, 0.0, 0.0, 1.0],
        };
        let quad = TheatreQuad::anchor(viewer);
        let hit = ray_intersect_quad(viewer.position, [0.0, 0.0, 1.0], &quad).expect("centre hit");
        assert!(hit.inside);
        assert!(approx3(
            [hit.clamped_ui[0], hit.clamped_ui[1], 0.0],
            [512.0, 384.0, 0.0]
        ));
    }

    #[test]
    fn hud_uv_clustering_skips_invisible_expands_margins_and_merges_to_disjoint_cap() {
        use crate::Rect;

        assert_eq!(XR_MAX_VERTICES, 54);
        assert!((HUD_UV_MARGIN_X - 4.0 / 1600.0).abs() < 1e-8);
        assert!((HUD_UV_MARGIN_Y - 4.0 / 1200.0).abs() < 1e-8);

        // 1. `alpha == 0`, zero-area, and completely off-screen quads return `None`.
        assert!(
            hud_quad_bounds(
                Rect::new(10.0, 10.0, 50.0, 50.0),
                None,
                [255, 255, 255, 0],
                None
            )
            .is_none()
        );
        assert!(
            hud_quad_bounds(
                Rect::new(10.0, 10.0, 50.0, 50.0),
                None,
                [255, 255, 255, 255],
                Some([[255, 0, 0, 0]; 4])
            )
            .is_none()
        );
        // Non-zero `corner_colors` overrides `color[3] == 0`.
        assert_eq!(
            hud_quad_bounds(
                Rect::new(10.0, 20.0, 30.0, 40.0),
                None,
                [0; 4],
                Some([[255, 255, 255, 128]; 4])
            ),
            Some([10.0, 20.0, 40.0, 60.0])
        );
        assert!(hud_quad_bounds(Rect::new(10.0, 10.0, 0.0, 50.0), None, [255; 4], None).is_none());
        assert!(
            hud_quad_bounds(Rect::new(-100.0, 10.0, 80.0, 50.0), None, [255; 4], None).is_none()
        );
        assert!(
            hud_quad_bounds(Rect::new(1024.0, 10.0, 80.0, 50.0), None, [255; 4], None).is_none()
        );

        // Rotated `corners` extending partly off-screen are clipped to `[0..1024, 0..768]`.
        let rot = hud_quad_bounds(
            Rect::new(0.0, 0.0, 0.0, 0.0),
            Some([[-12.0, 10.0], [20.0, -5.0], [36.0, 25.0], [4.0, 40.0]]),
            [255; 4],
            None,
        )
        .unwrap();
        assert_eq!(rot, [0.0, 0.0, 36.0, 40.0]);

        // 2. Typical gameplay HUD (minimap top-left, crosshair centre, posture bottom-left,
        //    ammo/health bottom-right) covers `< 12%` of `[0, 1]²` and keeps 4 disjoint rects.
        let hud_widgets = [
            [16.0, 16.0, 180.0, 180.0],
            [504.0, 376.0, 520.0, 392.0],
            [20.0, 640.0, 110.0, 748.0],
            [820.0, 636.0, 1004.0, 752.0],
        ];
        let rects = cluster_hud_ui_rects(&hud_widgets);
        assert_eq!(rects.len(), 4);
        let total_area: f32 = rects.iter().map(|r| r.area()).sum();
        assert!(total_area < 0.12, "HUD sub-quads area {total_area}");
        // Verify exact `4/1600` and `4/1200` margin around crosshair `[504..520, 376..392]`:
        let xhair = rects
            .iter()
            .find(|r| r.u0 > 0.4 && r.u1 < 0.6)
            .copied()
            .expect("crosshair sub-quad");
        assert!((xhair.u0 - (504.0 / 1024.0 - HUD_UV_MARGIN_X)).abs() < 1e-6);
        assert!((xhair.u1 - (520.0 / 1024.0 + HUD_UV_MARGIN_X)).abs() < 1e-6);
        assert!((xhair.v0 - (376.0 / 768.0 - HUD_UV_MARGIN_Y)).abs() < 1e-6);
        assert!((xhair.v1 - (392.0 / 768.0 + HUD_UV_MARGIN_Y)).abs() < 1e-6);

        // 3. Touching / margin-adjacent / transitively overlapping rects merge into 1 rect.
        let overlapping = cluster_hud_ui_rects(&[
            [100.0, 100.0, 200.0, 200.0],
            [202.0, 150.0, 300.0, 250.0], // within `2 * 4 / 1600 * 1024 = 5.12` UI units -> merges!
            [180.0, 240.0, 260.0, 320.0], // transitively overlaps the union!
        ]);
        assert_eq!(overlapping.len(), 1);
        assert!((overlapping[0].u0 - (100.0 / 1024.0 - HUD_UV_MARGIN_X)).abs() < 1e-6);
        assert!((overlapping[0].u1 - (300.0 / 1024.0 + HUD_UV_MARGIN_X)).abs() < 1e-6);
        assert!((overlapping[0].v0 - (100.0 / 768.0 - HUD_UV_MARGIN_Y)).abs() < 1e-6);
        assert!((overlapping[0].v1 - (320.0 / 768.0 + HUD_UV_MARGIN_Y)).abs() < 1e-6);

        // 4. `> 8` scattered rects (`12` small badges in a 4×3 grid, plus a central rect that
        //    would be overlapped if two diagonal badges merged across it) merge down to `<= 8`
        //    with ZERO pairwise overlaps or shared edges!
        let mut many = Vec::new();
        for row in 0..3 {
            for col in 0..4 {
                let x = 40.0 + col as f32 * 260.0;
                let y = 40.0 + row as f32 * 280.0;
                many.push([x, y, x + 32.0, y + 32.0]);
            }
        }
        many.push([460.0, 340.0, 520.0, 400.0]);
        let capped = cluster_hud_ui_rects(&many);
        assert!(capped.len() <= MAX_HUD_SUBQUADS && !capped.is_empty());
        for i in 0..capped.len() {
            assert!(capped[i].u0 >= 0.0 && capped[i].u1 <= 1.0 && capped[i].u0 < capped[i].u1);
            assert!(capped[i].v0 >= 0.0 && capped[i].v1 <= 1.0 && capped[i].v0 < capped[i].v1);
            for j in (i + 1)..capped.len() {
                assert!(
                    !capped[i].overlaps_or_touches(capped[j]),
                    "subquads {i} ({:?}) and {j} ({:?}) overlap or touch",
                    capped[i],
                    capped[j]
                );
            }
            // Every input badge must stay covered by one of the merged sub-quads.
        }
        for &[x0, y0, x1, y1] in &many {
            let (u0, v0, u1, v1) = (x0 / 1024.0, y0 / 768.0, x1 / 1024.0, y1 / 768.0);
            assert!(
                capped.iter().any(|r| r.u0 <= u0 + 1e-6
                    && r.v0 <= v0 + 1e-6
                    && r.u1 >= u1 - 1e-6
                    && r.v1 >= v1 - 1e-6),
                "input rect [{x0}, {y0}, {x1}, {y1}] not covered by {capped:?}"
            );
        }
    }

    #[test]
    fn theatre_subquad_vertices_exact_3d_and_perspective_uv_interpolation() {
        let viewer = Pose {
            position: [-3.4, 1.68, 7.2],
            orientation: euler_quat(0.73, -0.25, 0.18),
        };
        let quad = TheatreQuad::anchor(viewer);
        let eye = add(viewer.position, [0.032, -0.01, 0.02]);

        let mut full_buf = Vec::new();
        let mut sub_full_buf = Vec::new();
        assert_eq!(
            theatre_vertices(&quad, eye, None, &mut full_buf),
            theatre_subquad_vertices(&quad, &[UvRect::FULL], eye, None, &mut sub_full_buf)
        );
        assert_eq!(
            full_buf, sub_full_buf,
            "UvRect::FULL matches theatre_vertices bit-for-bit"
        );

        // Empty subquads with a ray emits `0` quad vertices and `6` ray vertices.
        let ray = ControllerRay {
            origin: eye,
            direction: sub(quad.center, eye),
        };
        let mut ray_only_buf = Vec::new();
        assert_eq!(
            theatre_subquad_vertices(&quad, &[], eye, Some(ray), &mut ray_only_buf),
            (0, 6)
        );
        assert_eq!(ray_only_buf.len() as u64, 6 * XR_VERTEX_BYTES);

        // Arbitrary sub-rectangles on the rotated `TheatreQuad`:
        // 1. Every emitted vertex lies on `quad`'s plane at exact `ray_intersect_quad` UV.
        // 2. Perspective-correct screen interpolation across a sub-quad produces the exact
        //    same UV at interior screen rays as the full `[0..1, 0..1]` quad!
        let sub_rect = UvRect::new(0.125, 0.625, 0.375, 0.875);
        let mut sub_buf = Vec::new();
        assert_eq!(
            theatre_subquad_vertices(&quad, &[sub_rect], eye, None, &mut sub_buf),
            (6, 0)
        );
        let decode = |bytes: &[u8], idx: usize| -> ([f32; 3], [f32; 2]) {
            let b = idx * (XR_VERTEX_BYTES as usize);
            let pos = std::array::from_fn(|i| {
                f32::from_le_bytes(bytes[b + i * 4..b + (i + 1) * 4].try_into().unwrap())
            });
            let uv = std::array::from_fn(|i| {
                f32::from_le_bytes(bytes[b + 12 + i * 4..b + 16 + i * 4].try_into().unwrap())
            });
            (pos, uv)
        };
        for idx in 0..6 {
            let (pos, uv) = decode(&sub_buf, idx);
            let hit = ray_intersect_quad(eye, sub(pos, eye), &quad).expect("vertex ray hit");
            assert!(approx3(hit.point, pos));
            assert!((hit.uv[0] - uv[0]).abs() < 1e-5 && (hit.uv[1] - uv[1]).abs() < 1e-5);
        }

        // Check perspective-correct rasterizer interpolation on an asymmetric off-centre eye view:
        let view_mat = Pose {
            position: eye,
            orientation: viewer.orientation,
        }
        .view_matrix();
        let proj_mat = FovTangents {
            left: -1.15,
            right: 0.92,
            up: 1.02,
            down: -1.08,
        }
        .projection_matrix(XR_NEAR, XR_FAR);
        let vp = multiply(&view_mat, &proj_mat);

        let eval_persp_uv = |tri: [([f32; 3], [f32; 2]); 3], ndc_xy: [f32; 2]| -> [f32; 2] {
            let clips = tri.map(|(p, _)| apply_row([p[0], p[1], p[2], 1.0], &vp));
            let s = clips.map(|c| [c[0] / c[3], c[1] / c[3]]);
            let area2 = |a: [f32; 2], b: [f32; 2], c: [f32; 2]| {
                (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
            };
            let denom = area2(s[0], s[1], s[2]);
            let l0 = area2(ndc_xy, s[1], s[2]) / denom;
            let l1 = area2(s[0], ndc_xy, s[2]) / denom;
            let l2 = 1.0 - l0 - l1;
            let inv_w = l0 / clips[0][3] + l1 / clips[1][3] + l2 / clips[2][3];
            let u_over_w = l0 * tri[0].1[0] / clips[0][3]
                + l1 * tri[1].1[0] / clips[1][3]
                + l2 * tri[2].1[0] / clips[2][3];
            let v_over_w = l0 * tri[0].1[1] / clips[0][3]
                + l1 * tri[1].1[1] / clips[1][3]
                + l2 * tri[2].1[1] / clips[2][3];
            [u_over_w / inv_w, v_over_w / inv_w]
        };

        let full_tri0 = [
            decode(&full_buf, 0),
            decode(&full_buf, 1),
            decode(&full_buf, 2),
        ];
        let sub_tri0 = [
            decode(&sub_buf, 0),
            decode(&sub_buf, 1),
            decode(&sub_buf, 2),
        ];
        for (su, sv) in [(0.15, 0.65), (0.20, 0.72), (0.31, 0.64)] {
            let [pt, _, _, _] = quad.subquad_corners(UvRect::new(su, sv, su, sv));
            let c = apply_row([pt[0], pt[1], pt[2], 1.0], &vp);
            let ndc = [c[0] / c[3], c[1] / c[3]];
            let uv_full = eval_persp_uv(full_tri0, ndc);
            let uv_sub = eval_persp_uv(sub_tri0, ndc);
            assert!(
                (uv_full[0] - su).abs() < 1e-5
                    && (uv_full[1] - sv).abs() < 1e-5
                    && (uv_sub[0] - uv_full[0]).abs() < 1e-6
                    && (uv_sub[1] - uv_full[1]).abs() < 1e-6,
                "perspective UV mismatch at ({su}, {sv}): sub={uv_sub:?} vs full={uv_full:?}"
            );
        }
    }
}
