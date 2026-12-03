// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The static world's and the sky's passes on synthetic data: every
//! pipeline builds, and packed vertex attributes decode as
//! docs/formats/level-geom.md section 8 says, checked through rendered
//! pixels; objects, placed draws, details, particles, lights, glows and
//! the presentation's reduction likewise.

use std::sync::Arc;

use volya_engine_formats::dds::Dds;
use volya_engine_formats::dds::build::{PixelFormat, file};
use volya_engine_formats::level_geom::{GeomSource, Layout, LevelGeom, VertexBuffer};

use super::{Make, Outcome, Problem, capture, ensure, ensure_eq, pixel};
use crate::details::{DetailDraw, DetailFrame, DetailGeometry, STILL, SWAY_1};
use crate::particles::{
    ParticleBatch, ParticleBlend, ParticleCull, ParticlePass, ParticleProgram, ParticleQueue,
    ParticleVertex,
};
use crate::present::{Presentation, ScreenEffects};
use crate::sky::{SkyFrame, SkySection, SkyTextures};
use crate::world::{
    Blend, FirstPersonFrame, LightElement, LightPass, LightProgram, LightTextures, Mat4,
    ObjectGeometry, Program, Surface, TreeLight, WorldLight, model_vertex,
};
use crate::{DrawList, Renderer, Texture, World, WorldDraw, WorldFrame};

const SIZE: u32 = 16;
const IDENTITY: Mat4 = [
    [1.0, 0.0, 0.0, 0.0],
    [0.0, 1.0, 0.0, 0.0],
    [0.0, 0.0, 1.0, 0.0],
    [0.0, 0.0, 0.0, 1.0],
];

/// A failure of `what`, with the error.
fn fail(what: &str) -> impl FnOnce(String) -> Problem + '_ {
    move |e| Problem::Fail(format!("{what}: {e}"))
}

/// Two draws of one index range from different first vertices: the second's
/// triangle (green, nearer) covers the first's (red). Without base vertices
/// the range is uploaded twice, rebased for each.
pub async fn shared_index_ranges_with_different_bases(make: Make<'_>) -> Outcome {
    let mut r = make();
    let white = r.create_rgba_texture(1, 1, &[255; 4]);
    // Vertex colour bytes b0 b1 b2 b3: red is (0, 0, 0x7F), green
    // (0, 0x7F, 0) (vert doubles them, level-geom.md 4).
    let corners = [[-3.0, -3.0], [-3.0, 9.0], [9.0, -3.0]];
    let mut data = Vec::new();
    for (z, colour) in [(1.0, [0, 0, 0x7F, 0xFF]), (0.5, [0, 0x7F, 0, 0xFF])] {
        let mut rest = [0u8; 8];
        rest[..4].copy_from_slice(&colour);
        for [x, y] in corners {
            data.extend(vertex([x, y, z], 0, 0, rest));
        }
    }
    let g = LevelGeom {
        header: None,
        vertex_buffers: vec![VertexBuffer {
            elements: Layout::VertexLit.elements(),
            layout: Some(Layout::VertexLit),
            stride: 32,
            vertex_count: 6,
            data,
        }],
        index_buffers: vec![vec![0, 1, 2]],
        progressive_meshes: Vec::new(),
    };
    let surfaces = [surface(Program::VertexLit, Some(white))];
    let red = draw(0, None);
    let green = WorldDraw {
        first_vertex: 3,
        ..red
    };
    let world = r
        .create_world(&g, &surfaces, &[red], None)
        .map_err(fail("world"))?;
    expect_near(
        centre(&mut r, frame(world, None)).await?,
        [0xFE, 0, 0],
        "red",
    )?;
    let world = r
        .create_world(&g, &surfaces, &[red, green], None)
        .map_err(fail("world"))?;
    expect_near(
        centre(&mut r, frame(world, None)).await?,
        [0, 0xFE, 0],
        "green over red",
    )?;
    // In steps (#184): one piece a step, the vertex buffer, the index
    // buffer, then the vertices' draw ids (#387); finished only when all is
    // uploaded, and for the same draws.
    let objects = ObjectGeometry::default();
    let draws = [red, green];
    let layout = g.source().layout().clone();
    let mut upload = r
        .begin_geometry(&layout, &objects, &draws)
        .map_err(fail("begin"))?;
    let mut steps = 1;
    while !upload
        .step(&r, &mut g.source(), &objects, 1)
        .map_err(fail("step"))?
    {
        steps += 1;
        ensure!(steps <= 100, "the upload never finishes");
    }
    ensure_eq!(steps, 3, "a piece a step");
    let other = r
        .begin_geometry(&layout, &objects, &[red])
        .map_err(fail("begin"))?;
    ensure!(
        r.finish_world(other, &surfaces, &[red], None).is_err(),
        "an unfinished upload finished"
    );
    ensure!(
        r.finish_world(upload, &surfaces, &[red], None).is_err(),
        "an upload finished for other draws"
    );
    let mut upload = r
        .begin_geometry(&layout, &objects, &draws)
        .map_err(fail("begin"))?;
    for (step, last) in [(1, false), (2, false), (3, true)] {
        let done = upload
            .step(&r, &mut g.source(), &objects, 1)
            .map_err(fail("step"))?;
        ensure_eq!(done, last, "finished after step {step}");
    }
    let world = r
        .finish_world(upload, &surfaces, &draws, None)
        .map_err(fail("finish"))?;
    expect_near(
        centre(&mut r, frame(world, None)).await?,
        [0, 0xFE, 0],
        "green over red, uploaded in steps",
    )?;
    Ok(String::new())
}

/// A vertex of 32 bytes: position, normal, tangent, binormal (D3DCOLOR
/// bytes b0 … b3), then the layout's last 8 bytes.
fn vertex(p: [f32; 3], tangent_alpha: u8, binormal_alpha: u8, rest: [u8; 8]) -> Vec<u8> {
    let mut v: Vec<u8> = p.iter().flat_map(|c| c.to_le_bytes()).collect();
    v.extend([128, 255, 128, 255]); // normal (0, 1, 0), hemi 1
    v.extend([128, 128, 255, tangent_alpha]);
    v.extend([255, 128, 128, binormal_alpha]);
    v.extend(rest);
    v
}

fn i16s(values: &[i16]) -> [u8; 8] {
    let mut out = [0; 8];
    for (o, v) in out.as_chunks_mut::<2>().0.iter_mut().zip(values) {
        *o = v.to_le_bytes();
    }
    out
}

/// One screen-covering triangle (clockwise on screen: front-facing) at
/// view depth 1, every vertex with the same last 8 bytes.
fn geom(layout: Layout, tangent_alpha: u8, binormal_alpha: u8, rest: [u8; 8]) -> LevelGeom {
    let data = [[-3.0, -3.0, 1.0], [-3.0, 9.0, 1.0], [9.0, -3.0, 1.0]]
        .iter()
        .flat_map(|&p| vertex(p, tangent_alpha, binormal_alpha, rest))
        .collect();
    LevelGeom {
        header: None,
        vertex_buffers: vec![VertexBuffer {
            elements: layout.elements(),
            layout: Some(layout),
            stride: 32,
            vertex_count: 3,
            data,
        }],
        index_buffers: vec![vec![0, 1, 2]],
        progressive_meshes: Vec::new(),
    }
}

fn surface(program: Program, base: Option<Texture>) -> Surface<Texture> {
    Surface {
        program,
        blend: Blend::Off,
        depth_write: true,
        fog: false,
        alpha_ref: None,
        detail_scale: None,
        priority: 1,
        strict: false,
        object_lod: true,
        textures: [base, None, None, None],
        env: None,
        light: None,
    }
}

fn draw(surface: u32, tree: Option<TreeLight>) -> WorldDraw {
    WorldDraw {
        surface,
        vertex_buffer: 0,
        first_vertex: 0,
        index_buffer: 0,
        first_index: 0,
        index_count: 3,
        transform: IDENTITY,
        sphere: [0.0, 0.0, 1.0, 10.0],
        tree,
        object: None,
        windows: [0, 0],
        kept: None,
    }
}

/// Looking along +z from the origin, near 0.1, far 100, square.
fn frame(world: World, sky: Option<SkyFrame>) -> WorldFrame {
    let (n, z) = (0.1, 100.0);
    let mut projection = IDENTITY;
    projection[2] = [0.0, 0.0, z / (z - n), 1.0];
    projection[3] = [0.0, 0.0, -n * z / (z - n), 0.0];
    WorldFrame {
        world,
        view: IDENTITY,
        projection,
        eye: [0.0; 3],
        forward: [0.0, 0.0, 1.0],
        fov_y_degrees: 90.0,
        light: WorldLight {
            ambient: [0.0; 3],
            hemi: [0.0; 3],
            sun_color: [0.0; 3],
            sun_dir: [0.0, -1.0, 0.0],
            fog_color: [0.0; 3],
            fog_near: 10.0,
            fog_far: 90.0,
        },
        time: 0.0,
        sky,
        clear: [0.0; 3],
        particles: Vec::new(),
        lights: Vec::new(),
        presentation: Default::default(),
        effects: None,
        details: None,
        billboards: None,
        projected: None,
        filtering: Default::default(),
        geometry_lod: 1.0,
        drawn: None,
        stereo: None,
        first_person: None,
    }
}

/// The centre pixel of `frame` drawn at `SIZE` × `SIZE`.
async fn centre(renderer: &mut Renderer, frame: WorldFrame) -> Result<[u8; 4], Problem> {
    let image = pixels(renderer, frame, SIZE).await?;
    Ok(pixel(&image, SIZE, SIZE / 2, SIZE / 2))
}

/// Fails unless the first three channels of `actual` are within 2 of
/// `expected`.
fn expect_near(actual: [u8; 4], expected: [u8; 3], what: &str) -> Result<(), Problem> {
    ensure!(
        actual.iter().zip(expected).all(|(a, e)| a.abs_diff(e) <= 2),
        "{what}: {actual:?} != {expected:?}"
    );
    Ok(())
}

/// The colour channels of a pixel.
fn rgb(p: [u8; 4]) -> [u8; 3] {
    [p[0], p[1], p[2]]
}

/// 2 × 2 quadrants: red, green (top right), blue, white.
fn quadrants(renderer: &Renderer) -> Texture {
    let mut rgba = Vec::new();
    for c in [
        [255, 0, 0, 255],
        [0, 255, 0, 255],
        [0, 0, 255, 255],
        [255; 4],
    ] {
        rgba.extend(c);
    }
    renderer.create_rgba_texture(2, 2, &rgba)
}

pub async fn every_program_builds_and_base_coordinates_decode(make: Make<'_>) -> Outcome {
    let mut r = make();
    // 1024 × 2 texels: odd columns of row 0 red, even ones black.
    let mut rgba = Vec::new();
    for y in 0..2 {
        for x in 0..1024 {
            let red = if y == 0 && x % 2 == 1 { 255 } else { 0 };
            rgba.extend([red, 0, 0, 255]);
        }
    }
    let base = r.create_rgba_texture(1024, 2, &rgba);
    // Layout B base coordinate (s + a/255) × 32/32768 (level-geom.md 8.3):
    // s = 601 with a tangent alpha of 128 is 601.502 texels, the centre of
    // the red column 601 (without the alpha fraction it would be the edge
    // between columns 600 and 601, half red); s = 256 is row 0's centre.
    let mut rest = [0u8; 8];
    rest[4..].copy_from_slice(&i16s(&[601, 256])[..4]);
    let g = geom(Layout::VertexLit, 128, 0, rest);
    // A surface of every program: each pipeline is built.
    let surfaces: Vec<Surface<Texture>> = [
        Program::SelfLight,
        Program::LightMapped,
        Program::Terrain,
        Program::VertexLit,
        Program::Tree,
        Program::Wallmark,
        Program::LightPlanes,
    ]
    .into_iter()
    .map(|p| surface(p, Some(base.clone())))
    .collect();
    let world = r
        .create_world(&g, &surfaces, &[draw(0, None)], None)
        .map_err(fail("world"))?;
    ensure_eq!(
        (world.draw_count(), world.skipped()),
        (1, 0),
        "draws, skipped"
    );
    expect_near(
        centre(&mut r, frame(world, None)).await?,
        [255, 0, 0],
        "selflight",
    )?;
    // A draw whose layout does not suit its program is left out.
    let world = r
        .create_world(&g, &surfaces, &[draw(1, None)], None)
        .map_err(fail("world"))?;
    ensure_eq!(world.skipped(), 1, "skipped");
    Ok(String::new())
}

pub async fn vertex_colour_bytes_swap(make: Make<'_>) -> Outcome {
    let mut r = make();
    let white = r.create_rgba_texture(1, 1, &[255; 4]);
    // Colour bytes b0 b1 b2 b3 = 0x10 0x20 0x40 0xFF: rgb = (0x40, 0x20,
    // 0x10)/255 (level-geom.md 4); vert gives C = 2 · B · rgb with no
    // weather light (static-shading.md 7.2).
    let mut rest = [0u8; 8];
    rest[..4].copy_from_slice(&[0x10, 0x20, 0x40, 0xFF]);
    let g = geom(Layout::VertexLit, 0, 0, rest);
    let world = r
        .create_world(
            &g,
            &[surface(Program::VertexLit, Some(white))],
            &[draw(0, None)],
            None,
        )
        .map_err(fail("world"))?;
    expect_near(
        centre(&mut r, frame(world, None)).await?,
        [0x80, 0x40, 0x20],
        "vert",
    )?;
    Ok(String::new())
}

pub async fn tree_coordinates_and_constants(make: Make<'_>) -> Outcome {
    let mut r = make();
    let base = quadrants(&r);
    // Layout A: (u, v) = (s0, s1)/2048 = (0.75, 0.25): green
    // (level-geom.md 8.4); the bias 2/3 × 0.75 = 0.5 makes c0 0.5, so
    // C = 2 · B · 0.5 = B (static-shading.md 7.3).
    let g = geom(Layout::Tree, 0, 0, i16s(&[1536, 512, 1024, 0]));
    let light = TreeLight {
        scale: [0.0; 5],
        bias: [2.0 / 3.0, 2.0 / 3.0, 2.0 / 3.0, 0.0, 0.0],
    };
    let world = r
        .create_world(
            &g,
            &[surface(Program::Tree, Some(base))],
            &[draw(0, Some(light))],
            None,
        )
        .map_err(fail("world"))?;
    expect_near(
        centre(&mut r, frame(world, None)).await?,
        [0, 255, 0],
        "tree",
    )?;
    Ok(String::new())
}

fn dds_texture(r: &Renderer, cube: bool, bgra: [u8; 4]) -> Result<Texture, Problem> {
    let faces = if cube { 6 } else { 1 };
    let data: Vec<u8> = (0..faces).flat_map(|_| bgra).collect();
    let file = file(1, 1, 0, cube, PixelFormat::BGRA8, &data);
    let dds = Dds::parse(&file).map_err(|e| Problem::Fail(format!("dds: {e}")))?;
    r.create_texture("", &dds)
        .map_err(|e| Problem::Fail(format!("texture: {e}")))
}

pub async fn sky_shows_where_the_world_does_not(make: Make<'_>) -> Outcome {
    let mut r = make();
    // Cube maps of rgb (100, 50, 26) and (200, 100, 52), blended half and
    // half (t byte 127 ≈ 0.5), times 2 × 127/255 (sky.md 5.4).
    // Section 1 blends with section 0 (B is any section, sky.md 3.3);
    // section 2 is not bound. Sections 0 and 1 have a white sun texture,
    // section 2 a black one.
    let white = dds_texture(&r, false, [255; 4])?;
    let black = dds_texture(&r, false, [0, 0, 0, 255])?;
    let section = |cube, sun: &Texture| SkySection {
        cube,
        clouds: white.clone(),
        sun: Some(sun.clone()),
    };
    let sky = SkyTextures {
        sections: vec![
            section(dds_texture(&r, true, [52, 100, 200, 255])?, &white),
            section(dds_texture(&r, true, [26, 50, 100, 255])?, &white),
            section(dds_texture(&r, true, [0, 0, 0, 255])?, &black),
        ],
    };
    let g = geom(Layout::VertexLit, 0, 0, [0; 8]);
    let world = r
        .create_world(&g, &[], &[], Some(&sky))
        .map_err(fail("world"))?;
    ensure_eq!(world.sky_error(), None, "sky error");
    let sky_frame = SkyFrame {
        section: 1,
        section_b: 0,
        sun_section: 2,
        color: [127, 127, 127, 127],
        rotation: 0.0,
        clouds: Some(([37, 217, 176, 9], [113, 84, 80, 127])),
        // A sprite beside the view: drawn, but not over the centre.
        sun: Some((
            [
                [5.0, 1.0, 10.0],
                [5.0, 0.0, 10.0],
                [4.0, 1.0, 10.0],
                [4.0, 0.0, 10.0],
            ],
            [255, 255, 255, 255],
        )),
    };
    let blend = |a: f32, b: f32| (2.0 * 127.0 / 255.0 * (a + (b - a) * 127.0 / 255.0)) as u8;
    let expected = [blend(100.0, 200.0), blend(50.0, 100.0), blend(26.0, 52.0)];
    expect_near(
        centre(&mut r, frame(world.clone(), Some(sky_frame))).await?,
        expected,
        "sky",
    )?;
    // A sprite over the centre (added: source alpha / one, sky.md 7.5):
    // section 2's black sun adds nothing, section 1's white one saturates.
    // Axes X = r = +x, Y = r × F = −y (sky.md 7.4).
    let over = SkyFrame {
        sun: Some((
            [
                [1.0, 1.0, 10.0],
                [1.0, -1.0, 10.0],
                [-1.0, 1.0, 10.0],
                [-1.0, -1.0, 10.0],
            ],
            [255, 255, 255, 255],
        )),
        ..sky_frame
    };
    expect_near(
        centre(&mut r, frame(world.clone(), Some(over))).await?,
        expected,
        "section 2's sun",
    )?;
    let white_sun = SkyFrame {
        sun_section: 1,
        ..over
    };
    expect_near(
        centre(&mut r, frame(world, Some(white_sun))).await?,
        [255; 3],
        "section 1's sun",
    )?;
    // A 1-face texture is not a cube map: no sky, said why.
    let mut flat = sky.clone();
    if let Some(s) = flat.sections.first_mut() {
        s.cube = white.clone();
    }
    let world = r
        .create_world(&g, &[], &[], Some(&flat))
        .map_err(fail("world"))?;
    ensure!(world.sky_error().is_some(), "a flat sky section accepted");
    Ok(String::new())
}

/// One object: a screen-covering triangle in model space at z = 0, moved
/// to z = 1 by its transform, with the stored normal bytes `normal` and
/// texture coordinate (0.75, 0.25), quantized as model-shading.md 1 stores
/// them.
fn object_geometry(normal: [u8; 3]) -> ObjectGeometry {
    let q = |v: f32| (v * 32767.0 / 12.0).floor() as i16;
    let uv = [
        (0.75f32 * 32767.0 / 16.0) as i16,
        (0.25f32 * 32767.0 / 16.0) as i16,
    ];
    let vertices = [[-3.0, -3.0], [-3.0, 9.0], [9.0, -3.0]]
        .iter()
        .flat_map(|&[x, y]| model_vertex([q(x), q(y), 0], normal, uv))
        .collect();
    ObjectGeometry {
        vertices,
        indices: vec![0, 1, 2],
        windows: Vec::new(),
    }
}

/// Normal bytes of (0, 1, 0) and of (0, 0, −1), towards the camera.
const UP: [u8; 3] = [127, 255, 127];
const TOWARDS: [u8; 3] = [127, 127, 0];

fn object_draw(surface: u32, props: [f32; 4]) -> WorldDraw {
    object_draw_at(surface, props, 1.0)
}

/// [`object_draw`] moved to depth `z`.
fn object_draw_at(surface: u32, props: [f32; 4], z: f32) -> WorldDraw {
    let mut transform = IDENTITY;
    transform[3] = [0.0, 0.0, z, 1.0];
    WorldDraw {
        transform,
        object: Some(props),
        ..draw(surface, None)
    }
}

/// The centre pixel of `objects` drawn with `surface` under `light`.
async fn object_pixel(
    r: &mut Renderer,
    objects: &ObjectGeometry,
    surface: Surface<Texture>,
    props: [f32; 4],
    light: impl FnOnce(&mut WorldLight),
) -> Result<[u8; 4], Problem> {
    object_pixel_at(r, objects, surface, props, light, 1.0).await
}

async fn object_pixel_at(
    r: &mut Renderer,
    objects: &ObjectGeometry,
    surface: Surface<Texture>,
    props: [f32; 4],
    light: impl FnOnce(&mut WorldLight),
    z: f32,
) -> Result<[u8; 4], Problem> {
    let g = geom(Layout::VertexLit, 0, 0, [0; 8]);
    let world = r
        .create_world_with(
            &g,
            objects,
            &[surface],
            &[object_draw_at(0, props, z)],
            None,
        )
        .map_err(fail("world"))?;
    ensure_eq!(
        (world.object_draw_count(), world.draw_count()),
        (1, 0),
        "object draws, draws"
    );
    ensure!(
        world.object_gpu_bytes() >= 48 + 8,
        "object bytes {}",
        world.object_gpu_bytes()
    );
    let mut f = frame(world, None);
    light(&mut f.light);
    centre(r, f).await
}

pub async fn objects_draw_quantized_models(make: Make<'_>) -> Outcome {
    let mut r = make();
    let base = quadrants(&r);
    let up = object_geometry(UP);
    // Q = (n.y · 0.5 + 0.5) · L_dynamic_props.w · hemi + ambient
    // + L_dynamic_props.xyz · S(n) = 1 · 0.5 · 0.4 + 0.1 = 0.3 without sun;
    // C = 2 · Q · B with B green at (0.75, 0.25) (sections 5.4, 5.5).
    let hemi = |l: &mut WorldLight| {
        l.ambient = [0.1; 3];
        l.hemi = [0.4; 3];
    };
    let model = surface(Program::Model, Some(base.clone()));
    let px = object_pixel(&mut r, &up, model.clone(), [0.0, 0.0, 0.0, 0.5], hemi).await?;
    expect_near(px, [0, 153, 0], "model_def_lq, hemisphere")?;
    // The sun term: sunlight straight down on the upward normal, colour
    // 0.4, L_dynamic_props.xyz 0.5: Q = 0.5 · 0.4 = 0.2, C = 0.4 · B.
    let sun = |l: &mut WorldLight| {
        l.sun_color = [0.4; 3];
        l.sun_dir = [0.0, -1.0, 0.0];
    };
    let px = object_pixel(&mut r, &up, model.clone(), [0.5, 0.5, 0.5, 0.0], sun).await?;
    expect_near(px, [0, 102, 0], "model_def_lq, sun")?;
    // Lit from below, the sun adds nothing.
    let below = |l: &mut WorldLight| {
        l.sun_color = [0.4; 3];
        l.sun_dir = [0.0, 1.0, 0.0];
    };
    let px = object_pixel(&mut r, &up, model, [0.5, 0.5, 0.5, 0.0], below).await?;
    expect_near(px, [0, 0, 0], "model_def_lq, sun behind")?;
    // Self-lit: the texel.
    let px = object_pixel(
        &mut r,
        &up,
        surface(Program::ModelSelfLight, Some(base.clone())),
        [0.0; 4],
        |_| {},
    )
    .await?;
    expect_near(px, [0, 255, 0], "selflight")?;
    // Light planes, added (source alpha / one) onto black: B.rgb faded by
    // |view direction · normal| interpolated from the vertices, whose view
    // directions (−3, −3, 1), (−3, 9, 1), (9, −3, 1) meet the normal
    // facing the camera at 0.224, 0.107, 0.107; the centre pixel weighs
    // them 1/2, 1/4, 1/4: 0.166 · 255 = 42.
    let mut planes = surface(Program::ModelLightPlanes, Some(base));
    planes.blend = Blend::Add;
    let px = object_pixel(&mut r, &object_geometry(TOWARDS), planes, [0.0; 4], |_| {}).await?;
    expect_near(px, [0, 42, 0], "lightplanes")?;

    // A level surface on an object's draw, and a model surface on a level
    // draw, are left out.
    let g = geom(Layout::VertexLit, 0, 0, [0; 8]);
    let surfaces = [
        surface(Program::VertexLit, None),
        surface(Program::Model, None),
    ];
    let world = r
        .create_world_with(
            &g,
            &up,
            &surfaces,
            &[object_draw(0, [0.0; 4]), draw(1, None)],
            None,
        )
        .map_err(fail("world"))?;
    ensure_eq!(world.skipped(), 2, "skipped");
    // An object draw beyond the objects' indices fails.
    let mut far = object_draw(1, [0.0; 4]);
    far.first_index = 3;
    ensure!(
        r.create_world_with(&g, &up, &surfaces, &[far], None)
            .is_err(),
        "an object draw beyond the indices accepted"
    );
    Ok(String::new())
}

/// Objects past 16 bits of vertices: a draw from vertex 0 (a degenerate
/// triangle) and one from vertex 70,000 (the green screen-covering
/// triangle of [`object_geometry`]) share their indices; the second reads
/// from a base of its own, so the indices stay 16-bit (#610).
pub async fn objects_past_16_bits_keep_16_bit_indices(make: Make<'_>) -> Outcome {
    let mut r = make();
    let base = quadrants(&r);
    let green = object_geometry(UP);
    let mut vertices = vec![0; 70_000 * crate::world::MODEL_VERTEX_BYTES];
    vertices.extend_from_slice(&green.vertices);
    let objects = ObjectGeometry { vertices, ..green };
    let g = geom(Layout::VertexLit, 0, 0, [0; 8]);
    let surfaces = [surface(Program::ModelSelfLight, Some(base))];
    let far = WorldDraw {
        first_vertex: 70_000,
        ..object_draw(0, [0.0; 4])
    };
    let world = r
        .create_world_with(
            &g,
            &objects,
            &surfaces,
            &[object_draw(0, [0.0; 4]), far],
            None,
        )
        .map_err(fail("world"))?;
    // The vertices, two 16-bit ranges of 3 (12 bytes), two draw records.
    let want = (objects.vertices.len() + 12 + 2 * crate::world::DRAW_BYTES) as u64;
    ensure_eq!(world.object_gpu_bytes(), want, "object bytes");
    let px = centre(&mut r, frame(world, None)).await?;
    expect_near(px, [0, 255, 0], "the draw from vertex 70,000")?;
    Ok(String::new())
}

/// An object drawn from a chunk of the kept geometry (#765): the green
/// screen-covering triangle of [`object_geometry`] after three vertices of
/// its chunk, its indices counted from the chunk's first vertex, beside a
/// draw from the world's own objects' geometry (a degenerate triangle). The
/// world's own buffers leave the chunk out; a chunk not kept, or a range
/// past the chunk, fails; another set's chunks replace the kept ones.
pub async fn objects_draw_from_kept_geometry(make: Make<'_>) -> Outcome {
    let mut r = make();
    let base = quadrants(&r);
    let green = object_geometry(UP);
    let mut vertices = vec![0; 3 * crate::world::MODEL_VERTEX_BYTES];
    vertices.extend_from_slice(&green.vertices);
    let indices: Vec<u8> = [0u16, 1, 2, 3, 4, 5, 0, 0]
        .iter()
        .flat_map(|i| i.to_le_bytes())
        .collect();
    r.keep_geometry(7, 1, &vertices, &indices);
    ensure_eq!(r.kept_geometry_set(), Some(7), "the set kept");
    ensure_eq!(r.kept_geometry().0, 1, "chunks kept");
    let own = ObjectGeometry {
        vertices: vec![0; 3 * crate::world::MODEL_VERTEX_BYTES],
        indices: vec![0, 1, 2],
        windows: Vec::new(),
    };
    let g = geom(Layout::VertexLit, 0, 0, [0; 8]);
    let surfaces = [surface(Program::ModelSelfLight, Some(base))];
    let kept = WorldDraw {
        first_vertex: 3,
        first_index: 3,
        kept: Some(1),
        ..object_draw(0, [0.0; 4])
    };
    let world = r
        .create_world_with(&g, &own, &surfaces, &[object_draw(0, [0.0; 4]), kept], None)
        .map_err(fail("world"))?;
    ensure_eq!(world.object_draw_count(), 2, "object draws");
    // Its own vertices, a 16-bit range of 3 (8 bytes), two draw records.
    let want = (own.vertices.len() + 8 + 2 * crate::world::DRAW_BYTES) as u64;
    ensure_eq!(world.object_gpu_bytes(), want, "object bytes");
    let px = centre(&mut r, frame(world, None)).await?;
    expect_near(px, [0, 255, 0], "the draw from the kept chunk")?;
    for bad in [
        WorldDraw {
            kept: Some(0),
            ..kept
        },
        WorldDraw {
            first_index: 6,
            ..kept
        },
    ] {
        ensure!(
            r.create_world_with(&g, &own, &surfaces, &[bad], None)
                .is_err(),
            "a draw outside the kept geometry accepted: {bad:?}"
        );
    }
    r.keep_geometry(8, 0, &vertices, &indices);
    ensure_eq!(
        (r.kept_geometry_set(), r.kept_geometry().0),
        (Some(8), 1),
        "another set replaces the kept"
    );
    ensure!(
        r.create_world_with(&g, &own, &surfaces, &[kept], None)
            .is_err(),
        "a chunk of a set no longer kept accepted"
    );
    Ok(String::new())
}

/// A skinned progressive mesh of two detail windows, each a
/// screen-covering triangle: window 0 green, window 1 red (texels of
/// [`quadrants`], self-lit). Its sphere's measure m = r / d² at d = 1
/// chooses the window (object-detail-level.md 4): with 16 × 16 pixels and
/// a 90° field of view P_lo = 455.11 / 256, P_hi = 7281.78 / 256, and
/// window 1 is drawn while (m − P_lo) / (P_hi − P_lo) < 1/4.
pub async fn objects_draw_their_detail_window(make: Make<'_>) -> Outcome {
    let mut r = make();
    let base = quadrants(&r);
    let q = |v: f32| (v * 32767.0 / 12.0).floor() as i16;
    let uv = |u: f32, v: f32| [(u * 32767.0 / 16.0) as i16, (v * 32767.0 / 16.0) as i16];
    let mut vertices = Vec::new();
    for texel in [uv(0.75, 0.25), uv(0.25, 0.25)] {
        for [x, y] in [[-3.0, -3.0], [-3.0, 9.0], [9.0, -3.0]] {
            vertices.extend(model_vertex([q(x), q(y), 0], UP, texel));
        }
    }
    let objects = ObjectGeometry {
        vertices,
        indices: vec![0, 1, 2, 3, 4, 5],
        windows: vec![
            crate::world::DetailWindow::new(0, 1),
            crate::world::DetailWindow::new(3, 1),
        ],
    };
    let g = geom(Layout::VertexLit, 0, 0, [0; 8]);
    let surfaces = [surface(Program::ModelSelfLight, Some(base))];
    let draw = WorldDraw {
        index_count: 6,
        windows: [0, 2],
        ..object_draw(0, [0.0; 4])
    };
    let world = r
        .create_world_with(&g, &objects, &surfaces, &[draw], None)
        .map_err(fail("world"))?;
    let at = |r: &Renderer, radius: f32| {
        r.place_draw(&world, 0, &draw.transform, [0.0, 0.0, 1.0, radius]);
    };
    let green = [0, 255, 0];
    for (radius, lod, want, what) in [
        (100.0, 1.0, green, "near: window 0"),
        (1.0, 1.0, [255, 0, 0], "far: the coarsest"),
        (8.0, 1.0, [255, 0, 0], "a quarter less a little: window 1"),
        (8.0, 1.2, green, "a higher detail: window 0"),
    ] {
        at(&r, radius);
        let mut f = frame(world.clone(), None);
        f.geometry_lod = lod;
        expect_near(centre(&mut r, f).await?, want, what)?;
    }
    // A window beyond the draw's range, or beyond the windows, fails.
    for bad in [
        WorldDraw {
            index_count: 3,
            ..draw
        },
        WorldDraw {
            windows: [1, 2],
            ..draw
        },
    ] {
        ensure!(
            r.create_world_with(&g, &objects, &surfaces, &[bad], None)
                .is_err(),
            "a window outside accepted: {bad:?}"
        );
    }
    Ok(String::new())
}

/// A static progressive visual of two detail windows (ogf.md 8.3), each a
/// screen-covering triangle of its own vertex colour: window 0 green,
/// window 1 red, chosen as for objects (see
/// [`objects_draw_their_detail_window`]); the visual is drawn alone,
/// its call merged with no other.
pub async fn static_progressive_visuals_draw_their_detail_window(make: Make<'_>) -> Outcome {
    let mut r = make();
    let white = r.create_rgba_texture(1, 1, &[255; 4]);
    let mut data = Vec::new();
    for colour in [[0, 0x7F, 0, 0xFF], [0, 0, 0x7F, 0xFF]] {
        let mut rest = [0u8; 8];
        rest[..4].copy_from_slice(&colour);
        for [x, y] in [[-3.0, -3.0], [-3.0, 9.0], [9.0, -3.0]] {
            data.extend(vertex([x, y, 1.0], 0, 0, rest));
        }
    }
    let g = LevelGeom {
        header: None,
        vertex_buffers: vec![VertexBuffer {
            elements: Layout::VertexLit.elements(),
            layout: Some(Layout::VertexLit),
            stride: 32,
            vertex_count: 6,
            data,
        }],
        index_buffers: vec![vec![0, 1, 2, 3, 4, 5]],
        progressive_meshes: Vec::new(),
    };
    let objects = ObjectGeometry {
        windows: vec![
            crate::world::DetailWindow::new(0, 1),
            crate::world::DetailWindow::new(3, 1),
        ],
        ..ObjectGeometry::default()
    };
    let surfaces = [surface(Program::VertexLit, Some(white))];
    let visual = WorldDraw {
        index_count: 6,
        windows: [0, 2],
        ..draw(0, None)
    };
    let world = r
        .create_world_from(&mut g.source(), &objects, &surfaces, &[visual], None)
        .map_err(fail("world"))?;
    let (green, red) = ([0, 0xFE, 0], [0xFE, 0, 0]);
    for (radius, lod, want, what) in [
        (100.0, 1.0, green, "near: window 0"),
        (1.0, 1.0, red, "far: the coarsest"),
        (8.0, 1.2, green, "a higher detail: window 0"),
    ] {
        r.place_draw(&world, 0, &IDENTITY, [0.0, 0.0, 1.0, radius]);
        let mut f = frame(world.clone(), None);
        f.geometry_lod = lod;
        expect_near(centre(&mut r, f).await?, want, what)?;
    }
    let [merged, single, ..] = r.world_calls_emitted();
    ensure_eq!((merged, single), (0, 1), "merged and single calls");
    Ok(String::new())
}

/// Placing a draw after the world is made: hidden with a radius of 0,
/// shown again, moved (objects switching online and offline).
pub async fn placed_draws_hide_show_and_move(make: Make<'_>) -> Outcome {
    let mut r = make();
    let base = quadrants(&r);
    let g = geom(Layout::VertexLit, 0, 0, [0; 8]);
    let surfaces = [
        surface(Program::ModelSelfLight, Some(base)),
        surface(Program::Model, None),
    ];
    // Draw 0 is left out (a model surface on a level draw), so the object
    // is draw 1 given, the first kept.
    let draws = [draw(1, None), object_draw(0, [0.0; 4])];
    let world = r
        .create_world_with(&g, &object_geometry(UP), &surfaces, &draws, None)
        .map_err(fail("world"))?;
    ensure_eq!(world.skipped(), 1, "skipped");
    let shown = draws[1];
    expect_near(
        centre(&mut r, frame(world.clone(), None)).await?,
        [0, 255, 0],
        "shown",
    )?;
    r.place_draw(&world, 1, &shown.transform, [0.0, 0.0, 1.0, 0.0]);
    expect_near(
        centre(&mut r, frame(world.clone(), None)).await?,
        [0, 0, 0],
        "hidden",
    )?;
    r.place_draw(&world, 1, &shown.transform, shown.sphere);
    expect_near(
        centre(&mut r, frame(world.clone(), None)).await?,
        [0, 255, 0],
        "shown again",
    )?;
    // Moved behind the eye: not in view.
    let mut behind = shown.transform;
    behind[3] = [0.0, 0.0, -5.0, 1.0];
    r.place_draw(&world, 1, &behind, [0.0, 0.0, -5.0, 10.0]);
    expect_near(
        centre(&mut r, frame(world.clone(), None)).await?,
        [0, 0, 0],
        "moved",
    )?;
    // A draw left out, or beyond the list, is ignored.
    r.place_draw(&world, 0, &IDENTITY, [0.0; 4]);
    r.place_draw(&world, 7, &IDENTITY, [0.0; 4]);
    Ok(String::new())
}

/// The first-person list (hud-first-person-model.md 5.3): a world object
/// (red) and a first-person one (green), each the screen-covering triangle
/// of [`object_geometry`], self-lit. The first-person draw is drawn first
/// with its own projection in the depth range [0, 0.02] and left out of
/// the world's steps: behind the red at depth 5 it still shows; the world
/// in front of depth 0.02 (nearer than about 0.102 m here) still covers
/// it; with its projection moving it off the centre, the red shows there,
/// it not being drawn again by the world's steps.
pub async fn first_person_models_draw_first_in_their_depth_range(make: Make<'_>) -> Outcome {
    let mut r = make();
    let red = r.create_rgba_texture(1, 1, &[255, 0, 0, 255]);
    let green = r.create_rgba_texture(1, 1, &[0, 255, 0, 255]);
    let g = geom(Layout::VertexLit, 0, 0, [0; 8]);
    let surfaces = [
        surface(Program::ModelSelfLight, Some(red)),
        surface(Program::ModelSelfLight, Some(green)),
    ];
    let world_at = |r: &mut Renderer, z: f32| {
        let draws = [
            object_draw_at(0, [0.0; 4], z),
            WorldDraw {
                sphere: [0.0, 0.0, 5.0, 10.0],
                ..object_draw_at(1, [0.0; 4], 5.0)
            },
        ];
        r.create_world_with(&g, &object_geometry(TOWARDS), &surfaces, &draws, None)
            .map_err(fail("world"))
    };
    let world = world_at(&mut r, 1.0)?;
    let plain = frame(world.clone(), None);
    let projection = plain.projection;
    expect_near(
        centre(&mut r, plain).await?,
        [255, 0, 0],
        "without the list",
    )?;
    let first_person = |world: World, projection: Mat4| WorldFrame {
        first_person: Some(FirstPersonFrame {
            projection,
            draws: vec![1],
        }),
        ..frame(world, None)
    };
    expect_near(
        centre(&mut r, first_person(world.clone(), projection)).await?,
        [0, 255, 0],
        "drawn first, in front of the world",
    )?;
    // Clip x moved by 4 w: the green triangle (x + y < 6 at depth 1, in
    // view units) starts right of the screen.
    let mut moved = projection;
    for row in &mut moved {
        row[0] += 4.0 * row[3];
    }
    expect_near(
        centre(&mut r, first_person(world, moved)).await?,
        [255, 0, 0],
        "its own projection, not drawn again",
    )?;
    // The world at depth 0.1001 is at depth about 0.001, in front of the
    // first-person list's 0.0196.
    let near = world_at(&mut r, 0.1001)?;
    expect_near(
        centre(&mut r, first_person(near, projection)).await?,
        [255, 0, 0],
        "the depth range [0, 0.02]",
    )?;
    Ok(String::new())
}

/// The first-person model lit as the player (hud-first-person-model.md
/// 5.4): a first-person draw (white, its normal up) of the screen-covering
/// triangle of [`object_geometry`] under ambient 0.1 and hemisphere 0.4.
/// With element 1 (model-shading.md 7) its light is Q: 0.1 with the
/// `L_dynamic_props` it was made with (0, 0, 0, 0), C = 0.2; the props
/// the frame gives it ([`Renderer::light_draw`], the player's sky
/// visibility 1: w = 0.5) make Q = 0.3, C = 0.6. With the player's slot it
/// takes element 0: the cell of a half-green floor below it (the floor
/// hidden from the camera), lerp 0, φ = (2 + 2)² / 100² ≈ 0: light ≈
/// (0, 0.5, 0), C ≈ (0, 1, 0); without the slot again Q.
pub async fn first_person_models_are_lit_as_the_player(make: Make<'_>) -> Outcome {
    use crate::world::{ProjectedCell, ProjectedFrame, ProjectedReceiver, cell_view_projection};
    let mut r = make();
    let half_green = r.create_rgba_texture(1, 1, &[0, 128, 0, 0]);
    let white = r.create_rgba_texture(1, 1, &[255; 4]);
    // The floor at y = −1 over x in [−4, 4], z in [−2, 6] (clockwise seen
    // from above by the cell's camera).
    let floor: Vec<u8> = [
        [-4.0, -1.0, -2.0],
        [-4.0, -1.0, 6.0],
        [4.0, -1.0, 6.0],
        [4.0, -1.0, -2.0],
    ]
    .into_iter()
    .flat_map(|p| vertex(p, 0, 0, [0xFF, 0xFF, 0xFF, 0xFF, 0, 0, 0, 0]))
    .collect();
    let g = LevelGeom {
        header: None,
        vertex_buffers: vec![VertexBuffer {
            elements: Layout::VertexLit.elements(),
            layout: Some(Layout::VertexLit),
            stride: 32,
            vertex_count: 4,
            data: floor,
        }],
        index_buffers: vec![vec![0, 1, 2, 0, 2, 3]],
        progressive_meshes: Vec::new(),
    };
    let surfaces = [
        surface(Program::SelfLight, Some(half_green)),
        surface(Program::Model, Some(white)),
    ];
    let draws = [
        WorldDraw {
            surface: 0,
            index_count: 6,
            sphere: [0.0, -1.0, 2.0, 6.0],
            ..draw(0, None)
        },
        object_draw(1, [0.0; 4]),
    ];
    let world = r
        .create_world_with(&g, &object_geometry(UP), &surfaces, &draws, None)
        .map_err(fail("world"))?;
    let (centre_p, h) = ([0.0, 0.0, 2.0], 2.2);
    let cell = Arc::new(ProjectedCell {
        version: 1,
        slot: 0,
        view_projection: cell_view_projection(centre_p, h),
        clear: [128, 0, 0, 0],
        draws: vec![0],
    });
    let lit = |world: World, receiver: bool| {
        let mut f = frame(world, None);
        f.light.ambient = [0.1; 3];
        f.light.hemi = [0.4; 3];
        f.first_person = Some(FirstPersonFrame {
            projection: f.projection,
            draws: vec![1],
        });
        f.drawn = Some(Arc::new(vec![false, true]));
        f.projected = Some(ProjectedFrame {
            cells: vec![cell.clone()],
            receivers: if receiver {
                vec![ProjectedReceiver {
                    draw: 1,
                    slot: 0,
                    centre: centre_p,
                    h,
                }]
            } else {
                Vec::new()
            },
            lerp: 0.0,
        });
        f
    };
    expect_near(
        centre(&mut r, lit(world.clone(), false)).await?,
        [51, 51, 51],
        "element 1, the props it was made with",
    )?;
    r.light_draw(&world, 1, [0.0, 0.0, 0.0, 0.5]);
    expect_near(
        centre(&mut r, lit(world.clone(), false)).await?,
        [153, 153, 153],
        "element 1, the frame's props",
    )?;
    expect_near(
        centre(&mut r, lit(world.clone(), true)).await?,
        [0, 255, 0],
        "element 0, the player's cell",
    )?;
    expect_near(
        centre(&mut r, lit(world, false)).await?,
        [153, 153, 153],
        "element 1 again without the slot",
    )?;
    Ok(String::new())
}

/// A cube map whose six 4 × 4 faces (+x, −x, +y, −y, +z, −z) each have
/// one colour (BGRA), so filtering near a face's centre stays on it.
fn faces_cube(r: &Renderer, faces: [[u8; 4]; 6]) -> Result<Texture, Problem> {
    let data: Vec<u8> = faces.iter().flat_map(|f| f.repeat(16)).collect();
    let file = file(4, 4, 0, true, PixelFormat::BGRA8, &data);
    let dds = Dds::parse(&file).map_err(|e| Problem::Fail(format!("dds: {e}")))?;
    r.create_texture("", &dds)
        .map_err(|e| Problem::Fail(format!("texture: {e}")))
}

pub async fn environment_mapped_models(make: Make<'_>) -> Outcome {
    let mut r = make();
    // A base texel with alpha 0: the environment's texel shows:
    // C = 2 · Q · lerp(E, B, B.a) with Q = 0.5 (ambient).
    let base = r.create_rgba_texture(1, 1, &[255, 255, 255, 0]);
    let mut env = surface(Program::ModelEnv, Some(base));
    let colours: [[u8; 4]; 6] = std::array::from_fn(|i| [0, 40 * i as u8, 200, 255]);
    env.env = Some(faces_cube(&r, colours)?);
    let ambient = |l: &mut WorldLight| l.ambient = [0.5; 3];
    // At 40 m every view direction is near (0, 0, 1). Reflected about the
    // normal facing the camera it points back along −z: face 5. About the
    // upward normal it keeps going along +z: face 4. About a normal halfway
    // between the camera and ±x (±y) it points along ±x (±y): faces 0 – 3.
    // So every face's own texels show (on WebGL 2 too, where a cube can't
    // be drawn as a flat quad, #492).
    let normals = [
        ([255, 127, 0], 0, "+x"),
        ([0, 127, 0], 1, "−x"),
        ([127, 255, 0], 2, "+y"),
        ([127, 0, 0], 3, "−y"),
        (UP, 4, "past the upward normal"),
        (TOWARDS, 5, "towards the camera"),
    ];
    for (normal, face, what) in normals {
        let geometry = object_geometry(normal);
        let px = object_pixel_at(&mut r, &geometry, env.clone(), [0.0; 4], ambient, 40.0).await?;
        expect_near(px, [200, 40 * face, 0], &format!("reflected {what}"))?;
    }
    Ok(String::new())
}

/// A quad of particle-drawing.md 4.4 at depth `z` spanning `x0 … x1` and
/// `y0 … y1`, coloured `argb`: vertices X − A − B, X − A + B, X + A − B,
/// X + A + B (clockwise on screen, as a facing sprite).
fn sprite(x0: f32, x1: f32, y0: f32, y1: f32, z: f32, argb: u32) -> Vec<ParticleVertex> {
    [
        ([x0, y0, z], [0.0, 1.0]),
        ([x0, y1, z], [0.0, 0.0]),
        ([x1, y0, z], [1.0, 1.0]),
        ([x1, y1, z], [1.0, 0.0]),
    ]
    .into_iter()
    .map(|(position, uv)| ParticleVertex {
        position,
        colour: argb,
        uv,
    })
    .collect()
}

fn pass(program: ParticleProgram, blend: ParticleBlend, base: &Texture) -> ParticlePass {
    ParticlePass {
        program,
        blend,
        depth_write: program == ParticleProgram::Set,
        clamp: true,
        base: Some(base.clone()),
        distort: None,
    }
}

fn batch(
    pass: ParticlePass,
    queue: ParticleQueue,
    key: f32,
    vertices: Vec<ParticleVertex>,
) -> ParticleBatch {
    ParticleBatch {
        pass,
        queue,
        cull: ParticleCull::None,
        key,
        vertices,
    }
}

/// Pixels of `frame` at `size` × `size`.
async fn pixels(renderer: &mut Renderer, frame: WorldFrame, size: u32) -> Result<Vec<u8>, Problem> {
    let list = DrawList {
        world: Some(frame),
        ..Default::default()
    };
    let image = capture(renderer, &list, size, size).await?;
    ensure_eq!(image.len(), (size * size * 4) as usize, "captured bytes");
    Ok(image)
}

/// The colour channels at (`x`, `y`) of `pixels` `size` wide.
fn at(pixels: &[u8], size: u32, x: u32, y: u32) -> [u8; 3] {
    rgb(pixel(pixels, size, x, y))
}

/// A black self-lit triangle at depth 1 behind everything.
fn black_world(r: &mut Renderer) -> Result<World, Problem> {
    let black = r.create_rgba_texture(1, 1, &[0, 0, 0, 255]);
    let g = geom(Layout::VertexLit, 0, 0, [0; 8]);
    r.create_world(
        &g,
        &[surface(Program::SelfLight, Some(black))],
        &[draw(0, None)],
        None,
    )
    .map_err(fail("world"))
}

/// detail-objects.md 6: an instance of a still model lit by the ambient
/// colour (texel × colour × 2), an instance whose texels fail the alpha
/// test cut away, both faces drawn, a swaying instance's colour within its
/// pulse's range, and an instance turned and scaled.
pub async fn detail_objects_are_cut_lit_and_swayed(make: Make<'_>) -> Outcome {
    let mut r = make();
    let world = black_world(&mut r)?;
    // Left texel opaque white, right texel white below the reference.
    let texture = r.create_rgba_texture(2, 1, &[255, 255, 255, 255, 255, 255, 255, 128]);
    // A unit quad standing on y = 0, x −0.5 … 0.5, its texels at u.
    let quad = |u: f32, clockwise: bool| {
        let v = [
            ([-0.5, 0.0, 0.0], [u, 0.5]),
            ([0.5, 0.0, 0.0], [u, 0.5]),
            ([-0.5, 1.0, 0.0], [u, 0.5]),
            ([0.5, 1.0, 0.0], [u, 0.5]),
        ];
        let i: &[u16] = if clockwise {
            &[0, 2, 1, 1, 2, 3]
        } else {
            &[0, 1, 2, 2, 1, 3]
        };
        DetailGeometry::new(&v, i)
    };
    r.set_details(
        &[quad(0.25, false), quad(0.75, false), quad(0.25, true)],
        &texture,
        true,
        16,
    );
    let size = 64;
    let at_ = |p: &[u8], x: u32, y: u32| at(p, size, x, y);
    let mut f = frame(world, None);
    f.light.ambient = [0.25; 3];
    // In front of the world's triangle (depth 1).
    let instance =
        |x: f32, scale: f32, turn: f32| [x, -0.2, 0.8, scale, turn.cos(), turn.sin(), 0.0, 0.0];
    let details = |instances: Vec<[f32; 8]>, draws: Vec<DetailDraw>| DetailFrame {
        instances: Arc::new(instances),
        draws,
        sway: [0.0, 0.0, 1.0, 1.0, 1.0],
        time: 0.0,
    };
    let one = |model, list, first| DetailDraw {
        model,
        list,
        first,
        count: 1,
    };
    // Model 0 at the centre, model 1 (cut) left, model 2 (wound the other
    // way: both faces drawn) right.
    f.details = Some(details(
        vec![
            instance(0.0, 0.4, 0.0),
            instance(-0.5, 0.4, 0.0),
            instance(0.5, 0.4, 0.0),
        ],
        vec![one(0, STILL, 0), one(1, STILL, 1), one(2, STILL, 2)],
    ));
    let p = pixels(&mut r, f.clone(), size).await?;
    expect_near(pixel(&p, size, 32, 30), [128, 128, 128], "ambient × 2")?;
    ensure_eq!(at_(&p, 8, 30), [0, 0, 0], "cut by the alpha test");
    expect_near(pixel(&p, size, 56, 30), [128, 128, 128], "the other face")?;
    // Turned a quarter about y, the quad is seen edge on: nothing at the
    // centre; scaled by 0.5 it no longer reaches the top.
    f.details = Some(details(
        vec![instance(0.0, 0.4, std::f32::consts::FRAC_PI_2)],
        vec![one(0, STILL, 0)],
    ));
    let p = pixels(&mut r, f.clone(), size).await?;
    ensure_eq!(at_(&p, 25, 30), [0, 0, 0], "edge on");
    f.details = Some(details(
        vec![instance(0.0, 0.2, 0.0)],
        vec![one(0, STILL, 0)],
    ));
    let p = pixels(&mut r, f.clone(), size).await?;
    ensure_eq!(at_(&p, 32, 28), [0, 0, 0], "half height");
    expect_near(pixel(&p, size, 32, 36), [128, 128, 128], "half height")?;
    // Sway 1 without amplitude: in place, the colour × (0.9 + 0.25
    // max(0, γ) φ).
    f.details = Some(details(
        vec![instance(0.0, 0.4, 0.0)],
        vec![one(0, SWAY_1, 0)],
    ));
    let p = pixels(&mut r, f, size).await?;
    let c = at_(&p, 32, 30)[0];
    ensure!((114..=147).contains(&c), "swaying colour {c}");
    Ok(String::new())
}

/// frame-presentation.md 1.1, 3.1, 3.5: at `r__supersample` 2 the world is
/// drawn into a target √2 times the screen per axis and reduced by one
/// bilinear sample per pixel; with the identity in force white stays white.
pub async fn the_presentation_reduces_a_supersampled_target(make: Make<'_>) -> Outcome {
    let mut r = make();
    let white = r.create_rgba_texture(1, 1, &[255; 4]);
    let world = black_world(&mut r)?;
    // A white sprite over the left half, its edge off the pixel grid.
    let left = batch(
        pass(ParticleProgram::Set, ParticleBlend::Off, &white),
        ParticleQueue::Early,
        1.0,
        sprite(-2.0, 0.005, -2.0, 2.0, 0.5, 0xFFFF_FFFF),
    );
    let size = 128;
    let mut f = frame(world.clone(), None);
    f.particles = vec![left.clone()];
    let straight = pixels(&mut r, f.clone(), size).await?;
    f.presentation = Presentation {
        supersample: 2,
        ..Default::default()
    };
    f.effects = Some(ScreenEffects::identity());
    let reduced = pixels(&mut r, f, size).await?;
    // 128 · √2 = 181.02: 181, made even.
    ensure_eq!(
        r.presentation_target(),
        Some(((180, 180), true)),
        "presentation target"
    );
    ensure_eq!(at(&reduced, size, 8, 64), [255, 255, 255], "left");
    ensure_eq!(at(&reduced, size, 120, 64), [0, 0, 0], "right");
    // The edge's pixel blends texels of both sides, where the screen's
    // own frame has one or the other.
    let edge: Vec<u8> = (60..72).map(|x| at(&reduced, size, x, 64)[0]).collect();
    ensure!(edge.iter().any(|&v| v > 0 && v < 255), "{edge:?}");
    let edge: Vec<u8> = (60..72).map(|x| at(&straight, size, x, 64)[0]).collect();
    ensure!(edge.iter().all(|&v| v == 0 || v == 255), "{edge:?}");
    Ok(String::new())
}

/// particle-drawing.md sections 4.5 – 7: blended effects back to front by
/// key, the `SET` alpha test, culling, and the distortion target composed
/// into the frame.
pub async fn particles_queue_blend_cull_and_distort(make: Make<'_>) -> Outcome {
    let mut r = make();
    let white = r.create_rgba_texture(1, 1, &[255; 4]);
    let world = black_world(&mut r)?;
    let blend = |key, argb| {
        batch(
            pass(ParticleProgram::Blended, ParticleBlend::Alpha, &white),
            ParticleQueue::Strict,
            key,
            sprite(-0.25, 0.25, -0.25, 0.25, 0.5, argb),
        )
    };
    // Half-transparent red farther (larger key) and green nearer, queued
    // nearer first: drawn back to front, green over red.
    let mut f = frame(world.clone(), None);
    f.particles = vec![blend(1.0, 0x8000_FF00), blend(2.0, 0x80FF_0000)];
    let p = pixels(&mut r, f, 64).await?;
    let c = pixel(&p, 64, 32, 32);
    // Red at half over black, then green at half over that: (64, 128, 0).
    expect_near(c, [64, 128, 0], "green over red")?;
    // `SET` passes alpha above 200 only (199 and 202 here: 200 itself rounds
    // either way in the unit); culling of clockwise faces drops
    // a facing sprite.
    let mut f = frame(world.clone(), None);
    let mut culled = blend(1.0, 0xFFFF_FFFF);
    culled.cull = ParticleCull::Clockwise;
    f.particles = vec![
        batch(
            pass(ParticleProgram::Set, ParticleBlend::Off, &white),
            ParticleQueue::Early,
            1.0,
            sprite(-0.25, 0.0, -0.25, 0.25, 0.5, 0xC7FF_FFFF),
        ),
        batch(
            pass(ParticleProgram::Set, ParticleBlend::Off, &white),
            ParticleQueue::Early,
            1.0,
            sprite(0.0, 0.25, -0.25, 0.25, 0.5, 0xCAFF_FFFF),
        ),
        culled,
    ];
    let p = pixels(&mut r, f, 64).await?;
    ensure_eq!(at(&p, 64, 28, 32), [0, 0, 0], "alpha 199 is cut");
    ensure_eq!(at(&p, 64, 36, 32), [255, 255, 255], "alpha 202 passes");
    let mut f = frame(world.clone(), None);
    let mut kept = blend(1.0, 0xFFFF_FFFF);
    kept.cull = ParticleCull::CounterClockwise;
    f.particles = vec![kept];
    let p = pixels(&mut r, f, 64).await?;
    ensure_eq!(
        at(&p, 64, 32, 32),
        [255, 255, 255],
        "counter-clockwise culling"
    );

    // Distortion: a white sprite over the left half; a distortion sprite
    // over the screen whose texel's red is 1 offsets every scene look-up
    // by (1 − 0.5) · 0.05 of the width to the right.
    let size = 256;
    let left = batch(
        pass(ParticleProgram::Set, ParticleBlend::Off, &white),
        ParticleQueue::Early,
        1.0,
        sprite(-2.0, 0.0, -2.0, 2.0, 0.5, 0xFFFF_FFFF),
    );
    let mut f = frame(world.clone(), None);
    f.particles = vec![left.clone()];
    let plain = pixels(&mut r, f, size).await?;
    ensure_eq!(at(&plain, size, 124, 128), [255, 255, 255], "plain");
    let red = r.create_rgba_texture(1, 1, &[255, 127, 0, 255]);
    let mut distort = pass(ParticleProgram::Distort, ParticleBlend::Alpha, &white);
    distort.distort = Some(red);
    let mut f = frame(world.clone(), None);
    f.particles = vec![
        left.clone(),
        batch(
            distort,
            ParticleQueue::Distortion,
            1.0,
            sprite(-2.0, 2.0, -2.0, 2.0, 0.4, 0xFFFF_FFFF),
        ),
    ];
    // Drawn straight to the screen (r__supersample 1, no effect), the
    // first frame's distortion is not shown; the next frame goes through
    // the target and is presented with postprocess_d
    // (frame-presentation.md 3.1, particle-drawing.md 6.3).
    let first = pixels(&mut r, f.clone(), size).await?;
    ensure_eq!(at(&first, size, 124, 128), [255, 255, 255], "not shown");
    ensure_eq!(
        r.presentation_target(),
        Some(((size, size), false)),
        "presentation target, first frame"
    );
    let shifted = pixels(&mut r, f, size).await?;
    ensure_eq!(
        r.presentation_target(),
        Some(((size, size), true)),
        "presentation target, next frame"
    );
    // About 6 pixels: at 124 the scene is read from 130, right of the edge.
    ensure_eq!(at(&shifted, size, 124, 128), [0, 0, 0], "shifted");
    // The renderer's own colour base (127, no hand-over) scales by
    // 254/255 (frame-presentation.md 3.5).
    ensure_eq!(at(&shifted, size, 112, 128), [254, 254, 254], "still white");
    // A frame after one with a distortion pass goes through the target;
    // the next goes straight to the screen again.
    let mut f = frame(world.clone(), None);
    f.particles = vec![left.clone()];
    pixels(&mut r, f.clone(), size).await?;
    ensure_eq!(
        r.presentation_target(),
        Some(((size, size), true)),
        "presentation target, the frame after"
    );
    let again = pixels(&mut r, f, size).await?;
    ensure_eq!(
        r.presentation_target(),
        Some(((size, size), false)),
        "presentation target, again"
    );
    ensure_eq!(at(&again, size, 124, 128), [255, 255, 255], "again");

    // A distortion list whose sprites all lie off the screen is presented
    // as one drawn that changes nothing (a black vertex colour: alpha 0),
    // without its pass (#433).
    let mut drawn: i64 = 0;
    let mut presented = Vec::new();
    for x in [-2.0, 3.0] {
        let mut distort = pass(ParticleProgram::Distort, ParticleBlend::Alpha, &white);
        distort.distort = Some(r.create_rgba_texture(1, 1, &[255, 127, 0, 255]));
        let mut f = frame(world.clone(), None);
        f.particles = vec![
            left.clone(),
            batch(
                distort,
                ParticleQueue::Distortion,
                1.0,
                sprite(x, x + 4.0, -2.0, 2.0, 0.4, 0xFF00_0000),
            ),
        ];
        pixels(&mut r, f.clone(), size).await?;
        r.take_frame_stats();
        presented.push(pixels(&mut r, f, size).await?);
        ensure_eq!(
            r.presentation_target(),
            Some(((size, size), true)),
            "presentation target, distortion at x {x}"
        );
        let passes = i64::from(r.take_frame_stats().passes);
        drawn = if x < 0.0 { passes } else { drawn - passes };
    }
    ensure_eq!(drawn, 1, "the distortion pass left out");
    ensure!(
        presented.first() == presented.get(1),
        "not the same picture"
    );
    Ok(String::new())
}

/// A light pass whose frustum holds everything (clip (0, 0, ½, 1)).
fn everywhere(spot: bool, position: [f32; 4], colour: [f32; 3]) -> LightPass {
    let mut frustum = [[0.0; 4]; 4];
    frustum[3] = [0.0, 0.0, 0.5, 1.0];
    LightPass {
        spot,
        position,
        colour: [colour[0], colour[1], colour[2], 1.0],
        xform: frustum,
        frustum,
    }
}

/// A screen-covering billboard at depth ½ of the first set, black with
/// α = 128 (drawn by the blended pass only: 8 < α < 200).
fn half_black_billboard() -> crate::billboards::BillboardFrame {
    use crate::billboards::{BillboardDraw, BillboardFrame, BillboardVertex};
    let vertex = |position: [f32; 3]| {
        BillboardVertex {
            position0: position,
            position1: position,
            normal0: [0.0, 1.0, 0.0],
            normal1: [0.0, 1.0, 0.0],
            colour: [0, 0, 128, 0],
            uv0: [0.5, 0.5],
            uv1: [0.5, 0.5],
            rgbh0: [0; 4],
            rgbh1: [0; 4],
        }
        .packed()
    };
    let (a, b, c) = ([-2.0, -2.0, 0.5], [-2.0, 4.0, 0.5], [4.0, -2.0, 0.5]);
    BillboardFrame {
        vertices: Arc::new(vec![vertex(a), vertex(b), vertex(c)]),
        draws: vec![BillboardDraw {
            set: 0,
            first: 0,
            count: 3,
        }],
    }
}

/// dynamic-lights.md 6: a light pass adds 2 · B.rgb · B.a · a₁ · a₂ · c
/// to the image, c the light's colour times n · −l; with white
/// attenuation textures a₁ = a₂ = 1. The alpha test, a hidden draw and a
/// frustum missing the draw leave the image as it is.
pub async fn light_passes_add_to_the_image(make: Make<'_>) -> Outcome {
    let mut r = make();
    let white = r.create_rgba_texture(1, 1, &[255; 4]);
    let half = r.create_rgba_texture(1, 1, &[255, 255, 255, 128]);
    // A black vertex-lit triangle at depth 1 with normal (0, 1, 0).
    let g = geom(Layout::VertexLit, 0, 0, [0; 8]);
    let lit = |base: &Texture, alpha_ref| Surface {
        light: Some(LightElement {
            program: LightProgram::VertexLit,
            alpha_ref,
            priority: 1,
        }),
        ..surface(Program::VertexLit, Some(base.clone()))
    };
    let surfaces = [
        lit(&white, 0),
        lit(&half, 0),
        lit(&half, 200),
        Surface {
            light: Some(LightElement {
                program: LightProgram::VertexLit,
                alpha_ref: 0,
                priority: 2,
            }),
            ..surface(Program::VertexLit, Some(white.clone()))
        },
    ];
    let world = |r: &mut Renderer, surface| {
        r.create_world(&g, &surfaces, &[draw(surface, None)], None)
            .map_err(fail("world"))
    };
    // A point light far above (lit per vertex): n · −l ≈ 1.
    let light = everywhere(false, [0.0, 1000.0, 1.0, 0.0625], [0.25, 0.125, 0.0]);
    let lit_frame = |w| {
        let mut f = frame(w, None);
        f.lights = vec![light];
        f
    };
    // Without the attenuation textures no light pass is drawn.
    let w = world(&mut r, 0)?;
    expect_near(
        centre(&mut r, lit_frame(w.clone())).await?,
        [0, 0, 0],
        "no textures",
    )?;
    r.set_light_textures(LightTextures {
        att: white.clone(),
        attclip: white.clone(),
        attpoint: white.clone(),
    });
    expect_near(
        centre(&mut r, frame(w.clone(), None)).await?,
        [0, 0, 0],
        "unlit",
    )?;
    expect_near(
        centre(&mut r, lit_frame(w.clone())).await?,
        [128, 64, 0],
        "point",
    )?;
    // Two passes add.
    let mut f = lit_frame(w.clone());
    f.lights.push(light);
    expect_near(centre(&mut r, f).await?, [255, 128, 0], "two passes")?;
    // The billboards' blended pass follows the light passes (particle-
    // drawing.md 7.4; dynamic-lights.md 5.1): a black billboard of alpha ½
    // in front, which writes no depth, halves the added light.
    r.set_billboards(&[(white.clone(), white.clone())], 1);
    let mut f = lit_frame(w.clone());
    f.billboards = Some(half_black_billboard());
    expect_near(
        centre(&mut r, f).await?,
        [64, 32, 0],
        "blended billboard after the light passes",
    )?;
    r.clear_billboards();
    // B.a = ½ halves it; alpha 2 · ½ · c.a = 1 passes a reference of 200.
    let w = world(&mut r, 1)?;
    expect_near(
        centre(&mut r, lit_frame(w)).await?,
        [64, 32, 0],
        "half alpha",
    )?;
    let w = world(&mut r, 2)?;
    expect_near(
        centre(&mut r, lit_frame(w)).await?,
        [64, 32, 0],
        "alpha test passes",
    )?;
    // A light below the surface: n · −l < 0 adds nothing.
    let w = world(&mut r, 0)?;
    let mut f = frame(w.clone(), None);
    f.lights = vec![everywhere(false, [0.0, -1000.0, 1.0, 0.0625], [1.0; 3])];
    expect_near(centre(&mut r, f).await?, [0, 0, 0], "lit from behind")?;
    // A spot pass reads its projected coordinate: here (0, 0) / ½.
    let mut f = frame(w.clone(), None);
    f.lights = vec![everywhere(
        true,
        [0.0, 1000.0, 1.0, 0.125],
        [0.25, 0.125, 0.0],
    )];
    expect_near(centre(&mut r, f).await?, [128, 64, 0], "spot")?;
    // A frustum the draw's sphere misses.
    let mut away = light;
    away.frustum[3] = [0.0, 0.0, -1.0, 1.0];
    let mut f = frame(w.clone(), None);
    f.lights = vec![away];
    expect_near(
        centre(&mut r, f).await?,
        [0, 0, 0],
        "outside the light's frustum",
    )?;
    // A hidden draw (radius 0) is not lit.
    r.place_draw(&w, 0, &IDENTITY, [0.0, 0.0, 1.0, 0.0]);
    expect_near(centre(&mut r, lit_frame(w)).await?, [0, 0, 0], "hidden")?;
    // Priority 2 elements are never lit.
    let w = world(&mut r, 3)?;
    expect_near(centre(&mut r, lit_frame(w)).await?, [0, 0, 0], "priority 2")?;
    Ok(String::new())
}

/// glows.md 4, 6: glows add texel · b/255 · A after the strict-sorted
/// passes; `effects\glow` is hidden by nearer geometry, `effects\flare`
/// is not.
pub async fn glows_add_after_the_world(make: Make<'_>) -> Outcome {
    let mut r = make();
    let white = r.create_rgba_texture(1, 1, &[255; 4]);
    let world = black_world(&mut r)?;
    let glow = |program, z| ParticleBatch {
        pass: ParticlePass {
            program,
            blend: ParticleBlend::AlphaAdd,
            depth_write: false,
            clamp: true,
            base: Some(white.clone()),
            distort: None,
        },
        queue: ParticleQueue::Glow,
        cull: ParticleCull::CounterClockwise,
        key: 0.0,
        // b = 128 in all four channels: 128/255 · 128/255 added.
        vertices: sprite(-0.25, 0.25, -0.25, 0.25, z, 0x8080_8080),
    };
    let mut f = frame(world.clone(), None);
    f.particles = vec![glow(ParticleProgram::Glow, 0.5)];
    expect_near(centre(&mut r, f).await?, [64, 64, 64], "a glow in front")?;
    let mut f = frame(world.clone(), None);
    f.particles = vec![glow(ParticleProgram::Glow, 2.0)];
    expect_near(
        centre(&mut r, f).await?,
        [0, 0, 0],
        "a glow behind the triangle",
    )?;
    let mut f = frame(world, None);
    f.particles = vec![glow(ParticleProgram::Flare, 2.0)];
    expect_near(
        centre(&mut r, f).await?,
        [64, 64, 64],
        "a flare behind the triangle",
    )?;
    Ok(String::new())
}

/// bullet-tracers.md 4.7: tracers add texel · colour · A after the world,
/// with culling off, the alpha test against 32 and the depth test on.
pub async fn tracers_add_after_the_world(make: Make<'_>) -> Outcome {
    let mut r = make();
    let white = r.create_rgba_texture(1, 1, &[255; 4]);
    let world = black_world(&mut r)?;
    let tracer = |z, argb, reversed: bool| {
        let (x0, x1) = if reversed {
            (0.25, -0.25)
        } else {
            (-0.25, 0.25)
        };
        ParticleBatch {
            pass: ParticlePass {
                program: ParticleProgram::Tracer,
                blend: ParticleBlend::AlphaAdd,
                depth_write: false,
                clamp: true,
                base: Some(white.clone()),
                distort: None,
            },
            queue: ParticleQueue::Tracer,
            cull: ParticleCull::None,
            key: 0.0,
            vertices: sprite(x0, x1, -0.25, 0.25, z, argb),
        }
    };
    let cases = [
        (
            tracer(0.5, 0xff80_8080, false),
            [128, 128, 128],
            "a tracer in front",
        ),
        (
            tracer(0.5, 0xff80_8080, true),
            [128, 128, 128],
            "wound the other way",
        ),
        (
            tracer(2.0, 0xff80_8080, false),
            [0, 0, 0],
            "behind the triangle",
        ),
        (
            tracer(0.5, 0x20ff_ffff, false),
            [0, 0, 0],
            "alpha 32 fails the test",
        ),
        (
            tracer(0.5, 0x22ff_ffff, false),
            [34, 34, 34],
            "alpha 34 passes",
        ),
    ];
    for (batch, expected, what) in cases {
        let mut f = frame(world.clone(), None);
        f.particles = vec![batch];
        expect_near(centre(&mut r, f).await?, expected, what)?;
    }
    Ok(String::new())
}

/// vr.md §Stereo rendering: a 3D world with two horizontally offset eyes and
/// asymmetric off-centre projections draws sequentially through one shared
/// single-sampled eye target into left/right viewports of an external
/// `WebGlFramebuffer` (`Destination::Framebuffer`), right-side up, with the
/// expected horizontal stereo parallax shift and gamma ramp.
pub async fn stereo_world_views_draw_into_external_framebuffer(make: Make<'_>) -> Outcome {
    use crate::gl::Consts as C;
    use crate::xr::{FovTangents, Pose, StereoEyeInput, StereoViews, XR_WORLD_NEAR};
    use crate::{Color, Destination};

    let mut r = make();
    let green = r.create_rgba_texture(1, 1, &[0, 255, 0, 255]);
    let blue = r.create_rgba_texture(1, 1, &[0, 0, 255, 255]);

    // Two vertical quads at `z = 2.0 m`, `x` in `[-0.25, +0.25]`:
    // - Draw 0 (upper half, `y` in `[0.0, +0.9]`, world `+y` up): green.
    // - Draw 1 (lower half, `y` in `[-0.9, 0.0]`, world `-y` down): blue.
    // Front-facing triangles are wound clockwise on screen (`+x` right, `+y` up).
    let quad_verts = |y0: f32, y1: f32| {
        let corners = [
            [-0.25, y0, 2.0],
            [-0.25, y1, 2.0],
            [0.25, y1, 2.0],
            [0.25, y0, 2.0],
        ];
        corners
            .into_iter()
            .flat_map(|p| vertex(p, 0, 0, [0xFF, 0xFF, 0xFF, 0xFF, 0, 0, 0, 0]))
            .collect::<Vec<u8>>()
    };
    let mut data = quad_verts(0.0, 0.9);
    data.extend(quad_verts(-0.9, 0.0));
    let g = LevelGeom {
        header: None,
        vertex_buffers: vec![VertexBuffer {
            elements: Layout::VertexLit.elements(),
            layout: Some(Layout::VertexLit),
            stride: 32,
            vertex_count: 8,
            data,
        }],
        index_buffers: vec![vec![0, 1, 2, 0, 2, 3]],
        progressive_meshes: Vec::new(),
    };
    let surfaces = [
        surface(Program::SelfLight, Some(green)),
        surface(Program::SelfLight, Some(blue)),
    ];
    let upper = WorldDraw {
        surface: 0,
        index_count: 6,
        sphere: [0.0, 0.45, 2.0, 2.0],
        ..draw(0, None)
    };
    let lower = WorldDraw {
        surface: 1,
        first_vertex: 4,
        index_count: 6,
        sphere: [0.0, -0.45, 2.0, 2.0],
        ..draw(1, None)
    };
    let world = r
        .create_world(&g, &surfaces, &[upper, lower], None)
        .map_err(fail("stereo world"))?;

    // External `132 × 64` `WebGlFramebuffer` (left `[0, 0, 66, 64]`, right
    // `[66, 0, 66, 64]` — below `target_size`'s `128` minimum so we also verify
    // `prepare_eye` sizes the shared scene target to one eye's exact viewport).
    let (eye_w, eye_h) = (66u32, 64u32);
    let (layer_w, layer_h) = (eye_w * 2, eye_h);
    let raw = r.gl().context().clone();
    let ext_tex = raw.create_texture().ok_or("no external texture")?;
    raw.bind_texture(C::TEXTURE_2D, Some(&ext_tex));
    raw.tex_storage_2d(C::TEXTURE_2D, 1, C::RGBA8, layer_w as i32, layer_h as i32);
    let ext_depth = raw.create_texture().ok_or("no external depth")?;
    raw.bind_texture(C::TEXTURE_2D, Some(&ext_depth));
    raw.tex_storage_2d(
        C::TEXTURE_2D,
        1,
        C::DEPTH_COMPONENT32F,
        layer_w as i32,
        layer_h as i32,
    );
    let ext_fb = raw.create_framebuffer().ok_or("no external framebuffer")?;
    raw.bind_framebuffer(C::DRAW_FRAMEBUFFER, Some(&ext_fb));
    raw.framebuffer_texture_2d(
        C::DRAW_FRAMEBUFFER,
        C::COLOR_ATTACHMENT0,
        C::TEXTURE_2D,
        Some(&ext_tex),
        0,
    );
    raw.framebuffer_texture_2d(
        C::DRAW_FRAMEBUFFER,
        C::DEPTH_ATTACHMENT,
        C::TEXTURE_2D,
        Some(&ext_depth),
        0,
    );
    r.gl().reset_state();

    let cleanup = |r: &Renderer| {
        let raw = r.gl().context();
        raw.bind_framebuffer(C::DRAW_FRAMEBUFFER, None);
        raw.bind_framebuffer(C::READ_FRAMEBUFFER, None);
        raw.delete_framebuffer(Some(&ext_fb));
        raw.delete_texture(Some(&ext_depth));
        raw.delete_texture(Some(&ext_tex));
        r.gl().reset_state();
    };

    let head = Pose {
        position: [0.0, 0.0, 0.0],
        orientation: [0.0, 0.0, 0.0, 1.0],
    };
    let ipd = 0.40f32;
    let stereo = StereoViews::new(
        head,
        [
            StereoEyeInput {
                pose: Pose {
                    position: [-ipd * 0.5, 0.0, 0.0],
                    orientation: head.orientation,
                },
                fov: FovTangents {
                    left: -1.20,
                    right: 0.80,
                    up: 1.0,
                    down: -1.0,
                },
                viewport: [0, 0, eye_w as i32, eye_h as i32],
            },
            StereoEyeInput {
                pose: Pose {
                    position: [ipd * 0.5, 0.0, 0.0],
                    orientation: head.orientation,
                },
                fov: FovTangents {
                    left: -0.80,
                    right: 1.20,
                    up: 1.0,
                    down: -1.0,
                },
                viewport: [eye_w as i32, 0, eye_w as i32, eye_h as i32],
            },
        ],
        XR_WORLD_NEAR,
        100.0,
    )
    .ok_or("invalid stereo rig")?;

    let mut f = frame(world, None);
    f.clear = [0.125, 0.0, 0.0];
    f.effects = Some(ScreenEffects::identity());
    f.stereo = Some(stereo.eyes);

    let list = DrawList {
        world: Some(f.clone()),
        ..Default::default()
    };
    let dest = Destination::Framebuffer(&ext_fb, [0, 0, layer_w as i32, layer_h as i32]);
    r.render(&dest, &list, Color::BLACK);

    let read_external = |r: &Renderer| -> Result<Vec<u8>, Problem> {
        let raw = r.gl().context();
        let err = raw.get_error();
        if err != C::NO_ERROR {
            return Err(Problem::Fail(format!("WebGL error 0x{err:x}")));
        }
        raw.bind_framebuffer(C::READ_FRAMEBUFFER, Some(&ext_fb));
        let mut out = vec![0u8; (layer_w * layer_h * 4) as usize];
        raw.read_pixels_with_opt_u8_array(
            0,
            0,
            layer_w as i32,
            layer_h as i32,
            C::RGBA,
            C::UNSIGNED_BYTE,
            Some(&mut out),
        )
        .map_err(|e| Problem::Fail(format!("readPixels: {e:?}")))?;
        r.gl().reset_state();
        Ok(out)
    };

    let check_result = (|| -> Result<String, Problem> {
        ensure_eq!(
            r.presentation_target(),
            None,
            "1x unramped stereo renders directly without allocating PostProcess target"
        );
        ensure_eq!(
            r.gpu_live_of(crate::gl::Owner::Targets).texture_bytes,
            0,
            "1x direct stereo allocates zero Owner::Targets bytes"
        );
        let rgba = read_external(&r)?;

        // Measure each eye's green (`+y` upper half, OpenGL rows `32..64`) and
        // blue (`-y` lower half, OpenGL rows `0..31`) pixel counts and horizontal
        // centroids within its `[0..eye_w)` local viewport (`d3d9_pixel_centres`
        // places the shared `y = 0` seam at exact pixel centre `y_win = 31.5`,
        // i.e. row `eye_h / 2 - 1 = 31`, where top-edge rasterization tie-breaks).
        let measure_eye = |buf: &[u8], x_offset: u32| {
            let mut green_top = 0u32;
            let mut green_bottom = 0u32;
            let mut blue_bottom = 0u32;
            let mut blue_top = 0u32;
            let mut sum_x = 0.0f64;
            let mut count = 0u32;
            let seam_y = eye_h / 2 - 1;
            for y in 0..eye_h {
                for lx in 0..eye_w {
                    let p = pixel(buf, layer_w, x_offset + lx, y);
                    let is_green = p[1] > 200 && p[0] < 20 && p[2] < 20;
                    let is_blue = p[2] > 200 && p[0] < 20 && p[1] < 20;
                    if is_green {
                        if y > seam_y {
                            green_top += 1;
                        } else if y < seam_y {
                            green_bottom += 1;
                        }
                        sum_x += f64::from(lx) + 0.5;
                        count += 1;
                    }
                    if is_blue {
                        if y < seam_y {
                            blue_bottom += 1;
                        } else if y > seam_y {
                            blue_top += 1;
                        }
                        sum_x += f64::from(lx) + 0.5;
                        count += 1;
                    }
                }
            }
            let mean_x = if count > 0 {
                sum_x / f64::from(count)
            } else {
                0.0
            };
            (green_top, green_bottom, blue_bottom, blue_top, mean_x)
        };

        let (lg_top, lg_bot, lb_bot, lb_top, left_x) = measure_eye(&rgba, 0);
        let (rg_top, rg_bot, rb_bot, rb_top, right_x) = measure_eye(&rgba, eye_w);

        ensure!(
            lg_top > 50 && lb_bot > 50 && lg_bot == 0 && lb_top == 0,
            "left eye orientation/coverage: green_top={lg_top} green_bot={lg_bot} blue_bot={lb_bot} blue_top={lb_top}"
        );
        ensure!(
            rg_top > 50 && rb_bot > 50 && rg_bot == 0 && rb_top == 0,
            "right eye orientation/coverage: green_top={rg_top} green_bot={rg_bot} blue_bot={rb_bot} blue_top={rb_top}"
        );

        // Analytical horizontal centres at `z = 2.0 m`, `ipd = 0.40 m`:
        // - Left eye (`eye.x = -0.20`, `l = -1.20, r = 0.80`): `ndc.x = +0.30` ->
        //   with `d3d9_pixel_centres` (`+0.5` px): `0.65 * 66 + 0.5 = 43.4`.
        // - Right eye (`eye.x = +0.20`, `l = -0.80, r = 1.20`): `ndc.x = -0.30` ->
        //   with `d3d9_pixel_centres` (`+0.5` px): `0.35 * 66 + 0.5 = 23.6`.
        ensure!(
            (left_x - 43.4).abs() < 1.5,
            "left eye horizontal centroid {left_x:.2} != 43.4"
        );
        ensure!(
            (right_x - 23.6).abs() < 1.5,
            "right eye horizontal centroid {right_x:.2} != 23.6"
        );
        let shift = left_x - right_x;
        ensure!(
            (shift - 19.8).abs() < 2.0,
            "stereo horizontal parallax shift {shift:.2} != 19.8"
        );

        // Verify gamma ramp in stereo mode (`Destination::Framebuffer` + `list.ramp`):
        // mapping channel 255 -> 32768 (~128) halves green (top) and blue (bottom)
        // in both eyes while preserving y-flip orientation.
        let mut ramp = [0u16; 256];
        for (i, e) in ramp.iter_mut().enumerate() {
            *e = ((i as u32 * 65535) / 510) as u16;
        }
        let ramped_list = DrawList {
            world: Some(f.clone()),
            ramp: Some(ramp),
            ..Default::default()
        };
        r.render(
            &crate::Destination::Framebuffer(&ext_fb, [0, 0, layer_w as i32, layer_h as i32]),
            &ramped_list,
            Color::BLACK,
        );
        let ramped_rgba = read_external(&r)?;
        let lx = left_x.round() as u32;
        let rx = eye_w + right_x.round() as u32;
        expect_near(
            pixel(&ramped_rgba, layer_w, lx, 44),
            [0, 128, 0],
            "left ramped upper green",
        )?;
        expect_near(
            pixel(&ramped_rgba, layer_w, lx, 20),
            [0, 0, 128],
            "left ramped lower blue",
        )?;
        expect_near(
            pixel(&ramped_rgba, layer_w, rx, 44),
            [0, 128, 0],
            "right ramped upper green",
        )?;
        expect_near(
            pixel(&ramped_rgba, layer_w, rx, 20),
            [0, 0, 128],
            "right ramped lower blue",
        )?;
        ensure_eq!(
            r.presentation_target(),
            Some(((eye_w, eye_h), true)),
            "1x ramped stereo allocates shared single-eye scene target"
        );
        let targets_ramped_1x = r.gpu_live_of(crate::gl::Owner::Targets).texture_bytes;
        let offscreen_1x = u64::from(eye_w) * u64::from(eye_h) * 4;
        let targets_1x = targets_ramped_1x - offscreen_1x;
        ensure!(targets_1x > 0, "1x ramped stereo target bytes must be > 0");

        // Verify `200%` (`2.0×`) offscreen stereo supersampling (#1310):
        // - `PostProcess::prepare_eye` allocates `(2 * eye_w, 2 * eye_h)` = `4×`
        //   `Owner::Targets` texture memory vs `100%`;
        // - `PostProcess::draw_external` (`quad_flipped`) and `RampPass::draw_external`
        //   both downsample `[0..eye_size]` cleanly across 100% of each eye's
        //   destination viewport (including asymmetric eye viewports where
        //   `eye_size.0 < t.size.0`) with zero cropping or quarter-screen UV bugs.
        r.set_xr_oversample(2.0);
        ensure_eq!(r.xr_oversample(), 2.0, "renderer xr_oversample");
        let list_2x = DrawList {
            world: Some(f.clone()),
            ..Default::default()
        };
        r.render(&dest, &list_2x, Color::BLACK);
        ensure_eq!(
            r.presentation_target(),
            Some(((eye_w * 2, eye_h * 2), true)),
            "2x supersampled single-eye scene target size"
        );
        let targets_2x = r.gpu_live_of(crate::gl::Owner::Targets).texture_bytes - offscreen_1x;
        ensure_eq!(
            targets_2x,
            targets_1x * 4,
            "200% stereo oversample allocates 4x eye target texel memory"
        );
        let rgba_2x = read_external(&r)?;
        let (lg2_top, lg2_bot, lb2_bot, lb2_top, left_x_2x) = measure_eye(&rgba_2x, 0);
        let (rg2_top, rg2_bot, rb2_bot, rb2_top, right_x_2x) = measure_eye(&rgba_2x, eye_w);
        ensure!(
            lg2_top > 50 && lb2_bot > 50 && lg2_bot == 0 && lb2_top == 0,
            "2x left eye orientation/coverage: green_top={lg2_top} green_bot={lg2_bot} blue_bot={lb2_bot} blue_top={lb2_top}"
        );
        ensure!(
            rg2_top > 50 && rb2_bot > 50 && rg2_bot == 0 && rb2_top == 0,
            "2x right eye orientation/coverage: green_top={rg2_top} green_bot={rg2_bot} blue_bot={rb2_bot} blue_top={rb2_top}"
        );
        ensure!(
            (left_x_2x - 43.15).abs() < 1.5 && (right_x_2x - 23.35).abs() < 1.5,
            "2x centroids left={left_x_2x:.2} right={right_x_2x:.2}"
        );

        // Asymmetric left viewport (`60 × 64`, `eye_size = (120, 128)` inside `t.size = (132, 128)`):
        let mut asym_eyes = stereo.eyes;
        asym_eyes[0].viewport = [0, 0, 60, eye_h as i32];
        let mut f_asym = f;
        f_asym.stereo = Some(asym_eyes);
        r.render(
            &dest,
            &DrawList {
                world: Some(f_asym),
                ..Default::default()
            },
            Color::BLACK,
        );
        let rgba_asym = read_external(&r)?;
        // Columns `60..66` stay cleared black while `[0..60)` has upper green + lower blue
        // centred near `0.65 * 60 + 0.25 = 39.25` (not stretched from `132` texels).
        for y in [20u32, 44u32] {
            expect_near(
                pixel(&rgba_asym, layer_w, 63, y),
                [0, 0, 0],
                "asymmetric gap column stays black",
            )?;
        }
        expect_near(
            pixel(&rgba_asym, layer_w, 39, 44),
            [0, 255, 0],
            "asymmetric 2x left upper green",
        )?;
        expect_near(
            pixel(&rgba_asym, layer_w, 39, 20),
            [0, 0, 255],
            "asymmetric 2x left lower blue",
        )?;

        // Ramped 2x supersampling also allocates 4x offscreen target and downsamples cleanly:
        r.render(
            &crate::Destination::Framebuffer(&ext_fb, [0, 0, layer_w as i32, layer_h as i32]),
            &ramped_list,
            Color::BLACK,
        );
        ensure_eq!(
            r.gpu_live_of(crate::gl::Owner::Targets).texture_bytes,
            targets_ramped_1x * 4,
            "200% ramped stereo oversample allocates 4x total target texel memory"
        );
        let ramped_2x = read_external(&r)?;
        expect_near(
            pixel(&ramped_2x, layer_w, lx, 44),
            [0, 128, 0],
            "2x left ramped upper green",
        )?;
        expect_near(
            pixel(&ramped_2x, layer_w, rx, 20),
            [0, 0, 128],
            "2x right ramped lower blue",
        )?;
        r.set_xr_oversample(1.0);
        r.render(&dest, &list, Color::BLACK);
        ensure_eq!(
            r.presentation_target(),
            Some(((eye_w * 2, eye_h * 2), false)),
            "returning to 1x switches back to direct stereo path"
        );

        Ok(format!(
            "left_x={left_x:.1} right_x={right_x:.1} shift={shift:.1}px targets_2x={targets_2x}B"
        ))
    })();

    cleanup(&r);
    check_result
}

/// Checks [`Renderer::render_xr`] when both a stage-transformed stereo 3D
/// [`WorldFrame`] and 2D HUD [`Quad`]s (with an elevated-brightness gamma ramp
/// `table[0] > 0`) are active (`docs/architecture/vr.md` §World-space UI, #1265, #1320):
/// - `xr_screen_target` allocates `1600 × 1200` with a full `11`-level mip chain;
/// - outside the HUD quads and on `[0, 0, 0, 0]` transparent HUD texels, both
///   eyes show the stereo-shifted 3D world untouched (no grey box from `table[0]`);
/// - opaque and semi-transparent HUD quads composite with premultiplied alpha
///   at `1.8 m` stereo disparity over the `4.0 m` 3D world while keeping
///   framebuffer alpha at `255`;
/// - close-up magnification resolves native `1600 × 1200` UI texels, while
///   minified opaque and premultiplied-translucent `1600 × 1200` 1-texel
///   checkerboards downsample alias-free via `gl.generate_mipmap` + trilinear
///   `LINEAR_MIPMAP_LINEAR` filtering without bleeding zero-alpha colour fringes,
///   and the `1 × 1` 3D controller ray draws cleanly alongside.
pub async fn world_space_ui_quad_composites_over_stereo_world(make: Make<'_>) -> Outcome {
    use crate::gl::Consts as C;
    use crate::present::ScreenEffects;
    use crate::xr::{
        ControllerRay, FovTangents, Pose, StereoEyeInput, StereoViews, TheatreQuad,
        XR_UI_TARGET_HEIGHT, XR_UI_TARGET_WIDTH, XR_WORLD_NEAR, XrEyeView,
    };
    use crate::{Color, Quad, Rect};

    let mut r = make();
    let green = r.create_rgba_texture(1, 1, &[0, 255, 0, 255]);
    // 8×1 HUD texture: left 4 texels opaque red, right 4 texels `[0, 0, 0, 0]`.
    let mut red_clear_bytes = [0u8; 8 * 4];
    for px in red_clear_bytes[..16].as_chunks_mut::<4>().0 {
        *px = [255, 0, 0, 255];
    }
    let red_half_clear = r.create_rgba_texture(8, 1, &red_clear_bytes);
    // Semi-transparent yellow HUD bar (`alpha = 128`).
    let yellow_translucent = r.create_rgba_texture(1, 1, &[255, 255, 0, 128]);

    // Stage origin at non-zero level coordinates `(-246, -24, -135)` facing `+x`
    // (`yaw = +pi/2`), so `world_head` sits at `(-246, -22.35, -135)` looking
    // along `+x` with world right along `-z`.
    let stage = Pose::from_feet_yaw([-246.0, -24.0, -135.0], std::f32::consts::FRAC_PI_2);
    // Green vertical world quad 4.0 m ahead (`x = -242.0`), width 1.4 m (`z` in
    // `[-135.7, -134.3]`), height 3.0 m (`y` in `[-23.85, -20.85]`).
    // Viewed along `+x` (`right = -z`, `up = +y`), clockwise screen winding is
    // bottom-left (`+z`), top-left (`+z`), top-right (`-z`), bottom-right (`-z`).
    let world_corners = [
        [-242.0, -23.85, -134.3],
        [-242.0, -20.85, -134.3],
        [-242.0, -20.85, -135.7],
        [-242.0, -23.85, -135.7],
    ];
    let data: Vec<u8> = world_corners
        .into_iter()
        .flat_map(|p| vertex(p, 0, 0, [0xFF, 0xFF, 0xFF, 0xFF, 0, 0, 0, 0]))
        .collect();
    let g = LevelGeom {
        header: None,
        vertex_buffers: vec![VertexBuffer {
            elements: Layout::VertexLit.elements(),
            layout: Some(Layout::VertexLit),
            stride: 32,
            vertex_count: 4,
            data,
        }],
        index_buffers: vec![vec![0, 1, 2, 0, 2, 3]],
        progressive_meshes: Vec::new(),
    };
    let surfaces = [surface(Program::SelfLight, Some(green))];
    let world_draw = WorldDraw {
        surface: 0,
        index_count: 6,
        sphere: [-242.0, -22.35, -135.0, 3.0],
        ..draw(0, None)
    };
    let world = r
        .create_world(&g, &surfaces, &[world_draw], None)
        .map_err(fail("xr stereo world"))?;

    let (eye_w, eye_h) = (128u32, 128u32);
    let (layer_w, layer_h) = (eye_w * 2, eye_h);
    let raw = r.gl().context().clone();
    let ext_tex = raw.create_texture().ok_or("no external texture")?;
    raw.bind_texture(C::TEXTURE_2D, Some(&ext_tex));
    raw.tex_storage_2d(C::TEXTURE_2D, 1, C::RGBA8, layer_w as i32, layer_h as i32);
    let ext_depth = raw.create_texture().ok_or("no external depth")?;
    raw.bind_texture(C::TEXTURE_2D, Some(&ext_depth));
    raw.tex_storage_2d(
        C::TEXTURE_2D,
        1,
        C::DEPTH_COMPONENT32F,
        layer_w as i32,
        layer_h as i32,
    );
    let ext_fb = raw.create_framebuffer().ok_or("no external framebuffer")?;
    raw.bind_framebuffer(C::DRAW_FRAMEBUFFER, Some(&ext_fb));
    raw.framebuffer_texture_2d(
        C::DRAW_FRAMEBUFFER,
        C::COLOR_ATTACHMENT0,
        C::TEXTURE_2D,
        Some(&ext_tex),
        0,
    );
    raw.framebuffer_texture_2d(
        C::DRAW_FRAMEBUFFER,
        C::DEPTH_ATTACHMENT,
        C::TEXTURE_2D,
        Some(&ext_depth),
        0,
    );
    r.gl().reset_state();

    let cleanup = |r: &Renderer| {
        let raw = r.gl().context();
        raw.bind_framebuffer(C::DRAW_FRAMEBUFFER, None);
        raw.bind_framebuffer(C::READ_FRAMEBUFFER, None);
        raw.delete_framebuffer(Some(&ext_fb));
        raw.delete_texture(Some(&ext_depth));
        raw.delete_texture(Some(&ext_tex));
        r.gl().reset_state();
    };

    let ref_head = Pose {
        position: [0.0, 1.65, 0.0],
        orientation: [0.0, 0.0, 0.0, 1.0],
    };
    let ipd = 0.40f32;
    let ref_eyes = [
        StereoEyeInput {
            pose: Pose {
                position: [-ipd * 0.5, 1.65, 0.0],
                orientation: ref_head.orientation,
            },
            fov: FovTangents {
                left: -1.20,
                right: 0.80,
                up: 1.0,
                down: -1.0,
            },
            viewport: [0, 0, eye_w as i32, eye_h as i32],
        },
        StereoEyeInput {
            pose: Pose {
                position: [ipd * 0.5, 1.65, 0.0],
                orientation: ref_head.orientation,
            },
            fov: FovTangents {
                left: -0.80,
                right: 1.20,
                up: 1.0,
                down: -1.0,
            },
            viewport: [eye_w as i32, 0, eye_w as i32, eye_h as i32],
        },
    ];
    let xr_views = ref_eyes.map(XrEyeView::from_input);
    let quad = TheatreQuad::anchor(ref_head);

    let world_head = stage.transform_pose(ref_head);
    let world_eyes = ref_eyes.map(|mut e| {
        e.pose = stage.transform_pose(e.pose);
        e
    });
    let stereo = StereoViews::new(world_head, world_eyes, XR_WORLD_NEAR, 100.0)
        .ok_or("invalid stereo rig")?;

    let mut f = frame(world, None);
    f.eye = world_head.position;
    f.forward = world_head.forward();
    f.view = stereo.view;
    f.projection = stereo.projection;
    f.clear = [0.0, 0.0, 0.25];
    f.effects = Some(ScreenEffects::identity());
    f.stereo = Some(stereo.eyes);

    // Elevated-brightness gamma ramp (`table[0] = 8192` -> `32/255`, `table[255] = 57344` -> `224/255`).
    let mut ramp = [0u16; 256];
    for (i, e) in ramp.iter_mut().enumerate() {
        *e = (8192 + (i as u32 * 49152) / 255) as u16;
    }

    let list = DrawList {
        world: Some(f.clone()),
        quads: vec![
            // Lower HUD badge: left half (`416..512`) opaque red, right half (`512..608`) `[0, 0, 0, 0]`.
            Quad::new(
                Rect {
                    x: 416.0,
                    y: 540.0,
                    width: 192.0,
                    height: 144.0,
                },
                &red_half_clear,
            ),
            // Upper HUD bar (`416..608`, `84..228`): 50%-alpha yellow over the green world quad.
            Quad::new(
                Rect {
                    x: 416.0,
                    y: 84.0,
                    width: 192.0,
                    height: 144.0,
                },
                &yellow_translucent,
            ),
        ],
        ramp: Some(ramp),
        ..Default::default()
    };

    r.render_xr(
        crate::XrTarget::Framebuffer(&ext_fb, (layer_w, layer_h)),
        &list,
        Color::BLACK,
        &quad,
        &xr_views,
        None,
    );

    let check_result = (|| -> Result<String, Problem> {
        let raw = r.gl().context().clone();
        let err = raw.get_error();
        ensure_eq!(err, C::NO_ERROR, "WebGL error after render_xr");
        raw.bind_framebuffer(C::READ_FRAMEBUFFER, Some(&ext_fb));
        let mut rgba = vec![0u8; (layer_w * layer_h * 4) as usize];
        raw.read_pixels_with_opt_u8_array(
            0,
            0,
            layer_w as i32,
            layer_h as i32,
            C::RGBA,
            C::UNSIGNED_BYTE,
            Some(&mut rgba),
        )
        .map_err(|e| Problem::Fail(format!("readPixels: {e:?}")))?;
        r.gl().reset_state();

        // Every pixel in `XRWebGLLayer.framebuffer` keeps opaque alpha 255.
        ensure!(
            rgba.as_chunks::<4>().0.iter().all(|p| p[3] == 255),
            "framebuffer alpha must stay 255 everywhere"
        );

        // 1. Far outer surround (outside both the 3D green quad and the 1.6 m × 1.2 m UI quad):
        //    ramped world clear `[0, 0, 0.25]` -> `[32, 32, 80]`.
        expect_near(pixel(&rgba, layer_w, 8, 64), [32, 32, 80], "left outer sky")?;
        expect_near(
            pixel(&rgba, layer_w, eye_w + 120, 64),
            [32, 32, 80],
            "right outer sky",
        )?;

        // 2. Inside the 1.6 m × 1.2 m UI quad at `y = 64` (no HUD quad drawn there):
        //    both eyes show the stereo-shifted green 3D world `[32, 224, 32]` untouched
        //    (no grey `table[0]` box!).
        let mean_x = |x_offset: u32, y: u32, pred: &dyn Fn([u8; 4]) -> bool| -> f64 {
            let mut sum = 0.0;
            let mut n = 0u32;
            for lx in 0..eye_w {
                if pred(pixel(&rgba, layer_w, x_offset + lx, y)) {
                    sum += f64::from(lx) + 0.5;
                    n += 1;
                }
            }
            if n > 0 { sum / f64::from(n) } else { -1.0 }
        };
        let is_world_green = |p: [u8; 4]| p[0] < 45 && p[1] > 205 && p[2] < 45;
        let world_lx = mean_x(0, 64, &is_world_green);
        let world_rx = mean_x(eye_w, 64, &is_world_green);
        ensure!(
            (world_lx - 80.5).abs() < 2.0 && (world_rx - 48.5).abs() < 2.0,
            "stereo world green centroids at y=64: left={world_lx:.1} right={world_rx:.1}"
        );
        expect_near(
            pixel(&rgba, layer_w, world_lx.round() as u32, 64),
            [32, 224, 32],
            "left eye untouched world inside UI quad",
        )?;
        expect_near(
            pixel(&rgba, layer_w, eye_w + world_rx.round() as u32, 64),
            [32, 224, 32],
            "right eye untouched world inside UI quad",
        )?;

        // 3. Lower HUD badge (`y = 51`, midpoint of `540..684` on `1.6 m × 1.2 m` quad at `z = 1.8 m`):
        //    left half is ramped opaque red `[224, 32, 32]` at `1.8 m` stereo disparity
        //    (wider parallax than the `4.0 m` world), while its `[0, 0, 0, 0]` right half
        //    (`u` in `0.5..0.594`) leaves the green world untouched!
        let is_hud_red = |p: [u8; 4]| p[0] > 205 && p[1] < 45 && p[2] < 45;
        let red_lx = mean_x(0, 51, &is_hud_red);
        let red_rx = mean_x(eye_w, 51, &is_hud_red);
        let world_shift = world_lx - world_rx;
        let hud_shift = red_lx - red_rx;
        ensure!(
            red_lx > 0.0 && red_rx > 0.0 && hud_shift > world_shift + 5.0,
            "HUD stereo shift ({hud_shift:.1}px at 1.8m) must exceed world shift ({world_shift:.1}px at 4.0m)"
        );
        // Right next to the red half (on the `[0, 0, 0, 0]` right half of `red_half_clear`),
        // the green 3D world shows through untouched:
        expect_near(
            pixel(&rgba, layer_w, (red_lx.round() as u32) + 8, 51),
            [32, 224, 32],
            "left eye transparent HUD texels show world",
        )?;
        expect_near(
            pixel(&rgba, layer_w, eye_w + (red_rx.round() as u32) + 8, 51),
            [32, 224, 32],
            "right eye transparent HUD texels show world",
        )?;

        // 4. Upper 50%-alpha yellow HUD bar (`y = 77`, centred at `x_quad = 0` -> `lx = 84` left,
        //    `lx = 44` right) over the green 3D world:
        //    unpremultiplied yellow `(224, 224, 32)` blended 50/50 over `(32, 224, 32)` -> `[128, 224, 32]`.
        expect_near(
            pixel(&rgba, layer_w, 84, 77),
            [128, 224, 32],
            "left eye premultiplied 50%-alpha yellow over green world",
        )?;
        expect_near(
            pixel(&rgba, layer_w, eye_w + 44, 77),
            [128, 224, 32],
            "right eye premultiplied 50%-alpha yellow over green world",
        )?;

        // 5. Verify `xr_screen_target` allocated `1600 × 1200` with `11` mip levels (#1320).
        ensure_eq!(
            r.xr_ui_target(),
            Some(((XR_UI_TARGET_WIDTH, XR_UI_TARGET_HEIGHT), 11)),
            "xr_screen_target allocated 1600x1200 with 11 mip levels"
        );

        let read_layer = |r: &Renderer, label: &str| -> Result<Vec<u8>, Problem> {
            let raw = r.gl().context().clone();
            let err = raw.get_error();
            ensure_eq!(err, C::NO_ERROR, "WebGL error after {label}");
            raw.bind_framebuffer(C::READ_FRAMEBUFFER, Some(&ext_fb));
            let mut buf = vec![0u8; (layer_w * layer_h * 4) as usize];
            raw.read_pixels_with_opt_u8_array(
                0,
                0,
                layer_w as i32,
                layer_h as i32,
                C::RGBA,
                C::UNSIGNED_BYTE,
                Some(&mut buf),
            )
            .map_err(|e| Problem::Fail(format!("readPixels ({label}): {e:?}")))?;
            r.gl().reset_state();
            Ok(buf)
        };

        // 6. Opaque `1600 × 1200` 1-texel vertical stripes (`x % 2 == 0` white, `x % 2 == 1` black,
        //    `list.world = None`):
        //    - zoomed close-up view (`16 px` per `xr_screen_target` texel) resolves 8 consecutive
        //      alternating `1/1600`-wide white/black columns (`>= 235` vs `<= 20`, impossible on a
        //      `1024 × 768` target where `1024 / 1600 = 0.64` aliases columns to mid-grey);
        //    - standard `1.8 m` stereo view (`~28×` minification, LOD ~4.8) samples
        //      trilinear mipmaps cleanly to uniform `[128, 128, 128]` grey across
        //      both eyes with zero LOD-0 Moiré spikes, while the `1 × 1` `white`
        //      3D controller ray draws crisply alongside.
        let mut opaque_checker_bytes =
            vec![0u8; (XR_UI_TARGET_WIDTH * XR_UI_TARGET_HEIGHT * 4) as usize];
        for y in 0..XR_UI_TARGET_HEIGHT {
            for x in 0..XR_UI_TARGET_WIDTH {
                let c = if x % 2 == 0 { 255u8 } else { 0u8 };
                let i = ((y * XR_UI_TARGET_WIDTH + x) * 4) as usize;
                opaque_checker_bytes[i..i + 4].copy_from_slice(&[c, c, c, 255]);
            }
        }
        let opaque_checker = r.create_rgba_texture(
            XR_UI_TARGET_WIDTH,
            XR_UI_TARGET_HEIGHT,
            &opaque_checker_bytes,
        );
        let opaque_list = DrawList {
            quads: vec![Quad::new(Rect::SCREEN, &opaque_checker)],
            ..Default::default()
        };

        // Zoomed eye at `(0, 1.65, 0)` spanning the central `8 × 8` texels of the
        // `1600 × 1200` quad (`8 * 0.001 m = 0.008 m` at `z = 1.8 m` -> `tan = ±0.004 / 1.8`),
        // so each `xr_screen_target` texel maps to a `16 × 16` block of viewport pixels.
        let half_span = 0.004 / 1.8;
        let zoom_view = XrEyeView::from_input(StereoEyeInput {
            pose: ref_head,
            fov: FovTangents {
                left: -half_span,
                right: half_span,
                down: -half_span,
                up: half_span,
            },
            viewport: [0, 0, eye_w as i32, eye_h as i32],
        });
        r.render_xr(
            crate::XrTarget::Framebuffer(&ext_fb, (layer_w, layer_h)),
            &opaque_list,
            Color::BLACK,
            &quad,
            &[zoom_view],
            None,
        );
        let zoom_rgba = read_layer(&r, "zoomed 1600x1200 opaque UI")?;
        let first_bright = pixel(&zoom_rgba, layer_w, 8, 64)[0] > 128;
        for k in 0..8u32 {
            let p = pixel(&zoom_rgba, layer_w, k * 16 + 8, 64);
            if (k % 2 == 0) == first_bright {
                ensure!(
                    p[0] >= 235 && p[1] >= 235 && p[2] >= 235,
                    "zoomed 1600x1200 bright column {k}: {p:?}"
                );
            } else {
                ensure!(
                    p[0] <= 20 && p[1] <= 20 && p[2] <= 20,
                    "zoomed 1600x1200 dark column {k}: {p:?}"
                );
            }
        }

        // Minified stereo view at `1.8 m` with a 3D controller ray aimed at the lower-left
        // quadrant (`(-0.4, 1.35, 1.8)`), leaving the upper-centre quad unobstructed.
        let ray_origin = [0.35, 1.10, 0.10];
        let ray_target = [-0.40, 1.35, 1.80];
        let ray = ControllerRay {
            origin: ray_origin,
            direction: [
                ray_target[0] - ray_origin[0],
                ray_target[1] - ray_origin[1],
                ray_target[2] - ray_origin[2],
            ],
        };
        r.render_xr(
            crate::XrTarget::Framebuffer(&ext_fb, (layer_w, layer_h)),
            &opaque_list,
            Color::BLACK,
            &quad,
            &xr_views,
            Some(ray),
        );
        let mip_opaque_rgba = read_layer(&r, "minified mipmapped opaque UI + ray")?;
        // Upper-centre `12 × 8` pixel patch on the quad in both eyes (`lx = 78..90` left,
        // `lx = 38..50` right, `y = 70..78`): trilinear mipmaps filter the `1600 × 1200`
        // checkerboard to uniform `[128, 128, 128]` (`±4`) with zero Moiré spikes.
        for (eye_name, x0) in [("left", 78u32), ("right", eye_w + 38)] {
            for y in 70..78u32 {
                for x in x0..x0 + 12 {
                    expect_near(
                        pixel(&mip_opaque_rgba, layer_w, x, y),
                        [128, 128, 128],
                        &format!("{eye_name} trilinear mipmapped opaque UI"),
                    )?;
                }
            }
        }
        // Verify the `1 × 1` `white` 3D controller beam (`ray_sampler`, `top_level: true`)
        // still renders cyan pixels (`b > g > r > 100`) in the lower surround (`y < 42`).
        for (eye_name, x_off) in [("left", 0u32), ("right", eye_w)] {
            let mut beam_px = 0u32;
            for y in 8..40u32 {
                for lx in 20..115u32 {
                    let [pr, pg, pb, _] = pixel(&mip_opaque_rgba, layer_w, x_off + lx, y);
                    if pb > 180 && pg > 140 && pb > pr + 30 {
                        beam_px += 1;
                    }
                }
            }
            ensure!(
                beam_px >= 3,
                "{eye_name} 3D controller ray missing alongside mipmapped UI ({beam_px} px)"
            );
        }

        // 7. Translucent `1600 × 1200` premultiplied-alpha mipmap check over stereo 3D world:
        //    even texels are opaque red `[255, 0, 0, 255]`, odd texels are zero-alpha straight
        //    blue `[0, 0, 255, 0]`. `UI_RASTER` premultiplies odd texels to `[0, 0, 0, 0]`,
        //    `gl.generate_mipmap` filters `2 × 2` blocks to premultiplied `[128, 0, 0, 128]`
        //    with zero blue bleed, and `XrPass` composites `50%` red over the `[0, 255, 0]`
        //    green 3D world to smooth `[128, 128, 0]` across both eyes.
        let mut trans_checker_bytes =
            vec![0u8; (XR_UI_TARGET_WIDTH * XR_UI_TARGET_HEIGHT * 4) as usize];
        for y in 0..XR_UI_TARGET_HEIGHT {
            for x in 0..XR_UI_TARGET_WIDTH {
                let px = if (x + y) % 2 == 0 {
                    [255u8, 0, 0, 255]
                } else {
                    [0u8, 0, 255, 0]
                };
                let i = ((y * XR_UI_TARGET_WIDTH + x) * 4) as usize;
                trans_checker_bytes[i..i + 4].copy_from_slice(&px);
            }
        }
        let trans_checker = r.create_rgba_texture(
            XR_UI_TARGET_WIDTH,
            XR_UI_TARGET_HEIGHT,
            &trans_checker_bytes,
        );
        let trans_list = DrawList {
            world: Some(f),
            quads: vec![Quad::new(Rect::SCREEN, &trans_checker)],
            ramp: None,
            ..Default::default()
        };
        r.render_xr(
            crate::XrTarget::Framebuffer(&ext_fb, (layer_w, layer_h)),
            &trans_list,
            Color::BLACK,
            &quad,
            &xr_views,
            None,
        );
        let mip_trans_rgba =
            read_layer(&r, "minified mipmapped translucent HUD over stereo world")?;
        ensure_eq!(
            r.presentation_target().map(|t| t.1),
            Some(false),
            "unramped 1x stereo world in render_xr used direct path"
        );
        for (eye_name, x0) in [("left", 76u32), ("right", eye_w + 44)] {
            for y in 60..68u32 {
                for x in x0..x0 + 8 {
                    let p = pixel(&mip_trans_rgba, layer_w, x, y);
                    ensure!(
                        p[2] <= 2,
                        "{eye_name} zero-alpha blue bled into translucent UI mipmaps: {p:?}"
                    );
                    expect_near(
                        p,
                        [128, 128, 0],
                        &format!("{eye_name} premultiplied mipmapped 50% red over green world"),
                    )?;
                }
            }
        }

        Ok(format!(
            "world_shift={world_shift:.1}px hud_shift={hud_shift:.1}px ui=1600x1200x11mips"
        ))
    })();

    cleanup(&r);
    check_result
}

/// Checks #1321 (`docs/architecture/vr.md` §Stereo rendering):
/// 1. `Renderer::render_stereo_world` runs eye-independent `draw_cells`,
///    `place_receivers` and `kept` bitvec construction once per stereo frame,
///    producing identical pixels to independent per-eye rendering while running
///    the projector pass only once across both eyes.
/// 2. At `xr_oversample = 2.0`, `ssa_min` and `detail_bounds` stay anchored to
///    each eye's `1.0×` base viewport (`lod_size = vp_size`) so static draw
///    calls and progressive mesh detail windows match `xr_oversample = 1.0`
///    while rendering into the `2×` supersampled offscreen target.
pub async fn stereo_world_deduplicates_projected_cells_and_keeps_oversample_lod(
    make: Make<'_>,
) -> Outcome {
    use crate::gl::Consts as C;
    use crate::present::ScreenEffects;
    use crate::stats::Part;
    use crate::world::{
        DetailWindow, ProjectedCell, ProjectedFrame, ProjectedReceiver, cell_view_projection,
    };
    use crate::xr::{FovTangents, Pose, StereoEyeInput, StereoViews, XR_WORLD_NEAR};
    use crate::{Color, Destination};

    let mut r = make();
    let (eye_w, eye_h) = (64u32, 64u32);
    let (layer_w, layer_h) = (eye_w * 2, eye_h);
    let raw = r.gl().context().clone();
    let ext_tex = raw.create_texture().ok_or("no external texture")?;
    raw.bind_texture(C::TEXTURE_2D, Some(&ext_tex));
    raw.tex_storage_2d(C::TEXTURE_2D, 1, C::RGBA8, layer_w as i32, layer_h as i32);
    let ext_depth = raw.create_texture().ok_or("no external depth")?;
    raw.bind_texture(C::TEXTURE_2D, Some(&ext_depth));
    raw.tex_storage_2d(
        C::TEXTURE_2D,
        1,
        C::DEPTH_COMPONENT32F,
        layer_w as i32,
        layer_h as i32,
    );
    let ext_fb = raw.create_framebuffer().ok_or("no external framebuffer")?;
    raw.bind_framebuffer(C::DRAW_FRAMEBUFFER, Some(&ext_fb));
    raw.framebuffer_texture_2d(
        C::DRAW_FRAMEBUFFER,
        C::COLOR_ATTACHMENT0,
        C::TEXTURE_2D,
        Some(&ext_tex),
        0,
    );
    raw.framebuffer_texture_2d(
        C::DRAW_FRAMEBUFFER,
        C::DEPTH_ATTACHMENT,
        C::TEXTURE_2D,
        Some(&ext_depth),
        0,
    );
    r.gl().reset_state();

    let cleanup = |r: &Renderer| {
        let raw = r.gl().context();
        raw.bind_framebuffer(C::DRAW_FRAMEBUFFER, None);
        raw.bind_framebuffer(C::READ_FRAMEBUFFER, None);
        raw.delete_framebuffer(Some(&ext_fb));
        raw.delete_texture(Some(&ext_depth));
        raw.delete_texture(Some(&ext_tex));
        r.gl().reset_state();
    };

    let read_external = |r: &Renderer| -> Result<Vec<u8>, Problem> {
        let raw = r.gl().context();
        let err = raw.get_error();
        if err != C::NO_ERROR {
            return Err(Problem::Fail(format!("WebGL error 0x{err:x}")));
        }
        raw.bind_framebuffer(C::READ_FRAMEBUFFER, Some(&ext_fb));
        let mut out = vec![0u8; (layer_w * layer_h * 4) as usize];
        raw.read_pixels_with_opt_u8_array(
            0,
            0,
            layer_w as i32,
            layer_h as i32,
            C::RGBA,
            C::UNSIGNED_BYTE,
            Some(&mut out),
        )
        .map_err(|e| Problem::Fail(format!("readPixels: {e:?}")))?;
        r.gl().reset_state();
        Ok(out)
    };

    let head = Pose {
        position: [0.0, 0.0, 0.0],
        orientation: [0.0, 0.0, 0.0, 1.0],
    };
    let ipd = 0.40f32;
    let sym_fov = FovTangents {
        left: -1.0,
        right: 1.0,
        up: 1.0,
        down: -1.0,
    };
    let stereo = StereoViews::new(
        head,
        [
            StereoEyeInput {
                pose: Pose {
                    position: [-ipd * 0.5, 0.0, 0.0],
                    orientation: head.orientation,
                },
                fov: sym_fov,
                viewport: [0, 0, eye_w as i32, eye_h as i32],
            },
            StereoEyeInput {
                pose: Pose {
                    position: [ipd * 0.5, 0.0, 0.0],
                    orientation: head.orientation,
                },
                fov: sym_fov,
                viewport: [eye_w as i32, 0, eye_w as i32, eye_h as i32],
            },
        ],
        XR_WORLD_NEAR,
        100.0,
    )
    .ok_or("invalid stereo rig")?;
    let dest = Destination::Framebuffer(&ext_fb, [0, 0, layer_w as i32, layer_h as i32]);

    let check_result = (|| -> Result<String, Problem> {
        // --- Part 1: Projected shadows (`ProjectedFrame`) + `kept` bitvec deduplication ---
        let half_green = r.create_rgba_texture(1, 1, &[0, 128, 0, 0]);
        let white = r.create_rgba_texture(1, 1, &[255, 255, 255, 255]);

        // Draw 0: horizontal caster floor at `y = -1.0` (`[-4..4] × [-2..6]`,
        // clockwise when viewed from `+y` above by `cell_view_projection`).
        // Hidden from the camera pass via `drawn = [false, true]` so it affects
        // the image strictly through `draw_cells` + `place_receivers`.
        let floor_data: Vec<u8> = [
            [-4.0, -1.0, -2.0],
            [-4.0, -1.0, 6.0],
            [4.0, -1.0, 6.0],
            [4.0, -1.0, -2.0],
        ]
        .into_iter()
        .flat_map(|p| vertex(p, 0, 0, [0xFF, 0xFF, 0xFF, 0xFF, 0, 0, 0, 0]))
        .collect();
        let floor_geom = LevelGeom {
            header: None,
            vertex_buffers: vec![VertexBuffer {
                elements: Layout::VertexLit.elements(),
                layout: Some(Layout::VertexLit),
                stride: 32,
                vertex_count: 4,
                data: floor_data,
            }],
            index_buffers: vec![vec![0, 1, 2, 0, 2, 3]],
            progressive_meshes: Vec::new(),
        };

        // Draw 1: vertical object receiver at `z = 2.0` (`x` in `[-0.35, 0.35]`,
        // `y` in `[-0.8, 0.8]`).
        let q = |v: f32| (v * 32767.0 / 12.0).round() as i16;
        let obj_vertices: Vec<u8> = [[-0.35, -0.8], [-0.35, 0.8], [0.35, 0.8], [0.35, -0.8]]
            .into_iter()
            .flat_map(|[x, y]| model_vertex([q(x), q(y), 0], TOWARDS, [0, 0]))
            .collect();
        let obj_geom = ObjectGeometry {
            vertices: obj_vertices,
            indices: vec![0, 1, 2, 0, 2, 3],
            windows: Vec::new(),
        };
        let proj_surfaces = [
            surface(Program::SelfLight, Some(half_green)),
            surface(Program::Model, Some(white.clone())),
        ];
        let mut recv_transform = IDENTITY;
        recv_transform[3] = [0.0, 0.0, 2.0, 1.0];
        let proj_draws = [
            WorldDraw {
                surface: 0,
                index_count: 6,
                sphere: [0.0, -1.0, 2.0, 6.0],
                ..draw(0, None)
            },
            WorldDraw {
                surface: 1,
                index_count: 6,
                transform: recv_transform,
                sphere: [0.0, 0.0, 2.0, 2.0],
                object: Some([0.0; 4]),
                ..draw(1, None)
            },
        ];

        let make_proj_frame = |r: &mut Renderer| -> Result<WorldFrame, Problem> {
            let world = r
                .create_world_with(&floor_geom, &obj_geom, &proj_surfaces, &proj_draws, None)
                .map_err(fail("projected stereo world"))?;
            let centre = [0.0, 0.0, 2.0];
            let h = 2.2;
            let mut f = frame(world, None);
            f.effects = Some(ScreenEffects::identity());
            f.stereo = Some(stereo.eyes);
            f.drawn = Some(Arc::new(vec![false, true]));
            f.projected = Some(ProjectedFrame {
                cells: vec![Arc::new(ProjectedCell {
                    version: 1,
                    slot: 0,
                    view_projection: cell_view_projection(centre, h),
                    clear: [128, 0, 0, 0],
                    draws: vec![0],
                })],
                receivers: vec![ProjectedReceiver {
                    draw: 1,
                    slot: 0,
                    centre,
                    h,
                }],
                lerp: 0.0,
            });
            Ok(f)
        };

        // Reference: render left eye alone on one fresh world and right eye alone
        // on a second fresh world, then stitch both halves.
        let mut f_left_only = make_proj_frame(&mut r)?;
        f_left_only.stereo.as_mut().unwrap()[1].viewport = [eye_w as i32, 0, 0, 0];
        r.render(
            &dest,
            &DrawList {
                world: Some(f_left_only),
                ..Default::default()
            },
            Color::BLACK,
        );
        let rgba_left_only = read_external(&r)?;

        let mut f_right_only = make_proj_frame(&mut r)?;
        f_right_only.stereo.as_mut().unwrap()[0].viewport = [0, 0, 0, 0];
        r.render(
            &dest,
            &DrawList {
                world: Some(f_right_only),
                ..Default::default()
            },
            Color::BLACK,
        );
        let rgba_right_only = read_external(&r)?;

        let mut rgba_reference = vec![0u8; rgba_left_only.len()];
        for y in 0..eye_h {
            let row = (y * layer_w * 4) as usize;
            let half = (eye_w * 4) as usize;
            rgba_reference[row..row + half].copy_from_slice(&rgba_left_only[row..row + half]);
            rgba_reference[row + half..row + 2 * half]
                .copy_from_slice(&rgba_right_only[row + half..row + 2 * half]);
        }

        // Combined stereo frame on a fresh world: `draw_cells` runs ONCE across
        // both eyes (`passes == 6`: 1 projector + 1 external clear + 2 * (world + post);
        // `Screen` draws == 3: 1 cell draw + 2 eye post quads; `WorldEarly` draws == 2:
        // 1 receiver draw per eye with draw 0 filtered out by `kept`).
        let f_proj = make_proj_frame(&mut r)?;
        let proj_list = DrawList {
            world: Some(f_proj),
            ..Default::default()
        };
        r.take_frame_stats();
        r.render(&dest, &proj_list, Color::BLACK);
        let stats_proj = r.take_frame_stats();
        let rgba_stereo = read_external(&r)?;

        ensure_eq!(
            stats_proj.passes,
            2,
            "direct stereo projected frame runs 1 projector pass + 1 external stereo pass"
        );
        ensure_eq!(
            stats_proj.part(Part::Screen).draws,
            1,
            "direct stereo projected frame draws cell geometry once with zero post quads"
        );
        ensure_eq!(
            stats_proj.part(Part::WorldEarly).draws,
            2,
            "kept bitvec culls caster draw 0 and submits receiver draw 1 once per eye"
        );
        // At `z = 2.0`, `ipd = 0.40`, `fov = ±1.0`:
        // left eye (`x = -0.20`) projects `x = 0` to `ndc.x = +0.10` -> `lx ≈ 35.7`;
        // right eye (`x = +0.20`) projects `x = 0` to `ndc.x = -0.10` -> `rx ≈ 29.3`.
        expect_near(
            pixel(&rgba_stereo, layer_w, 36, 32),
            [0, 255, 0],
            "left eye receiver lit green by projected cell",
        )?;
        expect_near(
            pixel(&rgba_stereo, layer_w, eye_w + 29, 32),
            [0, 255, 0],
            "right eye receiver lit green by projected cell",
        )?;
        ensure!(
            rgba_stereo == rgba_reference,
            "deduplicated stereo projected frame pixels must match independent per-eye renders"
        );

        // Second stereo frame with the same cell version skips `draw_cells` (`passes == 1`).
        r.take_frame_stats();
        r.render(&dest, &proj_list, Color::BLACK);
        let stats_cached = r.take_frame_stats();
        let rgba_cached = read_external(&r)?;
        ensure_eq!(
            stats_cached.passes,
            1,
            "cached stereo cell runs a single direct stereo pass"
        );
        ensure_eq!(
            stats_cached.part(Part::Screen).draws,
            0,
            "cached direct stereo cell draws zero post quads"
        );
        ensure!(
            rgba_cached == rgba_stereo,
            "cached stereo projected frame pixels must match first render"
        );

        // --- Part 2: Oversample-independent `ssa_min` and `detail_bounds` (#1321) ---
        let red = r.create_rgba_texture(1, 1, &[255, 0, 0, 255]);
        // Progressive visual at `z = 2.0`: window 0 green (`[0, 0x7F, 0, 0xFF]`),
        // window 1 blue (`[0x7F, 0, 0, 0xFF]`).
        let mut lod_data = Vec::new();
        for colour in [[0, 0x7F, 0, 0xFF], [0x7F, 0, 0, 0xFF]] {
            let mut rest = [0u8; 8];
            rest[..4].copy_from_slice(&colour);
            for p in [
                [-0.35, -0.8, 2.0],
                [-0.35, 0.8, 2.0],
                [0.35, 0.8, 2.0],
                [0.35, -0.8, 2.0],
            ] {
                lod_data.extend(vertex(p, 0, 0, rest));
            }
        }
        // Small distant triangle at `z = 10.0` (vertices `8..11`).
        for p in [
            [-0.05, -0.05, 10.0],
            [-0.05, 0.05, 10.0],
            [0.05, -0.05, 10.0],
        ] {
            lod_data.extend(vertex(p, 0, 0, [0xFF, 0xFF, 0xFF, 0xFF, 0, 0, 0, 0]));
        }
        let lod_geom = LevelGeom {
            header: None,
            vertex_buffers: vec![VertexBuffer {
                elements: Layout::VertexLit.elements(),
                layout: Some(Layout::VertexLit),
                stride: 32,
                vertex_count: 11,
                data: lod_data,
            }],
            index_buffers: vec![vec![0, 1, 2, 0, 2, 3, 4, 5, 6, 4, 6, 7, 8, 9, 10]],
            progressive_meshes: Vec::new(),
        };
        let lod_objects = ObjectGeometry {
            windows: vec![DetailWindow::new(0, 2), DetailWindow::new(6, 2)],
            ..ObjectGeometry::default()
        };
        let lod_surfaces = [
            surface(Program::VertexLit, Some(white)),
            surface(Program::SelfLight, Some(red)),
        ];
        // - Draw 0 (`z = 2.0`, `d² = 4.04`, `r = 1.212` -> `m = 0.30`):
        //   at `lod_size = (64, 64)` (`detail_bounds = [0.1111, 1.7778]`), `q = 0.337 < 0.5`
        //   selects coarse window 1 (blue), whereas `(128, 128)` would give `q = 0.808 > 0.5`
        //   (green window 0).
        // - Draw 1 (`z = 10.0`, `d² = 100.04`, `r = 0.15` -> `m = 0.00150`):
        //   below `ssa_min(64, 64, 90°, 1.0) = 0.00299` (culled), whereas `ssa_min(128, 128)`
        //   (`0.000748`) would submit it in both eyes.
        let lod_draws = [
            WorldDraw {
                surface: 0,
                index_count: 12,
                sphere: [0.0, 0.0, 2.0, 1.212],
                windows: [0, 2],
                ..draw(0, None)
            },
            WorldDraw {
                surface: 1,
                first_index: 12,
                index_count: 3,
                sphere: [0.0, 0.0, 10.0, 0.15],
                ..draw(1, None)
            },
        ];
        let lod_world = r
            .create_world_from(
                &mut lod_geom.source(),
                &lod_objects,
                &lod_surfaces,
                &lod_draws,
                None,
            )
            .map_err(fail("lod stereo world"))?;
        let mut f_lod = frame(lod_world, None);
        f_lod.effects = Some(ScreenEffects::identity());
        f_lod.stereo = Some(stereo.eyes);
        let lod_list = DrawList {
            world: Some(f_lod),
            ..Default::default()
        };

        r.set_xr_oversample(1.0);
        r.take_frame_stats();
        r.render(&dest, &lod_list, Color::BLACK);
        let stats_1x = r.take_frame_stats();
        let rgba_1x = read_external(&r)?;
        ensure_eq!(
            r.presentation_target(),
            None,
            "1x direct stereo allocates no offscreen presentation target"
        );
        ensure_eq!(
            stats_1x.part(Part::WorldEarly).draws,
            2,
            "1x submits only near progressive draw in each eye"
        );
        expect_near(
            pixel(&rgba_1x, layer_w, 36, 32),
            [0, 0, 0xFE],
            "1x left eye draws coarse window 1 (blue)",
        )?;
        expect_near(
            pixel(&rgba_1x, layer_w, eye_w + 29, 32),
            [0, 0, 0xFE],
            "1x right eye draws coarse window 1 (blue)",
        )?;

        r.set_xr_oversample(2.0);
        r.take_frame_stats();
        r.render(&dest, &lod_list, Color::BLACK);
        let stats_2x = r.take_frame_stats();
        let rgba_2x = read_external(&r)?;
        r.set_xr_oversample(1.0);

        ensure_eq!(
            r.presentation_target(),
            Some(((eye_w * 2, eye_h * 2), true)),
            "2x supersampled offscreen stereo target"
        );
        ensure_eq!(
            stats_2x.part(Part::WorldEarly).draws,
            stats_1x.part(Part::WorldEarly).draws,
            "2x oversample keeps identical stereo static draw count as 1x"
        );
        expect_near(
            pixel(&rgba_2x, layer_w, 36, 32),
            [0, 0, 0xFE],
            "2x left eye keeps 1x coarse window 1 (blue)",
        )?;
        expect_near(
            pixel(&rgba_2x, layer_w, eye_w + 29, 32),
            [0, 0, 0xFE],
            "2x right eye keeps 1x coarse window 1 (blue)",
        )?;

        Ok(format!(
            "proj_passes={}/{} draws_1x={} draws_2x={}",
            stats_proj.passes,
            stats_cached.passes,
            stats_1x.part(Part::WorldEarly).draws,
            stats_2x.part(Part::WorldEarly).draws,
        ))
    })();

    cleanup(&r);
    check_result
}

/// Checks #1322 (`docs/architecture/vr.md` §Stereo rendering):
/// 1. At `1.0×` (`xr_oversample == 1.0`, no active `ScreenEffects`, no
///    distortion, no gamma ramp), `render` (`Destination::Framebuffer`) and `render_xr` render
///    directly into `XRWebGLLayer.framebuffer` (`post.used == false`, zero
///    offscreen `Owner::Targets` bytes, `passes == 1`) and produce
///    pixel-for-pixel identical output to the offscreen `PostProcess` path
///    across culled 3D triangles (`FrontFace::Cw`/`Ccw`), depth occlusion,
///    sky, detail objects, particles, and non-tiling eye viewports with
///    scissored black padding.
/// 2. Enabling active `ScreenEffects`, distortion-queue particles (including
///    the very first frame a distortion batch appears), `ramp = Some(...)`, or
///    `xr_oversample > 1.0` automatically switches to the offscreen
///    `PostProcess` target (`post.used == true`) and returns to direct
///    (`post.used == false`) once cleared.
pub async fn direct_stereo_world_matches_offscreen_and_falls_back_on_effects(
    make: Make<'_>,
) -> Outcome {
    use crate::gl::Consts as C;
    use crate::present::ScreenEffects;
    use crate::xr::{
        FovTangents, Pose, StereoEyeInput, StereoViews, TheatreQuad, XR_WORLD_NEAR, XrEyeView,
    };
    use crate::{Color, Destination};

    let mut r = make();
    let (eye_w, eye_h) = (66u32, 64u32);
    let (layer_w, layer_h) = (eye_w * 2, eye_h);
    let raw = r.gl().context().clone();
    let ext_tex = raw.create_texture().ok_or("no external texture")?;
    raw.bind_texture(C::TEXTURE_2D, Some(&ext_tex));
    raw.tex_storage_2d(C::TEXTURE_2D, 1, C::RGBA8, layer_w as i32, layer_h as i32);
    let ext_depth = raw.create_texture().ok_or("no external depth")?;
    raw.bind_texture(C::TEXTURE_2D, Some(&ext_depth));
    raw.tex_storage_2d(
        C::TEXTURE_2D,
        1,
        C::DEPTH_COMPONENT32F,
        layer_w as i32,
        layer_h as i32,
    );
    let ext_fb = raw.create_framebuffer().ok_or("no external framebuffer")?;
    raw.bind_framebuffer(C::DRAW_FRAMEBUFFER, Some(&ext_fb));
    raw.framebuffer_texture_2d(
        C::DRAW_FRAMEBUFFER,
        C::COLOR_ATTACHMENT0,
        C::TEXTURE_2D,
        Some(&ext_tex),
        0,
    );
    raw.framebuffer_texture_2d(
        C::DRAW_FRAMEBUFFER,
        C::DEPTH_ATTACHMENT,
        C::TEXTURE_2D,
        Some(&ext_depth),
        0,
    );
    r.gl().reset_state();

    let cleanup = |r: &Renderer| {
        let raw = r.gl().context();
        raw.bind_framebuffer(C::DRAW_FRAMEBUFFER, None);
        raw.bind_framebuffer(C::READ_FRAMEBUFFER, None);
        raw.delete_framebuffer(Some(&ext_fb));
        raw.delete_texture(Some(&ext_depth));
        raw.delete_texture(Some(&ext_tex));
        r.gl().reset_state();
    };

    let read_external = |r: &Renderer, label: &str| -> Result<Vec<u8>, Problem> {
        let raw = r.gl().context();
        let err = raw.get_error();
        ensure_eq!(err, C::NO_ERROR, "WebGL error after {label}");
        raw.bind_framebuffer(C::READ_FRAMEBUFFER, Some(&ext_fb));
        let mut out = vec![0u8; (layer_w * layer_h * 4) as usize];
        raw.read_pixels_with_opt_u8_array(
            0,
            0,
            layer_w as i32,
            layer_h as i32,
            C::RGBA,
            C::UNSIGNED_BYTE,
            Some(&mut out),
        )
        .map_err(|e| Problem::Fail(format!("readPixels ({label}): {e:?}")))?;
        r.gl().reset_state();
        Ok(out)
    };

    let check_result = (|| -> Result<String, Problem> {
        let green = r.create_rgba_texture(1, 1, &[0, 255, 0, 255]);
        let red = r.create_rgba_texture(1, 1, &[255, 0, 0, 255]);
        let blue = r.create_rgba_texture(1, 1, &[0, 0, 255, 255]);
        let white = r.create_rgba_texture(1, 1, &[255, 255, 255, 255]);

        // Sky cube with BGRA `[120, 80, 0, 255]` -> RGB `(0, 80, 120)`; with
        // `sky_frame.color = [127, 127, 127, 0]` (`2 * 127/255 ≈ 0.996`), sky
        // pixels evaluate to `[0, 80, 120]` (`<= 127`, invariant under
        // `postprocess`'s `256/255` identity factor).
        let sky_cube = dds_texture(&r, true, [120, 80, 0, 255])?;
        let sky_clouds = dds_texture(&r, false, [255; 4])?;
        let sky_textures = SkyTextures {
            sections: vec![SkySection {
                cube: sky_cube,
                clouds: sky_clouds,
                sun: None,
            }],
        };
        let sky_frame = SkyFrame {
            section: 0,
            section_b: 0,
            sun_section: 0,
            color: [127, 127, 127, 0],
            rotation: 0.0,
            clouds: None,
            sun: None,
        };

        // Static world geometry:
        // - Draw 0 (`surface 0`, `z = 2.0`): front-facing (`CW`) green diagonal triangle.
        // - Draw 1 (`surface 1`, `z = 3.0`, drawn after Draw 0): front-facing (`CW`) red quad,
        //   partially occluded by Draw 0 (`z = 2.0`) and partially exposed in upper-right.
        // - Draw 2 (`surface 2`, `z = 1.1`): closer back-facing (`CCW`) blue quad, culled by
        //   unflipped `FrontFace::Cw`.
        let mut geom_bytes = Vec::new();
        for p in [
            [-0.45, -0.55, 2.0],
            [-0.45, 0.75, 2.0],
            [0.55, -0.55, 2.0],
            [-0.35, -0.35, 3.0],
            [-0.35, 0.55, 3.0],
            [0.45, 0.55, 3.0],
            [0.45, -0.35, 3.0],
            [0.80, -0.80, 1.1],
            [0.80, 0.80, 1.1],
            [-0.80, 0.80, 1.1],
            [-0.80, -0.80, 1.1],
        ] {
            geom_bytes.extend(vertex(p, 0, 0, [0xFF, 0xFF, 0xFF, 0xFF, 0, 0, 0, 0]));
        }
        let g = LevelGeom {
            header: None,
            vertex_buffers: vec![VertexBuffer {
                elements: Layout::VertexLit.elements(),
                layout: Some(Layout::VertexLit),
                stride: 32,
                vertex_count: 11,
                data: geom_bytes,
            }],
            index_buffers: vec![vec![0, 1, 2, 3, 4, 5, 3, 5, 6, 7, 8, 9, 7, 9, 10]],
            progressive_meshes: Vec::new(),
        };
        let surfaces = [
            surface(Program::SelfLight, Some(green)),
            surface(Program::SelfLight, Some(red)),
            surface(Program::SelfLight, Some(blue)),
        ];
        let world_draws = [
            WorldDraw {
                surface: 0,
                first_index: 0,
                index_count: 3,
                sphere: [0.0, 0.0, 2.0, 3.0],
                ..draw(0, None)
            },
            WorldDraw {
                surface: 1,
                first_index: 3,
                index_count: 6,
                sphere: [0.0, 0.0, 3.0, 3.0],
                ..draw(1, None)
            },
            WorldDraw {
                surface: 2,
                first_index: 9,
                index_count: 6,
                sphere: [0.0, 0.0, 1.1, 3.0],
                ..draw(2, None)
            },
        ];
        let world = r
            .create_world(&g, &surfaces, &world_draws, Some(&sky_textures))
            .map_err(fail("direct stereo world"))?;

        // Detail model (`STILL`): unit quad on `y = 0..1`, `x = -0.5..0.5`, lit by
        // `ambient = [50/255, 50/255, 0]` (`2 * ambient * white = [100, 100, 0]`).
        let detail_geom = DetailGeometry::new(
            &[
                ([-0.5, 0.0, 0.0], [0.5, 0.5]),
                ([0.5, 0.0, 0.0], [0.5, 0.5]),
                ([-0.5, 1.0, 0.0], [0.5, 0.5]),
                ([0.5, 1.0, 0.0], [0.5, 0.5]),
            ],
            &[0, 1, 2, 2, 1, 3],
        );
        r.set_details(&[detail_geom], &white, false, 4);
        let detail_frame = DetailFrame {
            instances: Arc::new(vec![[0.20, -0.45, 1.7, 0.35, 1.0, 0.0, 0.0, 0.0]]),
            draws: vec![DetailDraw {
                model: 0,
                list: STILL,
                first: 0,
                count: 1,
            }],
            sway: [0.0, 0.0, 1.0, 1.0, 1.0],
            time: 0.0,
        };

        // Particles:
        // - `cw_visible` (`ParticleCull::CounterClockwise` -> `FrontFace::Cw`): white sprite at `z = 1.5`.
        // - `wide_bottom` (`ParticleCull::CounterClockwise`): blue strip `[-4..4]` at `z = 1.5` testing per-eye scissor.
        // - `ccw_culled` (`ParticleCull::Clockwise` -> `FrontFace::Ccw`): closer magenta sprite at `z = 1.05`, culled!
        // - `occluded_behind` (`ParticleCull::None`): dark-green sprite at `z = 2.5` behind Draw 0 (`z = 2.0`).
        let mut cw_visible = batch(
            pass(ParticleProgram::Set, ParticleBlend::Off, &white),
            ParticleQueue::Early,
            1.0,
            sprite(-0.22, 0.02, 0.18, 0.42, 1.5, 0xFFFF_FFFF),
        );
        cw_visible.cull = ParticleCull::CounterClockwise;
        let mut wide_bottom = batch(
            pass(ParticleProgram::Set, ParticleBlend::Off, &white),
            ParticleQueue::Early,
            1.0,
            sprite(-4.0, 4.0, -1.35, -1.10, 1.5, 0xFF00_00FF),
        );
        wide_bottom.cull = ParticleCull::CounterClockwise;
        let mut ccw_culled = batch(
            pass(ParticleProgram::Set, ParticleBlend::Off, &white),
            ParticleQueue::Early,
            1.0,
            sprite(-1.5, 1.5, -1.5, 1.5, 1.05, 0xFFFF_00FF),
        );
        ccw_culled.cull = ParticleCull::Clockwise;
        let occluded_behind = batch(
            pass(ParticleProgram::Set, ParticleBlend::Off, &white),
            ParticleQueue::Early,
            1.0,
            sprite(-0.40, -0.22, -0.45, -0.25, 2.5, 0xFF00_6400),
        );
        let base_particles = vec![cw_visible, wide_bottom, ccw_culled, occluded_behind];

        let head = Pose {
            position: [0.0, 0.0, 0.0],
            orientation: [0.0, 0.0, 0.0, 1.0],
        };
        let ipd = 0.40f32;
        let eye_inputs = [
            StereoEyeInput {
                pose: Pose {
                    position: [-ipd * 0.5, 0.0, 0.0],
                    orientation: head.orientation,
                },
                fov: FovTangents {
                    left: -1.20,
                    right: 0.80,
                    up: 1.0,
                    down: -1.0,
                },
                viewport: [0, 0, eye_w as i32, eye_h as i32],
            },
            StereoEyeInput {
                pose: Pose {
                    position: [ipd * 0.5, 0.0, 0.0],
                    orientation: head.orientation,
                },
                fov: FovTangents {
                    left: -0.80,
                    right: 1.20,
                    up: 1.0,
                    down: -1.0,
                },
                viewport: [eye_w as i32, 0, eye_w as i32, eye_h as i32],
            },
        ];
        let stereo =
            StereoViews::new(head, eye_inputs, XR_WORLD_NEAR, 100.0).ok_or("invalid stereo rig")?;
        let xr_views = eye_inputs.map(XrEyeView::from_input);
        let quad = TheatreQuad::anchor(head);

        let mut f = frame(world, Some(sky_frame));
        f.light.ambient = [50.0 / 255.0, 50.0 / 255.0, 0.0];
        f.clear = [32.0 / 255.0, 0.0, 0.0];
        f.effects = Some(ScreenEffects::identity());
        f.details = Some(detail_frame);
        f.particles = base_particles.clone();
        f.stereo = Some(stereo.eyes);

        let list = DrawList {
            world: Some(f.clone()),
            ..Default::default()
        };

        // 1. Direct `render` (`Destination::Framebuffer`) and `render_xr` at `1.0×` (`post.used == false`, 0 bytes, 1 pass):
        r.take_frame_stats();
        r.render(
            &crate::Destination::Framebuffer(&ext_fb, [0, 0, layer_w as i32, layer_h as i32]),
            &list,
            Color::BLACK,
        );
        let stats_direct = r.take_frame_stats();
        let rgba_direct = read_external(&r, "direct render (Framebuffer)")?;
        ensure_eq!(
            r.presentation_target(),
            None,
            "direct render (Framebuffer) allocates no PostProcess target"
        );
        ensure_eq!(
            r.gpu_live_of(crate::gl::Owner::Targets).texture_bytes,
            0,
            "direct render (Framebuffer) allocates 0 Owner::Targets bytes"
        );
        ensure_eq!(
            stats_direct.passes,
            1,
            "direct render (Framebuffer) encodes both eyes in 1 render pass"
        );

        r.take_frame_stats();
        r.render_xr(
            crate::XrTarget::Framebuffer(&ext_fb, (layer_w, layer_h)),
            &list,
            Color::BLACK,
            &quad,
            &xr_views,
            None,
        );
        let stats_xr = r.take_frame_stats();
        let rgba_direct_xr = read_external(&r, "direct render_xr")?;
        ensure_eq!(
            r.presentation_target(),
            None,
            "direct render_xr allocates no PostProcess target"
        );
        ensure_eq!(
            stats_xr.passes,
            1,
            "direct render_xr without UI uses 1 pass"
        );
        ensure!(
            rgba_direct_xr == rgba_direct,
            "direct render_xr and render (Framebuffer) must match byte-for-byte"
        );

        // Sanity-check that every feature rendered in both eyes and culled/occluded draws did not:
        for (eye_name, x0) in [("left", 0u32), ("right", eye_w)] {
            let mut has_sky = false;
            let mut has_green = false;
            let mut has_red = false;
            let mut has_detail = false;
            let mut has_white = false;
            for y in 0..eye_h {
                for lx in 0..eye_w {
                    let p = pixel(&rgba_direct, layer_w, x0 + lx, y);
                    ensure!(
                        !(p[0] > 200 && p[1] < 20 && p[2] > 200),
                        "{eye_name} back-facing CCW particle was not culled at ({lx}, {y}): {p:?}"
                    );
                    if p[0] == 0 && p[1] == 80 && p[2] == 120 {
                        has_sky = true;
                    } else if p[0] == 0 && p[1] == 255 && p[2] == 0 {
                        has_green = true;
                    } else if p[0] == 255 && p[1] == 0 && p[2] == 0 {
                        has_red = true;
                    } else if p[0] == 100 && p[1] == 100 && p[2] == 0 {
                        has_detail = true;
                    } else if p[0] == 255 && p[1] == 255 && p[2] == 255 {
                        has_white = true;
                    }
                }
            }
            ensure!(
                has_sky && has_green && has_red && has_detail && has_white,
                "{eye_name} missing scene features: sky={has_sky} green={has_green} red={has_red} detail={has_detail} white={has_white}"
            );
        }

        // Compare pixel-for-pixel against the offscreen `PostProcess` path via an exact
        // identity gamma ramp (`255 * 257 == 65535`):
        let identity_ramp: [u16; 256] = std::array::from_fn(|i| (i as u16) * 257);
        let offscreen_list = DrawList {
            world: Some(f.clone()),
            ramp: Some(identity_ramp),
            ..Default::default()
        };
        r.render(
            &crate::Destination::Framebuffer(&ext_fb, [0, 0, layer_w as i32, layer_h as i32]),
            &offscreen_list,
            Color::BLACK,
        );
        ensure_eq!(
            r.presentation_target(),
            Some(((eye_w, eye_h), true)),
            "identity-ramped reference routes through offscreen PostProcess target"
        );
        let rgba_offscreen = read_external(&r, "offscreen reference")?;
        if rgba_direct != rgba_offscreen {
            for y in 0..layer_h {
                for x in 0..layer_w {
                    let pd = pixel(&rgba_direct, layer_w, x, y);
                    let po = pixel(&rgba_offscreen, layer_w, x, y);
                    ensure_eq!(pd, po, "direct vs offscreen mismatch at ({x}, {y})");
                }
            }
        }

        // 2. Non-tiling eye viewports (`[0, 0, 60, 64]` and `[66, 0, 66, 64]`, gap `60..66`)
        //    with `sky = None` and non-black `f.clear = [32/255, 0, 0]`:
        //    eye surround clears to `[32, 0, 0]`, gap `60..66` stays black `[0, 0, 0]`
        //    (scissored against both `[32, 0, 0]` eye clear and `[-4..4]` wide particle),
        //    and direct matches offscreen byte-for-byte!
        let mut asym_eyes = stereo.eyes;
        asym_eyes[0].viewport = [0, 0, 60, eye_h as i32];
        let mut f_asym = f.clone();
        f_asym.sky = None;
        f_asym.stereo = Some(asym_eyes);
        let asym_direct_list = DrawList {
            world: Some(f_asym.clone()),
            ..Default::default()
        };
        let asym_offscreen_list = DrawList {
            world: Some(f_asym),
            ramp: Some(identity_ramp),
            ..Default::default()
        };
        r.render(
            &crate::Destination::Framebuffer(&ext_fb, [0, 0, layer_w as i32, layer_h as i32]),
            &asym_direct_list,
            Color::BLACK,
        );
        ensure_eq!(
            r.presentation_target(),
            Some(((eye_w, eye_h), false)),
            "non-tiling unramped 1x uses direct path (post.used == false)"
        );
        let rgba_asym_direct = read_external(&r, "non-tiling direct")?;
        ensure_eq!(
            pixel(&rgba_asym_direct, layer_w, 2, 60),
            [32, 0, 0, 255],
            "left eye outer clear colour",
        );
        for y in 0..eye_h {
            for x in 60..66u32 {
                ensure_eq!(
                    pixel(&rgba_asym_direct, layer_w, x, y),
                    [0, 0, 0, 255],
                    "non-tiling gap ({x}, {y}) stays black without clear/particle bleed",
                );
            }
        }
        r.render(
            &crate::Destination::Framebuffer(&ext_fb, [0, 0, layer_w as i32, layer_h as i32]),
            &asym_offscreen_list,
            Color::BLACK,
        );
        ensure_eq!(
            r.presentation_target(),
            Some(((eye_w, eye_h), true)),
            "non-tiling ramped reference uses offscreen path"
        );
        let rgba_asym_offscreen = read_external(&r, "non-tiling offscreen")?;
        if rgba_asym_direct != rgba_asym_offscreen {
            for y in 0..layer_h {
                for x in 0..layer_w {
                    ensure_eq!(
                        pixel(&rgba_asym_direct, layer_w, x, y),
                        pixel(&rgba_asym_offscreen, layer_w, x, y),
                        "non-tiling direct vs offscreen mismatch at ({x}, {y})"
                    );
                }
            }
        }

        // 3a. Active `ScreenEffects` (`color_add = [64, 0, 0]` -> `+128` red after `postprocess` `* 2.0`)
        //     switches to offscreen (`post.used == true`) and returns to direct when cleared:
        let mut f_tinted = f.clone();
        let mut tint = ScreenEffects::identity();
        tint.color_add = [64, 0, 0];
        f_tinted.effects = Some(tint);
        r.render(
            &crate::Destination::Framebuffer(&ext_fb, [0, 0, layer_w as i32, layer_h as i32]),
            &DrawList {
                world: Some(f_tinted),
                ..Default::default()
            },
            Color::BLACK,
        );
        ensure_eq!(
            r.presentation_target(),
            Some(((eye_w, eye_h), true)),
            "active ScreenEffects routes through offscreen PostProcess"
        );
        let rgba_tinted = read_external(&r, "tinted stereo")?;
        expect_near(
            pixel(&rgba_tinted, layer_w, 2, 60),
            [128, 80, 120],
            "active ScreenEffects red tint applied to sky",
        )?;
        r.render(
            &crate::Destination::Framebuffer(&ext_fb, [0, 0, layer_w as i32, layer_h as i32]),
            &list,
            Color::BLACK,
        );
        ensure_eq!(
            r.presentation_target(),
            Some(((eye_w, eye_h), false)),
            "clearing ScreenEffects switches back to direct path"
        );
        ensure!(
            read_external(&r, "restored after ScreenEffects")? == rgba_direct,
            "restored direct pixels match baseline"
        );

        // 3b. Distortion particles (`ParticleQueue::Distortion`) route through offscreen
        //     `t.scene` + `t.distortion` immediately on the VERY FIRST frame they appear,
        //     then return to direct once gone:
        let distort_map = r.create_rgba_texture(1, 1, &[255, 127, 0, 255]);
        let mut distort_pass = pass(ParticleProgram::Distort, ParticleBlend::Alpha, &white);
        distort_pass.distort = Some(distort_map);
        let mut f_distort = f.clone();
        f_distort.particles.push(batch(
            distort_pass,
            ParticleQueue::Distortion,
            1.0,
            sprite(-2.0, 2.0, -2.0, 2.0, 1.2, 0xFFFF_FFFF),
        ));
        r.render(
            &crate::Destination::Framebuffer(&ext_fb, [0, 0, layer_w as i32, layer_h as i32]),
            &DrawList {
                world: Some(f_distort),
                ..Default::default()
            },
            Color::BLACK,
        );
        ensure_eq!(
            r.presentation_target(),
            Some(((eye_w, eye_h), true)),
            "first frame with distortion particle routes through offscreen PostProcess"
        );
        let rgba_distorted = read_external(&r, "first-frame distortion")?;
        ensure!(
            rgba_distorted != rgba_direct,
            "distortion particle shifted scene pixels on its very first frame"
        );
        // Next frame without visible distortion returns immediately to direct (`post.used == false`):
        r.render(
            &crate::Destination::Framebuffer(&ext_fb, [0, 0, layer_w as i32, layer_h as i32]),
            &list,
            Color::BLACK,
        );
        ensure_eq!(
            r.presentation_target(),
            Some(((eye_w, eye_h), false)),
            "frame immediately following distortion returns straight to direct path"
        );
        ensure!(
            read_external(&r, "restored after distortion")? == rgba_direct,
            "restored direct pixels after distortion match baseline"
        );

        // 3c. `xr_oversample > 1.0` (`1.5×` -> `99 × 96`) switches to offscreen and returns
        //     immediately to direct when reset to `1.0×`:
        r.set_xr_oversample(1.5);
        r.render(
            &Destination::Framebuffer(&ext_fb, [0, 0, layer_w as i32, layer_h as i32]),
            &list,
            Color::BLACK,
        );
        ensure_eq!(
            r.presentation_target(),
            Some(((99, 96), true)),
            "1.5x oversample routes through 99x96 offscreen PostProcess target"
        );
        r.set_xr_oversample(1.0);
        r.render(
            &crate::Destination::Framebuffer(&ext_fb, [0, 0, layer_w as i32, layer_h as i32]),
            &list,
            Color::BLACK,
        );
        ensure_eq!(
            r.presentation_target(),
            Some(((99, 96), false)),
            "resetting oversample to 1.0x returns immediately to direct path"
        );
        ensure!(
            read_external(&r, "restored after oversample")? == rgba_direct,
            "restored direct pixels after oversample match baseline"
        );

        Ok(format!(
            "direct_passes={} pixels={}B exact_match=true",
            stats_direct.passes,
            rgba_direct.len()
        ))
    })();

    cleanup(&r);
    check_result
}

/// Verifies single-pass WebGL 2 stereo multiview (`OCULUS_multiview` /
/// `OVR_multiview2`) across both the direct `XRProjectionLayer` (`texture-array`)
/// fast path (including `XrPass` world-space UI quad + controller ray) and the
/// offscreen `PostProcess` / `Ramp` paths (`ScreenEffects`, `2.0×` oversample,
/// distortion particles, gamma ramp, and `XRWebGLLayer` presentation), matching
/// sequential two-pass stereo while cutting `render.world` draw calls in half
/// (`#1323`).
pub(super) async fn single_pass_multiview_matches_two_pass_and_halves_world_draws(
    make: Make<'_>,
) -> Outcome {
    use crate::billboards::{BillboardDraw, BillboardFrame, BillboardVertex};
    use crate::details::{DetailDraw, DetailFrame, DetailGeometry, STILL};
    use crate::particles::{ParticleBlend, ParticleCull, ParticleProgram, ParticleQueue};
    use crate::present::ScreenEffects;
    use crate::stats::Part;
    use crate::xr::{
        ControllerRay, FovTangents, Pose, StereoEyeInput, StereoViews, TheatreQuad, XR_WORLD_NEAR,
        XrEyeView,
    };
    use crate::{Color, Quad};
    use web_sys::WebGl2RenderingContext as C;

    let mut r = make();
    let Some(mv_mode) = r.multiview_mode() else {
        ensure!(
            !r.supports_multiview(),
            "supports_multiview must be false when multiview_mode is None on fresh renderer"
        );
        return Err(Problem::Skip(
            "WebGL 2 context exposes neither OCULUS_multiview nor OVR_multiview2".into(),
        ));
    };

    let (eye_w, eye_h) = (64u32, 64u32);
    let (layer_w, layer_h) = (eye_w * 2, eye_h);
    let raw = r.gl().context().clone();

    // 1. Side-by-side 2D external framebuffer (`XRWebGLLayer` reference).
    let ext_tex = raw.create_texture().ok_or("no external texture")?;
    raw.bind_texture(C::TEXTURE_2D, Some(&ext_tex));
    raw.tex_storage_2d(C::TEXTURE_2D, 1, C::RGBA8, layer_w as i32, layer_h as i32);
    let ext_depth = raw.create_texture().ok_or("no external depth")?;
    raw.bind_texture(C::TEXTURE_2D, Some(&ext_depth));
    raw.tex_storage_2d(
        C::TEXTURE_2D,
        1,
        C::DEPTH_COMPONENT32F,
        layer_w as i32,
        layer_h as i32,
    );
    let ext_fb = raw.create_framebuffer().ok_or("no external framebuffer")?;
    raw.bind_framebuffer(C::DRAW_FRAMEBUFFER, Some(&ext_fb));
    raw.framebuffer_texture_2d(
        C::DRAW_FRAMEBUFFER,
        C::COLOR_ATTACHMENT0,
        C::TEXTURE_2D,
        Some(&ext_tex),
        0,
    );
    raw.framebuffer_texture_2d(
        C::DRAW_FRAMEBUFFER,
        C::DEPTH_ATTACHMENT,
        C::TEXTURE_2D,
        Some(&ext_depth),
        0,
    );

    // 2. 2-layer `TEXTURE_2D_ARRAY` external color swapchain (`XRProjectionLayer`)
    //    and a readback framebuffer for layers 0 and 1.
    let mv_tex = raw.create_texture().ok_or("no multiview array texture")?;
    raw.bind_texture(C::TEXTURE_2D_ARRAY, Some(&mv_tex));
    raw.tex_storage_3d(
        C::TEXTURE_2D_ARRAY,
        1,
        C::RGBA8,
        eye_w as i32,
        eye_h as i32,
        2,
    );
    let read_fb = raw.create_framebuffer().ok_or("no readback framebuffer")?;
    r.gl().reset_state();

    let cleanup = |r: &Renderer| {
        let raw = r.gl().context();
        raw.bind_framebuffer(C::DRAW_FRAMEBUFFER, None);
        raw.bind_framebuffer(C::READ_FRAMEBUFFER, None);
        raw.delete_framebuffer(Some(&read_fb));
        raw.delete_framebuffer(Some(&ext_fb));
        raw.delete_texture(Some(&mv_tex));
        raw.delete_texture(Some(&ext_depth));
        raw.delete_texture(Some(&ext_tex));
        r.gl().reset_state();
    };

    let read_external = |r: &Renderer, label: &str| -> Result<Vec<u8>, Problem> {
        let raw = r.gl().context();
        let err = raw.get_error();
        ensure_eq!(err, C::NO_ERROR, "WebGL error after {label}");
        raw.bind_framebuffer(C::READ_FRAMEBUFFER, Some(&ext_fb));
        let mut out = vec![0u8; (layer_w * layer_h * 4) as usize];
        raw.read_pixels_with_opt_u8_array(
            0,
            0,
            layer_w as i32,
            layer_h as i32,
            C::RGBA,
            C::UNSIGNED_BYTE,
            Some(&mut out),
        )
        .map_err(|e| Problem::Fail(format!("readPixels ({label}): {e:?}")))?;
        r.gl().reset_state();
        Ok(out)
    };

    // Reads layers 0 and 1 of `mv_tex` and stitches them side-by-side (`layer 0` at
    // `x = 0..eye_w`, `layer 1` at `x = eye_w..2*eye_w`) to match `ext_fb` layout.
    let read_multiview = |r: &Renderer, label: &str| -> Result<Vec<u8>, Problem> {
        let raw = r.gl().context();
        let err = raw.get_error();
        ensure_eq!(err, C::NO_ERROR, "WebGL error after {label}");
        raw.bind_framebuffer(C::READ_FRAMEBUFFER, Some(&read_fb));
        let mut stitched = vec![0u8; (layer_w * layer_h * 4) as usize];
        let mut layer_buf = vec![0u8; (eye_w * eye_h * 4) as usize];
        for layer in 0..2u32 {
            raw.framebuffer_texture_layer(
                C::READ_FRAMEBUFFER,
                C::COLOR_ATTACHMENT0,
                Some(&mv_tex),
                0,
                layer as i32,
            );
            raw.read_pixels_with_opt_u8_array(
                0,
                0,
                eye_w as i32,
                eye_h as i32,
                C::RGBA,
                C::UNSIGNED_BYTE,
                Some(&mut layer_buf),
            )
            .map_err(|e| Problem::Fail(format!("readPixels layer {layer} ({label}): {e:?}")))?;
            for y in 0..eye_h {
                let src = (y * eye_w * 4) as usize;
                let dst = ((y * layer_w + layer * eye_w) * 4) as usize;
                let row_bytes = (eye_w * 4) as usize;
                stitched[dst..dst + row_bytes].copy_from_slice(&layer_buf[src..src + row_bytes]);
            }
        }
        r.gl().reset_state();
        Ok(stitched)
    };

    // Exact byte equality on single-sampled `OVR_multiview2` / `OCULUS_multiview`.
    let compare_frames = |mv: &[u8], ref_2pass: &[u8], label: &str| -> Result<(), Problem> {
        if mv != ref_2pass {
            for y in 0..layer_h {
                for x in 0..layer_w {
                    ensure_eq!(
                        pixel(mv, layer_w, x, y),
                        pixel(ref_2pass, layer_w, x, y),
                        "{label} mismatch at ({x}, {y})"
                    );
                }
            }
        }
        Ok(())
    };

    let check_result = (|| -> Result<String, Problem> {
        let green = r.create_rgba_texture(1, 1, &[0, 255, 0, 255]);
        let red = r.create_rgba_texture(1, 1, &[255, 0, 0, 255]);
        let blue = r.create_rgba_texture(1, 1, &[0, 0, 255, 255]);
        let cyan = r.create_rgba_texture(1, 1, &[0, 220, 220, 255]);
        let yellow = r.create_rgba_texture(1, 1, &[220, 220, 0, 255]);
        let white = r.create_rgba_texture(1, 1, &[255, 255, 255, 255]);

        let sky_cube = dds_texture(&r, true, [120, 80, 0, 255])?;
        let sky_clouds = dds_texture(&r, false, [255; 4])?;
        let sky_textures = SkyTextures {
            sections: vec![SkySection {
                cube: sky_cube,
                clouds: sky_clouds,
                sun: None,
            }],
        };
        let sky_frame = SkyFrame {
            section: 0,
            section_b: 0,
            sun_section: 0,
            color: [127, 127, 127, 0],
            rotation: 0.0,
            clouds: None,
            sun: None,
        };

        // Static world geometry:
        // - Draw 0 (`z = 2.0`): CW green quad in centre.
        // - Draw 1 (`z = 3.0`): CW red quad partially occluded behind Draw 0.
        // - Draw 2 (`z = 1.1`): CCW back-facing blue quad (must be culled).
        // - Draw 3 (`x = -2.20..-1.90, z = 2.0`): CW cyan quad visible ONLY in left eye's
        //   outward frustum (`left = -1.20` -> `x >= -2.60` at `z = 2.0`, vs right eye
        //   `left = -0.80` -> `x >= -1.40` at `z = 2.0`, sphere radius `0.25` outside right!).
        // - Draw 4 (`x = +1.90..+2.20, z = 2.0`): CW yellow quad visible ONLY in right eye's
        //   outward frustum (`right = +1.20` -> `x <= +2.60`, outside left eye `x <= +1.40`!).
        let mut geom_bytes = Vec::new();
        for p in [
            [-0.40, -0.40, 2.0],
            [-0.40, 0.40, 2.0],
            [0.30, 0.40, 2.0],
            [0.30, -0.40, 2.0],
            [-0.20, -0.20, 3.0],
            [-0.20, 0.65, 3.0],
            [0.60, 0.65, 3.0],
            [0.60, -0.20, 3.0],
            [0.80, -0.80, 1.1],
            [0.80, 0.80, 1.1],
            [-0.80, 0.80, 1.1],
            [-0.80, -0.80, 1.1],
            [-2.20, -0.25, 2.0],
            [-2.20, 0.25, 2.0],
            [-1.90, 0.25, 2.0],
            [-1.90, -0.25, 2.0],
            [1.90, -0.25, 2.0],
            [1.90, 0.25, 2.0],
            [2.20, 0.25, 2.0],
            [2.20, -0.25, 2.0],
        ] {
            geom_bytes.extend(vertex(p, 0, 0, [0xFF, 0xFF, 0xFF, 0xFF, 0, 0, 0, 0]));
        }
        let g = LevelGeom {
            header: None,
            vertex_buffers: vec![VertexBuffer {
                elements: Layout::VertexLit.elements(),
                layout: Some(Layout::VertexLit),
                stride: 32,
                vertex_count: 20,
                data: geom_bytes,
            }],
            index_buffers: vec![vec![
                0, 1, 2, 0, 2, 3, 4, 5, 6, 4, 6, 7, 8, 9, 10, 8, 10, 11, 12, 13, 14, 12, 14, 15,
                16, 17, 18, 16, 18, 19,
            ]],
            progressive_meshes: Vec::new(),
        };
        let surfaces = [
            surface(Program::SelfLight, Some(green)),
            surface(Program::SelfLight, Some(red)),
            surface(Program::SelfLight, Some(blue)),
            surface(Program::SelfLight, Some(cyan)),
            surface(Program::SelfLight, Some(yellow)),
        ];
        let world_draws = [
            WorldDraw {
                surface: 0,
                first_index: 0,
                index_count: 6,
                sphere: [-0.05, 0.0, 2.0, 0.6],
                ..draw(0, None)
            },
            WorldDraw {
                surface: 1,
                first_index: 6,
                index_count: 6,
                sphere: [0.20, 0.22, 3.0, 0.7],
                ..draw(1, None)
            },
            WorldDraw {
                surface: 2,
                first_index: 12,
                index_count: 6,
                sphere: [0.0, 0.0, 1.1, 1.2],
                ..draw(2, None)
            },
            WorldDraw {
                surface: 3,
                first_index: 18,
                index_count: 6,
                sphere: [-2.05, 0.0, 2.0, 0.25],
                ..draw(3, None)
            },
            WorldDraw {
                surface: 4,
                first_index: 24,
                index_count: 6,
                sphere: [2.05, 0.0, 2.0, 0.25],
                ..draw(4, None)
            },
        ];
        let world = r
            .create_world(&g, &surfaces, &world_draws, Some(&sky_textures))
            .map_err(fail("multiview stereo world"))?;

        // Detail objects (`vs_detail_still_mv`).
        let detail_geom = DetailGeometry::new(
            &[
                ([-0.5, 0.0, 0.0], [0.5, 0.5]),
                ([0.5, 0.0, 0.0], [0.5, 0.5]),
                ([-0.5, 1.0, 0.0], [0.5, 0.5]),
                ([0.5, 1.0, 0.0], [0.5, 0.5]),
            ],
            &[0, 1, 2, 2, 1, 3],
        );
        r.set_details(&[detail_geom], &white, false, 4);
        let detail_frame = DetailFrame {
            instances: Arc::new(vec![[0.45, -0.65, 1.7, 0.30, 1.0, 0.0, 0.0, 0.0]]),
            draws: vec![DetailDraw {
                model: 0,
                list: STILL,
                first: 0,
                count: 1,
            }],
            sway: [0.0, 0.0, 1.0, 1.0, 1.0],
            time: 0.0,
        };

        // Billboards (`vs_billboard_mv`).
        r.set_billboards(&[(white.clone(), white.clone())], 1);
        let bb_quad = [
            ([-0.65, -0.65, 1.8], [0.0, 1.0]),
            ([-0.65, -0.40, 1.8], [0.0, 0.0]),
            ([-0.40, -0.40, 1.8], [1.0, 0.0]),
            ([-0.40, -0.65, 1.8], [1.0, 1.0]),
        ];
        let bb_vert = |(pos, uv): ([f32; 3], [f32; 2])| {
            BillboardVertex {
                position0: pos,
                position1: pos,
                normal0: [0.0, 1.0, 0.0],
                normal1: [0.0, 1.0, 0.0],
                colour: [0, 0, 255, 255],
                uv0: uv,
                uv1: uv,
                rgbh0: [180, 80, 200, 0],
                rgbh1: [180, 80, 200, 0],
            }
            .packed()
        };
        let billboard_frame = BillboardFrame {
            vertices: Arc::new(vec![
                bb_vert(bb_quad[0]),
                bb_vert(bb_quad[1]),
                bb_vert(bb_quad[2]),
                bb_vert(bb_quad[0]),
                bb_vert(bb_quad[2]),
                bb_vert(bb_quad[3]),
            ]),
            draws: vec![BillboardDraw {
                set: 0,
                first: 0,
                count: 6,
            }],
        };

        // Particles (`vs_particle_mv`, `vs_distort_mv`).
        let mut cw_visible = batch(
            pass(ParticleProgram::Set, ParticleBlend::Off, &white),
            ParticleQueue::Early,
            1.0,
            sprite(-0.20, 0.02, 0.45, 0.65, 1.5, 0xFFFF_FFFF),
        );
        cw_visible.cull = ParticleCull::CounterClockwise;
        let mut ccw_culled = batch(
            pass(ParticleProgram::Set, ParticleBlend::Off, &white),
            ParticleQueue::Early,
            1.0,
            sprite(-1.5, 1.5, -1.5, 1.5, 1.05, 0xFFFF_00FF),
        );
        ccw_culled.cull = ParticleCull::Clockwise;
        let base_particles = vec![cw_visible, ccw_culled];

        let head = Pose {
            position: [0.0, 0.0, 0.0],
            orientation: [0.0, 0.0, 0.0, 1.0],
        };
        let ipd = 0.40f32;
        let eye_inputs_sbs = [
            StereoEyeInput {
                pose: Pose {
                    position: [-ipd * 0.5, 0.0, 0.0],
                    orientation: head.orientation,
                },
                fov: FovTangents {
                    left: -1.20,
                    right: 0.80,
                    up: 1.0,
                    down: -1.0,
                },
                viewport: [0, 0, eye_w as i32, eye_h as i32],
            },
            StereoEyeInput {
                pose: Pose {
                    position: [ipd * 0.5, 0.0, 0.0],
                    orientation: head.orientation,
                },
                fov: FovTangents {
                    left: -0.80,
                    right: 1.20,
                    up: 1.0,
                    down: -1.0,
                },
                viewport: [eye_w as i32, 0, eye_w as i32, eye_h as i32],
            },
        ];
        let mut eye_inputs_mv = eye_inputs_sbs;
        eye_inputs_mv[1].viewport = [0, 0, eye_w as i32, eye_h as i32];

        let stereo_sbs = StereoViews::new(head, eye_inputs_sbs, XR_WORLD_NEAR, 100.0)
            .ok_or("invalid sbs stereo rig")?;
        let stereo_mv = StereoViews::new(head, eye_inputs_mv, XR_WORLD_NEAR, 100.0)
            .ok_or("invalid multiview stereo rig")?;
        let xr_views_sbs = eye_inputs_sbs.map(XrEyeView::from_input);
        let xr_views_mv = eye_inputs_mv.map(XrEyeView::from_input);
        let quad = TheatreQuad::anchor(head);

        let mut f_sbs = frame(world, Some(sky_frame));
        f_sbs.light.ambient = [50.0 / 255.0, 50.0 / 255.0, 0.0];
        f_sbs.clear = [32.0 / 255.0, 0.0, 0.0];
        f_sbs.effects = Some(ScreenEffects::identity());
        f_sbs.details = Some(detail_frame);
        f_sbs.billboards = Some(billboard_frame);
        f_sbs.particles = base_particles;
        f_sbs.stereo = Some(stereo_sbs.eyes);

        let mut f_mv = f_sbs.clone();
        f_mv.stereo = Some(stereo_mv.eyes);

        let list_sbs = DrawList {
            world: Some(f_sbs.clone()),
            ..Default::default()
        };
        let list_mv = DrawList {
            world: Some(f_mv.clone()),
            ..Default::default()
        };

        // A. Direct `1.0×` single-pass multiview (`XRProjectionLayer`) vs two-pass (`XRWebGLLayer`):
        r.set_multiview_enabled(false);
        r.take_frame_stats();
        r.render_xr(
            crate::XrTarget::Framebuffer(&ext_fb, (layer_w, layer_h)),
            &list_sbs,
            Color::BLACK,
            &quad,
            &xr_views_sbs,
            None,
        );
        let stats_2pass = r.take_frame_stats();
        let rgba_2pass = read_external(&r, "two-pass direct stereo")?;

        r.set_multiview_enabled(true);
        r.take_frame_stats();
        r.render_xr(
            crate::XrTarget::TextureArray(&mv_tex, (eye_w, eye_h)),
            &list_mv,
            Color::BLACK,
            &quad,
            &xr_views_mv,
            None,
        );
        let stats_mv = r.take_frame_stats();
        let rgba_mv = read_multiview(&r, "multiview direct stereo")?;

        let count_color = |buf: &[u8], x0: u32, pred: &dyn Fn([u8; 4]) -> bool| -> u32 {
            let mut n = 0;
            for y in 0..eye_h {
                for lx in 0..eye_w {
                    if pred(pixel(buf, layer_w, x0 + lx, y)) {
                        n += 1;
                    }
                }
            }
            n
        };
        let is_cyan = |p: [u8; 4]| p[0] < 20 && p[1] > 200 && p[2] > 200;
        let is_yellow = |p: [u8; 4]| p[0] > 200 && p[1] > 200 && p[2] < 20;
        ensure!(
            count_color(&rgba_mv, 0, &is_cyan) > 0 && count_color(&rgba_mv, eye_w, &is_cyan) == 0,
            "left-only outer-frustum cyan draw must render in layer 0 only"
        );
        ensure!(
            count_color(&rgba_mv, eye_w, &is_yellow) > 0
                && count_color(&rgba_mv, 0, &is_yellow) == 0,
            "right-only outer-frustum yellow draw must render in layer 1 only"
        );
        compare_frames(&rgba_mv, &rgba_2pass, "direct multiview vs two-pass")?;

        ensure!(
            stats_mv.total().draws * 2 <= stats_2pass.total().draws + 2
                && stats_mv.part(Part::Sky).draws * 2 == stats_2pass.part(Part::Sky).draws
                && stats_mv.part(Part::Details).draws * 2 == stats_2pass.part(Part::Details).draws
                && stats_mv.part(Part::Billboards).draws * 2
                    == stats_2pass.part(Part::Billboards).draws
                && stats_mv.part(Part::Particles).draws * 2
                    == stats_2pass.part(Part::Particles).draws
                && stats_mv.part(Part::WorldEarly).draws < stats_2pass.part(Part::WorldEarly).draws,
            "multiview must halve per-pass draws: mv={:?} vs 2pass={:?}",
            stats_mv.total(),
            stats_2pass.total()
        );
        ensure_eq!(
            r.presentation_target(),
            None,
            "direct multiview allocates no offscreen PostProcess target"
        );
        ensure_eq!(
            stats_mv.passes,
            1,
            "direct multiview encodes both eyes in 1 render pass"
        );

        // B. Direct `1.0×` multiview WITH translucent `1600 × 1200` UI quad + 3D controller ray:
        let badge = r.create_rgba_texture(1, 1, &[240, 40, 40, 255]);
        let hud_quad = Quad::new(
            crate::Rect {
                x: 420.0,
                y: 300.0,
                width: 184.0,
                height: 168.0,
            },
            &badge,
        );
        let ray = ControllerRay {
            origin: [0.35, -0.35, 0.10],
            direction: [-0.45, 0.25, 1.70],
        };
        let ui_world_sbs = DrawList {
            world: Some(f_sbs.clone()),
            quads: vec![hud_quad.clone()],
            ..Default::default()
        };
        let ui_world_mv = DrawList {
            world: Some(f_mv.clone()),
            quads: vec![hud_quad],
            ..Default::default()
        };
        r.set_multiview_enabled(false);
        r.render_xr(
            crate::XrTarget::Framebuffer(&ext_fb, (layer_w, layer_h)),
            &ui_world_sbs,
            Color::BLACK,
            &quad,
            &xr_views_sbs,
            Some(ray),
        );
        let rgba_ui_2pass = read_external(&r, "two-pass stereo + UI + ray")?;

        r.set_multiview_enabled(true);
        r.take_frame_stats();
        r.render_xr(
            crate::XrTarget::TextureArray(&mv_tex, (eye_w, eye_h)),
            &ui_world_mv,
            Color::BLACK,
            &quad,
            &xr_views_mv,
            Some(ray),
        );
        let stats_ui_mv = r.take_frame_stats();
        let rgba_ui_mv = read_multiview(&r, "multiview stereo + UI + ray")?;
        compare_frames(
            &rgba_ui_mv,
            &rgba_ui_2pass,
            "direct multiview + UI quad + controller ray",
        )?;
        // The two-pass reference above prepared the translucent UI texture,
        // which the HUD cache reuses: the world pass alone, the UI quad and
        // ray composited inside it.
        ensure_eq!(
            stats_ui_mv.passes,
            1,
            "direct multiview composites world + UI quad + ray in the same swapchain pass"
        );

        // Opaque UI-only menu (`world: None`) + ray in multiview:
        let menu_only = DrawList {
            quads: vec![Quad::new(crate::Rect::SCREEN, &badge)],
            ..Default::default()
        };
        r.set_multiview_enabled(false);
        r.render_xr(
            crate::XrTarget::Framebuffer(&ext_fb, (layer_w, layer_h)),
            &menu_only,
            Color::BLACK,
            &quad,
            &xr_views_sbs,
            Some(ray),
        );
        let rgba_menu_2pass = read_external(&r, "two-pass menu + ray")?;
        r.set_multiview_enabled(true);
        r.render_xr(
            crate::XrTarget::TextureArray(&mv_tex, (eye_w, eye_h)),
            &menu_only,
            Color::BLACK,
            &quad,
            &xr_views_mv,
            Some(ray),
        );
        let rgba_menu_mv = read_multiview(&r, "multiview menu + ray")?;
        compare_frames(
            &rgba_menu_mv,
            &rgba_menu_2pass,
            "multiview opaque menu + ray",
        )?;

        // C. Offscreen multiview paths:
        //    1) Active `ScreenEffects` (`color_add = [64, 0, 0]`):
        let mut tint = ScreenEffects::identity();
        tint.color_add = [64, 0, 0];
        let mut f_tint_sbs = f_sbs.clone();
        f_tint_sbs.effects = Some(tint);
        let mut f_tint_mv = f_mv.clone();
        f_tint_mv.effects = Some(tint);

        r.set_multiview_enabled(false);
        r.render_xr(
            crate::XrTarget::Framebuffer(&ext_fb, (layer_w, layer_h)),
            &DrawList {
                world: Some(f_tint_sbs.clone()),
                ..Default::default()
            },
            Color::BLACK,
            &quad,
            &xr_views_sbs,
            None,
        );
        let rgba_tint_2pass = read_external(&r, "two-pass ScreenEffects")?;

        r.set_multiview_enabled(true);
        r.render_xr(
            crate::XrTarget::TextureArray(&mv_tex, (eye_w, eye_h)),
            &DrawList {
                world: Some(f_tint_mv),
                ..Default::default()
            },
            Color::BLACK,
            &quad,
            &xr_views_mv,
            None,
        );
        let rgba_tint_mv = read_multiview(&r, "multiview ScreenEffects (XRProjectionLayer)")?;
        compare_frames(
            &rgba_tint_mv,
            &rgba_tint_2pass,
            "offscreen multiview ScreenEffects (XRProjectionLayer)",
        )?;

        r.render_xr(
            crate::XrTarget::Framebuffer(&ext_fb, (layer_w, layer_h)),
            &DrawList {
                world: Some(f_tint_sbs),
                ..Default::default()
            },
            Color::BLACK,
            &quad,
            &xr_views_sbs,
            None,
        );
        let rgba_tint_sbs_mv = read_external(&r, "multiview ScreenEffects (XRWebGLLayer)")?;
        compare_frames(
            &rgba_tint_sbs_mv,
            &rgba_tint_2pass,
            "offscreen multiview ScreenEffects (XRWebGLLayer)",
        )?;

        //    2) `2.0×` supersampling (`1x` single-sampled multiview -> exact byte match!):
        r.set_xr_oversample(2.0);
        r.set_multiview_enabled(false);
        r.take_frame_stats();
        r.render_xr(
            crate::XrTarget::Framebuffer(&ext_fb, (layer_w, layer_h)),
            &list_sbs,
            Color::BLACK,
            &quad,
            &xr_views_sbs,
            None,
        );
        let stats_2x_2pass = r.take_frame_stats();
        let rgba_2x_2pass = read_external(&r, "two-pass 2.0x supersample")?;

        r.set_multiview_enabled(true);
        r.take_frame_stats();
        r.render_xr(
            crate::XrTarget::TextureArray(&mv_tex, (eye_w, eye_h)),
            &list_mv,
            Color::BLACK,
            &quad,
            &xr_views_mv,
            None,
        );
        let stats_2x_mv = r.take_frame_stats();
        let rgba_2x_mv = read_multiview(&r, "multiview 2.0x supersample")?;
        ensure_eq!(
            r.presentation_target(),
            Some(((eye_w * 2, eye_h * 2), true)),
            "2.0x multiview allocates 128x128 2-layer PostProcess target"
        );
        ensure!(
            stats_2x_mv.part(Part::WorldEarly).draws < stats_2x_2pass.part(Part::WorldEarly).draws,
            "2.0x multiview halves world draws"
        );
        compare_frames(
            &rgba_2x_mv,
            &rgba_2x_2pass,
            "2.0x supersampled multiview vs two-pass",
        )?;
        r.set_xr_oversample(1.0);

        //    3) Distortion particles + non-identity gamma ramp (`PostProcess` -> `Ramp` multiview):
        let distort_map = r.create_rgba_texture(1, 1, &[255, 127, 0, 255]);
        let mut distort_pass = pass(ParticleProgram::Distort, ParticleBlend::Alpha, &white);
        distort_pass.distort = Some(distort_map);
        let distort_batch = batch(
            distort_pass,
            ParticleQueue::Distortion,
            1.0,
            sprite(-1.5, 1.5, -1.5, 1.5, 1.2, 0xFFFF_FFFF),
        );
        let mut f_dr_sbs = f_sbs;
        f_dr_sbs.particles.push(distort_batch.clone());
        let mut f_dr_mv = f_mv;
        f_dr_mv.particles.push(distort_batch);
        let ramp: [u16; 256] =
            std::array::from_fn(|i| (((i as u32 * 192 / 255) + 32) * 257).min(65535) as u16);

        r.set_multiview_enabled(false);
        r.render_xr(
            crate::XrTarget::Framebuffer(&ext_fb, (layer_w, layer_h)),
            &DrawList {
                world: Some(f_dr_sbs.clone()),
                ramp: Some(ramp),
                ..Default::default()
            },
            Color::BLACK,
            &quad,
            &xr_views_sbs,
            None,
        );
        let rgba_dr_2pass = read_external(&r, "two-pass distortion + ramp")?;

        r.set_multiview_enabled(true);
        r.render_xr(
            crate::XrTarget::TextureArray(&mv_tex, (eye_w, eye_h)),
            &DrawList {
                world: Some(f_dr_mv),
                ramp: Some(ramp),
                ..Default::default()
            },
            Color::BLACK,
            &quad,
            &xr_views_mv,
            None,
        );
        let rgba_dr_mv = read_multiview(&r, "multiview distortion + ramp (XRProjectionLayer)")?;
        compare_frames(
            &rgba_dr_mv,
            &rgba_dr_2pass,
            "multiview distortion + ramp (XRProjectionLayer)",
        )?;

        r.render_xr(
            crate::XrTarget::Framebuffer(&ext_fb, (layer_w, layer_h)),
            &DrawList {
                world: Some(f_dr_sbs),
                ramp: Some(ramp),
                ..Default::default()
            },
            Color::BLACK,
            &quad,
            &xr_views_sbs,
            None,
        );
        let rgba_dr_sbs_mv = read_external(&r, "multiview distortion + ramp (XRWebGLLayer)")?;
        compare_frames(
            &rgba_dr_sbs_mv,
            &rgba_dr_2pass,
            "multiview distortion + ramp (XRWebGLLayer)",
        )?;

        Ok(format!(
            "mode={} draws={}->{} passes={}",
            mv_mode.name(),
            stats_2pass.total().draws,
            stats_mv.total().draws,
            stats_mv.passes
        ))
    })();

    cleanup(&r);
    check_result
}

/// Verifies `#1332` and `#1348`:
/// 1. `probe_multiview` binds single-sampled `framebufferTextureMultiviewOVR`
///    (`MultiviewMode::Ovr`) across both `OVR_multiview2` and
///    `OCULUS_multiview` (never calling `framebufferTextureMultisampleMultiviewOVR`,
///    so `PostProcess` `scene` and `distortion` always share populated
///    single-sampled `Depth24`).
/// 2. Off-frustum `ParticleQueue::Distortion` campfires (and prior `MenuLens`
///    `post.distorted` state) take the 1-pass `direct` stereo path
///    (`presentation_target` `used == false`), while in-frustum distortion
///    sprites shift scene pixels faithfully and match two-pass stereo pixel for
///    pixel under multiview (`compare_frames`).
/// 3. `draw_xr_opaque_ui` with `MenuLens` (`supersample: 2`) forces 1:1
///    `1600 × 1200` presentation without hitting `$user$rendertarget`'s `2048`
///    cap or applying `blur = 1.0`.
/// 4. Repeated `render_xr` frames with identical translucent HUD quads call
///    `generate_mipmap` on frame 1 and zero times on frame 2, invalidate
///    properly after an opaque menu frame or quad change, skip `XrPass` for
///    all-transparent quads, and render tight 3D HUD sub-quads matching full
///    `[0..1, 0..1]` quad rendering pixel for pixel.
pub async fn xr_frustum_distortion_unblurred_lens_and_cached_hud_subquads(
    make: Make<'_>,
) -> Outcome {
    use super::ensure_near;
    use crate::gl::{Call, Consts as C, MultiviewMode};
    use crate::particles::{ParticleBlend, ParticleProgram, ParticleQueue};
    use crate::present::{Presentation, ScreenEffects};
    use crate::xr::{
        FovTangents, Pose, StereoEyeInput, StereoViews, TheatreQuad, UvRect, XR_UI_TARGET_HEIGHT,
        XR_UI_TARGET_WIDTH, XR_WORLD_NEAR, XrEyeView, hud_uv_rects,
    };
    use crate::{Color, MenuLens, Quad, Rect};

    let mut r = make();
    let (eye_w, eye_h) = (256u32, 256u32);
    let (layer_w, layer_h) = (eye_w * 2, eye_h);
    let raw = r.gl().context().clone();

    let ext_tex = raw.create_texture().ok_or("no external texture")?;
    raw.bind_texture(C::TEXTURE_2D, Some(&ext_tex));
    raw.tex_storage_2d(C::TEXTURE_2D, 1, C::RGBA8, layer_w as i32, layer_h as i32);
    let ext_depth = raw.create_texture().ok_or("no external depth")?;
    raw.bind_texture(C::TEXTURE_2D, Some(&ext_depth));
    raw.tex_storage_2d(
        C::TEXTURE_2D,
        1,
        C::DEPTH_COMPONENT24,
        layer_w as i32,
        layer_h as i32,
    );
    let ext_fb = raw.create_framebuffer().ok_or("no external framebuffer")?;
    raw.bind_framebuffer(C::DRAW_FRAMEBUFFER, Some(&ext_fb));
    raw.framebuffer_texture_2d(
        C::DRAW_FRAMEBUFFER,
        C::COLOR_ATTACHMENT0,
        C::TEXTURE_2D,
        Some(&ext_tex),
        0,
    );
    raw.framebuffer_texture_2d(
        C::DRAW_FRAMEBUFFER,
        C::DEPTH_ATTACHMENT,
        C::TEXTURE_2D,
        Some(&ext_depth),
        0,
    );

    let mv_tex = raw.create_texture().ok_or("no multiview array texture")?;
    raw.bind_texture(C::TEXTURE_2D_ARRAY, Some(&mv_tex));
    raw.tex_storage_3d(
        C::TEXTURE_2D_ARRAY,
        1,
        C::RGBA8,
        eye_w as i32,
        eye_h as i32,
        2,
    );
    let read_fb = raw.create_framebuffer().ok_or("no readback framebuffer")?;
    r.gl().reset_state();

    let cleanup = |r: &Renderer| {
        let raw = r.gl().context();
        raw.bind_framebuffer(C::DRAW_FRAMEBUFFER, None);
        raw.bind_framebuffer(C::READ_FRAMEBUFFER, None);
        raw.delete_framebuffer(Some(&read_fb));
        raw.delete_framebuffer(Some(&ext_fb));
        raw.delete_texture(Some(&mv_tex));
        raw.delete_texture(Some(&ext_depth));
        raw.delete_texture(Some(&ext_tex));
        r.gl().reset_state();
    };

    let read_external = |r: &Renderer, label: &str| -> Result<Vec<u8>, Problem> {
        let raw = r.gl().context();
        let err = raw.get_error();
        ensure_eq!(err, C::NO_ERROR, "WebGL error after {label}");
        raw.bind_framebuffer(C::READ_FRAMEBUFFER, Some(&ext_fb));
        let mut out = vec![0u8; (layer_w * layer_h * 4) as usize];
        raw.read_pixels_with_opt_u8_array(
            0,
            0,
            layer_w as i32,
            layer_h as i32,
            C::RGBA,
            C::UNSIGNED_BYTE,
            Some(&mut out),
        )
        .map_err(|e| Problem::Fail(format!("readPixels ({label}): {e:?}")))?;
        r.gl().reset_state();
        Ok(out)
    };

    let read_multiview = |r: &Renderer, label: &str| -> Result<Vec<u8>, Problem> {
        let raw = r.gl().context();
        let err = raw.get_error();
        ensure_eq!(err, C::NO_ERROR, "WebGL error after {label}");
        raw.bind_framebuffer(C::READ_FRAMEBUFFER, Some(&read_fb));
        let mut stitched = vec![0u8; (layer_w * layer_h * 4) as usize];
        let mut layer_buf = vec![0u8; (eye_w * eye_h * 4) as usize];
        for layer in 0..2u32 {
            raw.framebuffer_texture_layer(
                C::READ_FRAMEBUFFER,
                C::COLOR_ATTACHMENT0,
                Some(&mv_tex),
                0,
                layer as i32,
            );
            raw.read_pixels_with_opt_u8_array(
                0,
                0,
                eye_w as i32,
                eye_h as i32,
                C::RGBA,
                C::UNSIGNED_BYTE,
                Some(&mut layer_buf),
            )
            .map_err(|e| Problem::Fail(format!("readPixels layer {layer} ({label}): {e:?}")))?;
            for y in 0..eye_h {
                let src = (y * eye_w * 4) as usize;
                let dst = ((y * layer_w + layer * eye_w) * 4) as usize;
                let row_bytes = (eye_w * 4) as usize;
                stitched[dst..dst + row_bytes].copy_from_slice(&layer_buf[src..src + row_bytes]);
            }
        }
        r.gl().reset_state();
        Ok(stitched)
    };

    let compare_frames = |mv: &[u8], ref_2pass: &[u8], label: &str| -> Result<(), Problem> {
        if mv != ref_2pass {
            for y in 0..layer_h {
                for x in 0..layer_w {
                    ensure_eq!(
                        pixel(mv, layer_w, x, y),
                        pixel(ref_2pass, layer_w, x, y),
                        "{label} mismatch at ({x}, {y})"
                    );
                }
            }
        }
        Ok(())
    };

    let check_result = (|| -> Result<String, Problem> {
        // --- 1. Single-sampled `OVR_multiview2` / `OCULUS_multiview` dispatch (#1348) ---
        // Exercise `probe_multiview`, `framebuffer_multiview`, and `bind_external_multiview`
        // on isolated `OffscreenCanvas` WebGL 2 contexts exposing `OCULUS_multiview` and
        // `OVR_multiview2` (runs even on macOS ANGLE Metal without native multiview):
        {
            use crate::gl::{Gl, TexFormat};
            use js_sys::wasm_bindgen::JsCast;

            for exposed_ext in ["OCULUS_multiview", "OVR_multiview2"] {
                let script = format!(
                    r#"(() => {{
                        const canvas = new OffscreenCanvas(4, 4);
                        const gl = canvas.getContext('webgl2');
                        if (!gl) return null;
                        const state = {{ singleCalls: 0, msaaCalls: 0 }};
                        const origGetExt = gl.getExtension.bind(gl);
                        const origGetParam = gl.getParameter.bind(gl);
                        const ext = {{
                            framebufferTextureMultiviewOVR(target, attachment, tex, level, baseView, numViews) {{
                                state.singleCalls += 1;
                                if (tex) gl.framebufferTextureLayer(target, attachment, tex, level, baseView);
                            }},
                            framebufferTextureMultisampleMultiviewOVR() {{
                                state.msaaCalls += 1;
                            }},
                        }};
                        gl.getExtension = (name) => name === '{exposed_ext}' ? ext : (name === 'OVR_multiview2' || name === 'OCULUS_multiview' ? null : origGetExt(name));
                        gl.getParameter = (pname) => pname === 0x9631 ? 2 : origGetParam(pname);
                        return {{ gl, state }};
                    }})()"#,
                );
                let mock_obj = js_sys::eval(&script)
                    .map_err(|e| Problem::Fail(format!("mock {exposed_ext} eval: {e:?}")))?;
                if !mock_obj.is_null() && !mock_obj.is_undefined() {
                    let mock_ctx: web_sys::WebGl2RenderingContext =
                        js_sys::Reflect::get(&mock_obj, &"gl".into())
                            .map_err(|e| Problem::Fail(format!("mock gl: {e:?}")))?
                            .dyn_into()
                            .map_err(|_| Problem::Fail("mock gl cast".into()))?;
                    let mock_state = js_sys::Reflect::get(&mock_obj, &"state".into())
                        .map_err(|e| Problem::Fail(format!("mock state: {e:?}")))?;
                    let mock_gl = Gl::new(mock_ctx.clone());

                    ensure_eq!(
                        mock_gl.multiview(),
                        Some(MultiviewMode::Ovr),
                        "probe_multiview({exposed_ext}) selects single-sampled MultiviewMode::Ovr"
                    );

                    let col_arr = mock_gl.texture_array(TexFormat::Rgba8, 4, 4, 1, 2);
                    let dep_arr = mock_gl.texture_array(TexFormat::Depth24, 4, 4, 1, 2);
                    let _fb = mock_gl.framebuffer_multiview(Some(&col_arr), Some(&dep_arr));

                    let ext_mv_fb = mock_gl.external_framebuffer();
                    let ext_arr = mock_ctx.create_texture().ok_or("mock ext_arr")?;
                    mock_ctx.bind_texture(C::TEXTURE_2D_ARRAY, Some(&ext_arr));
                    mock_ctx.tex_storage_3d(C::TEXTURE_2D_ARRAY, 1, C::RGBA8, 4, 4, 2);
                    mock_gl.reset_state();
                    mock_gl.bind_external_multiview(&ext_mv_fb, &ext_arr, Some(&dep_arr));

                    let single_calls = js_sys::Reflect::get(&mock_state, &"singleCalls".into())
                        .ok()
                        .and_then(|v| v.as_f64())
                        .unwrap_or(0.0) as u32;
                    let msaa_calls = js_sys::Reflect::get(&mock_state, &"msaaCalls".into())
                        .ok()
                        .and_then(|v| v.as_f64())
                        .unwrap_or(0.0) as u32;
                    ensure_eq!(
                        single_calls,
                        4,
                        "{exposed_ext} attached colour + depth via framebufferTextureMultiviewOVR"
                    );
                    ensure_eq!(
                        msaa_calls,
                        0,
                        "{exposed_ext} never calls framebufferTextureMultisampleMultiviewOVR"
                    );
                    mock_ctx.delete_texture(Some(&ext_arr));
                }
            }
        }

        let green = r.create_rgba_texture(1, 1, &[0, 220, 0, 255]);
        let white = r.create_rgba_texture(1, 1, &[255, 255, 255, 255]);
        // Vertical green quad at `z = 2.5`, `x` in `[-0.45, 0.45]`, `y` in `[-0.8, 0.8]`.
        let mut geom_bytes = Vec::new();
        for p in [
            [-0.45, -0.80, 2.5],
            [-0.45, 0.80, 2.5],
            [0.45, 0.80, 2.5],
            [0.45, -0.80, 2.5],
        ] {
            geom_bytes.extend(vertex(p, 0, 0, [0xFF, 0xFF, 0xFF, 0xFF, 0, 0, 0, 0]));
        }
        let g = LevelGeom {
            header: None,
            vertex_buffers: vec![VertexBuffer {
                elements: Layout::VertexLit.elements(),
                layout: Some(Layout::VertexLit),
                stride: 32,
                vertex_count: 4,
                data: geom_bytes,
            }],
            index_buffers: vec![vec![0, 1, 2, 0, 2, 3]],
            progressive_meshes: Vec::new(),
        };
        let surfaces = [surface(Program::SelfLight, Some(green))];
        let world_draw = WorldDraw {
            surface: 0,
            index_count: 6,
            sphere: [0.0, 0.0, 2.5, 1.2],
            ..draw(0, None)
        };
        let world = r
            .create_world(&g, &surfaces, &[world_draw], None)
            .map_err(fail("1332 stereo world"))?;

        let head = Pose {
            position: [0.0, 0.0, 0.0],
            orientation: [0.0, 0.0, 0.0, 1.0],
        };
        let ipd = 0.064f32;
        let fov = FovTangents {
            left: -0.55,
            right: 0.55,
            up: 0.55,
            down: -0.55,
        };
        let eye_inputs_sbs = [
            StereoEyeInput {
                pose: Pose {
                    position: [-ipd * 0.5, 0.0, 0.0],
                    orientation: head.orientation,
                },
                fov,
                viewport: [0, 0, eye_w as i32, eye_h as i32],
            },
            StereoEyeInput {
                pose: Pose {
                    position: [ipd * 0.5, 0.0, 0.0],
                    orientation: head.orientation,
                },
                fov,
                viewport: [eye_w as i32, 0, eye_w as i32, eye_h as i32],
            },
        ];
        let mut eye_inputs_mv = eye_inputs_sbs;
        eye_inputs_mv[1].viewport = [0, 0, eye_w as i32, eye_h as i32];

        let stereo_sbs = StereoViews::new(head, eye_inputs_sbs, XR_WORLD_NEAR, 100.0)
            .ok_or("invalid sbs stereo rig")?;
        let stereo_mv = StereoViews::new(head, eye_inputs_mv, XR_WORLD_NEAR, 100.0)
            .ok_or("invalid mv stereo rig")?;
        let xr_views_sbs = eye_inputs_sbs.map(XrEyeView::from_input);
        let xr_views_mv = eye_inputs_mv.map(XrEyeView::from_input);
        let quad = TheatreQuad::anchor(head);

        let mut base_frame = frame(world, None);
        base_frame.clear = [0.0, 0.0, 40.0 / 255.0];
        base_frame.effects = Some(ScreenEffects::identity());
        base_frame.stereo = Some(stereo_sbs.eyes);

        let mut base_frame_mv = base_frame.clone();
        base_frame_mv.stereo = Some(stereo_mv.eyes);

        r.render_xr(
            crate::XrTarget::Framebuffer(&ext_fb, (layer_w, layer_h)),
            &DrawList {
                world: Some(base_frame.clone()),
                ..Default::default()
            },
            Color::BLACK,
            &quad,
            &xr_views_sbs,
            None,
        );
        let px_sbs = read_external(&r, "sbs stereo world")?;
        ensure_near!(
            pixel(&px_sbs, layer_w, eye_w / 2, eye_h / 2),
            [0, 220, 0, 255],
            2,
            "left centre green"
        );
        ensure_near!(
            pixel(&px_sbs, layer_w, eye_w + eye_w / 2, eye_h / 2),
            [0, 220, 0, 255],
            2,
            "right centre green"
        );

        if r.supports_multiview() {
            r.render_xr(
                crate::XrTarget::TextureArray(&mv_tex, (eye_w, eye_h)),
                &DrawList {
                    world: Some(base_frame_mv.clone()),
                    ..Default::default()
                },
                Color::BLACK,
                &quad,
                &xr_views_mv,
                None,
            );
            let px_mv = read_multiview(&r, "mv direct stereo world")?;
            compare_frames(&px_mv, &px_sbs, "mv direct stereo world vs two-pass")?;
        }

        // --- 3. `draw_xr_opaque_ui` with `MenuLens` (`supersample: 2`) stays unblurred ---
        let mut stripe_bytes = vec![0u8; (XR_UI_TARGET_WIDTH * XR_UI_TARGET_HEIGHT * 4) as usize];
        for y in 0..XR_UI_TARGET_HEIGHT {
            for x in 0..XR_UI_TARGET_WIDTH {
                let c = if x % 2 == 0 { 255u8 } else { 0u8 };
                let i = ((y * XR_UI_TARGET_WIDTH + x) * 4) as usize;
                stripe_bytes[i..i + 4].copy_from_slice(&[c, c, c, 255]);
            }
        }
        let stripes = r.create_rgba_texture(XR_UI_TARGET_WIDTH, XR_UI_TARGET_HEIGHT, &stripe_bytes);
        let neutral_lens = r.create_rgba_texture(1, 1, &[127, 127, 0, 255]);
        let make_lens_list = |supersample: u32, resets: u32| DrawList {
            world: None,
            quads: vec![
                Quad::new(Rect::SCREEN, &stripes),
                Quad::new(Rect::new(256.0, 192.0, 512.0, 384.0), &neutral_lens),
            ],
            ramp: None,
            picture: false,
            lens: Some(MenuLens {
                drawn: 1,
                presentation: Presentation {
                    supersample,
                    pps: [0.0, 0.0],
                    frame_time: 0.0,
                    resets,
                },
            }),
        };
        // Zoomed eye: central `8 × 8` texels of `1600 × 1200` map to `32 × 32` px per texel (`256 / 8`).
        let half_span = 0.004 / 1.8;
        let zoom_view = XrEyeView::from_input(StereoEyeInput {
            pose: head,
            fov: FovTangents {
                left: -half_span,
                right: half_span,
                down: -half_span,
                up: half_span,
            },
            viewport: [0, 0, eye_w as i32, eye_h as i32],
        });
        r.render_xr(
            crate::XrTarget::Framebuffer(&ext_fb, (layer_w, layer_h)),
            &make_lens_list(1, 6),
            Color::BLACK,
            &quad,
            &[zoom_view],
            None,
        );
        let lens_ss1_rgba = read_external(&r, "XR MenuLens supersample=1")?;

        r.render_xr(
            crate::XrTarget::Framebuffer(&ext_fb, (layer_w, layer_h)),
            &make_lens_list(2, 7),
            Color::BLACK,
            &quad,
            &[zoom_view],
            None,
        );
        ensure_eq!(
            r.presentation_target(),
            Some(((XR_UI_TARGET_WIDTH, XR_UI_TARGET_HEIGHT), true)),
            "XR MenuLens forces supersample=1 (1600x1200 instead of 2048x1696)"
        );
        let lens_rgba = read_external(&r, "XR MenuLens supersample=2")?;
        ensure!(
            lens_rgba == lens_ss1_rgba,
            "XR MenuLens with supersample=2 matches supersample=1 byte-for-byte (blur == 0)"
        );
        // Note: `postprocess_d` neutral `127/255` shifts lookup by `(127/255 - 0.5) * 0.05 * 1600 = -0.157`
        // texels (`214` vs `40` on 1-texel stripes; `blur = 1.0` at `2048x1696` collapses stripes to mid-grey).
        let first_bright = pixel(&lens_rgba, layer_w, 16, 128)[0] > 128;
        for k in 0..8u32 {
            let p = pixel(&lens_rgba, layer_w, k * 32 + 16, 128);
            if (k % 2 == 0) == first_bright {
                ensure!(
                    p[0] >= 200 && p[1] >= 200 && p[2] >= 200,
                    "XR MenuLens bright stripe {k} stayed unblurred: {p:?}"
                );
            } else {
                ensure!(
                    p[0] <= 50 && p[1] <= 50 && p[2] <= 50,
                    "XR MenuLens dark stripe {k} stayed unblurred: {p:?}"
                );
            }
        }

        // --- 2. Frustum-culled distortion & no `post.distorted` / `blur` latch after `MenuLens` ---
        let distort_map = r.create_rgba_texture(1, 1, &[255, 127, 0, 255]);
        let mut distort_pass = pass(ParticleProgram::Distort, ParticleBlend::Alpha, &white);
        distort_pass.distort = Some(distort_map);

        // Immediately after `MenuLens` (`post.distorted == true`, `effects: None` keeping
        // `post.effects` from `MenuLens`), render stereo world with TWO off-frustum
        // distortion batches (one behind the viewer at `z = -3.0`, one far right at `x = 8..9`):
        let mut f_off_frustum = base_frame.clone();
        f_off_frustum.effects = None;
        f_off_frustum.particles = vec![
            batch(
                distort_pass.clone(),
                ParticleQueue::Distortion,
                1.0,
                sprite(-1.0, 1.0, -1.0, 1.0, -3.0, 0xFFFF_FFFF),
            ),
            batch(
                distort_pass.clone(),
                ParticleQueue::Distortion,
                1.0,
                sprite(8.0, 9.0, -0.5, 0.5, 2.0, 0xFFFF_FFFF),
            ),
        ];
        r.take_frame_stats();
        r.render_xr(
            crate::XrTarget::Framebuffer(&ext_fb, (layer_w, layer_h)),
            &DrawList {
                world: Some(f_off_frustum.clone()),
                ..Default::default()
            },
            Color::BLACK,
            &quad,
            &xr_views_sbs,
            None,
        );
        let stats_off = r.take_frame_stats();
        let rgba_off_frustum = read_external(&r, "off-frustum distortion stereo")?;
        ensure_eq!(
            r.presentation_target(),
            Some(((XR_UI_TARGET_WIDTH, XR_UI_TARGET_HEIGHT), false)),
            "off-frustum campfires + prior MenuLens stay on direct path (used == false, blur == 0)"
        );
        ensure_eq!(
            stats_off.passes,
            1,
            "off-frustum campfires render in 1 direct stereo pass"
        );

        // Now place a distortion sprite IN-FRUSTUM (`z = 1.5` across the green quad's right edge)
        // and capture the sequential two-pass reference (`multiview_enabled == false`):
        let was_mv = r.supports_multiview();
        if was_mv {
            r.set_multiview_enabled(false);
        }
        let mut f_in_frustum = base_frame.clone();
        f_in_frustum.particles = vec![batch(
            distort_pass.clone(),
            ParticleQueue::Distortion,
            1.0,
            sprite(-1.5, 1.5, -1.5, 1.5, 1.5, 0xFFFF_FFFF),
        )];
        r.render_xr(
            crate::XrTarget::Framebuffer(&ext_fb, (layer_w, layer_h)),
            &DrawList {
                world: Some(f_in_frustum.clone()),
                ..Default::default()
            },
            Color::BLACK,
            &quad,
            &xr_views_sbs,
            None,
        );
        ensure_eq!(
            r.presentation_target(),
            Some(((eye_w, eye_h), true)),
            "in-frustum distortion sprite routes through offscreen PostProcess"
        );
        let rgba_in_frustum = read_external(&r, "in-frustum distortion two-pass stereo")?;
        ensure!(
            rgba_in_frustum != rgba_off_frustum,
            "in-frustum distortion sprite faithfully shifts scene pixels"
        );

        // A small distortion sprite (under 15% of an eye: the distortion
        // pass and the presentation split by its scissor box) matches the
        // whole eye through postprocess_d (forced by a zero-alpha sprite
        // over the view) within 1 LSB; a sprite only the left eye sees
        // leaves the right eye drawn straight (4 passes, not 6).
        let small_sprite = sprite(-0.15, 0.15, 0.15, 0.45, 1.5, 0xFFFF_FFFF);
        let mut f_local = base_frame.clone();
        f_local.particles = vec![batch(
            distort_pass.clone(),
            ParticleQueue::Distortion,
            1.0,
            small_sprite.clone(),
        )];
        r.render_xr(
            crate::XrTarget::Framebuffer(&ext_fb, (layer_w, layer_h)),
            &DrawList {
                world: Some(f_local),
                ..Default::default()
            },
            Color::BLACK,
            &quad,
            &xr_views_sbs,
            None,
        );
        let rgba_local_scissored = read_external(&r, "localized scissored distortion")?;
        let mut full_forcing = small_sprite;
        full_forcing.extend(sprite(-2.0, 2.0, -2.0, 2.0, 1.5, 0xFF00_0000));
        let mut f_forced_full = base_frame.clone();
        f_forced_full.particles = vec![batch(
            distort_pass.clone(),
            ParticleQueue::Distortion,
            1.0,
            full_forcing,
        )];
        r.render_xr(
            crate::XrTarget::Framebuffer(&ext_fb, (layer_w, layer_h)),
            &DrawList {
                world: Some(f_forced_full),
                ..Default::default()
            },
            Color::BLACK,
            &quad,
            &xr_views_sbs,
            None,
        );
        let rgba_local_full = read_external(&r, "forced full postprocess_d distortion")?;
        let max_diff = rgba_local_scissored
            .iter()
            .zip(&rgba_local_full)
            .map(|(&a, &b)| a.abs_diff(b))
            .max()
            .unwrap_or(0);
        ensure!(
            max_diff <= 1,
            "scissor-split distortion matches full postprocess_d (max_diff={max_diff})"
        );

        let mut f_left_only = base_frame.clone();
        f_left_only.particles = vec![batch(
            distort_pass.clone(),
            ParticleQueue::Distortion,
            1.0,
            sprite(-1.125, -1.085, -0.2, 0.2, 2.0, 0xFFFF_FFFF),
        )];
        r.take_frame_stats();
        r.render_xr(
            crate::XrTarget::Framebuffer(&ext_fb, (layer_w, layer_h)),
            &DrawList {
                world: Some(f_left_only),
                ..Default::default()
            },
            Color::BLACK,
            &quad,
            &xr_views_sbs,
            None,
        );
        let stats_left_only = r.take_frame_stats();
        let _ = read_external(&r, "left-eye-only distortion stereo")?;
        ensure_eq!(
            stats_left_only.passes,
            4,
            "left-eye-only distortion: 3 offscreen passes for the left eye, 1 straight pass for the right"
        );
        if was_mv {
            r.set_multiview_enabled(true);
        }

        if r.supports_multiview() {
            let mut f_off_mv = f_off_frustum.clone();
            f_off_mv.stereo = Some(stereo_mv.eyes);
            r.take_frame_stats();
            r.render_xr(
                crate::XrTarget::TextureArray(&mv_tex, (eye_w, eye_h)),
                &DrawList {
                    world: Some(f_off_mv),
                    ..Default::default()
                },
                Color::BLACK,
                &quad,
                &xr_views_mv,
                None,
            );
            let stats_mv_off = r.take_frame_stats();
            ensure_eq!(
                r.presentation_target(),
                Some(((eye_w, eye_h), false)),
                "multiview off-frustum campfires take direct path"
            );
            ensure_eq!(stats_mv_off.passes, 1, "multiview off-frustum uses 1 pass");
            let rgba_mv_off = read_multiview(&r, "multiview off-frustum distortion")?;
            compare_frames(
                &rgba_mv_off,
                &rgba_off_frustum,
                "multiview off-frustum direct vs two-pass",
            )?;

            let mut f_in_mv = f_in_frustum.clone();
            f_in_mv.stereo = Some(stereo_mv.eyes);
            r.render_xr(
                crate::XrTarget::TextureArray(&mv_tex, (eye_w, eye_h)),
                &DrawList {
                    world: Some(f_in_mv),
                    ..Default::default()
                },
                Color::BLACK,
                &quad,
                &xr_views_mv,
                None,
            );
            ensure_eq!(
                r.presentation_target(),
                Some(((eye_w, eye_h), true)),
                "multiview in-frustum distortion uses single-sampled offscreen scene + distortion"
            );
            let rgba_mv_in =
                read_multiview(&r, "multiview in-frustum distortion (XRProjectionLayer)")?;
            ensure!(
                rgba_mv_in != rgba_mv_off,
                "multiview in-frustum distortion shifts scene pixels"
            );
            compare_frames(
                &rgba_mv_in,
                &rgba_in_frustum,
                "multiview in-frustum distortion (XRProjectionLayer) vs two-pass",
            )?;

            r.render_xr(
                crate::XrTarget::Framebuffer(&ext_fb, (layer_w, layer_h)),
                &DrawList {
                    world: Some(f_in_frustum),
                    ..Default::default()
                },
                Color::BLACK,
                &quad,
                &xr_views_sbs,
                None,
            );
            let rgba_sbs_mv_in =
                read_external(&r, "multiview in-frustum distortion (XRWebGLLayer)")?;
            compare_frames(
                &rgba_sbs_mv_in,
                &rgba_in_frustum,
                "multiview in-frustum distortion (XRWebGLLayer) vs two-pass",
            )?;
        }

        // --- 4. Cached translucent HUD `xr_screen` + tight 3D HUD sub-quads ---
        let hud_red = r.create_rgba_texture(1, 1, &[240, 48, 32, 255]);
        let hud_amber = r.create_rgba_texture(1, 1, &[255, 200, 40, 160]);
        let hud_cyan = r.create_rgba_texture(1, 1, &[36, 200, 220, 220]);
        let clear_tex = r.create_rgba_texture(1, 1, &[0, 0, 0, 0]);

        let mut invisible_quad = Quad::new(Rect::new(300.0, 300.0, 200.0, 200.0), &hud_red);
        invisible_quad.color = [255, 255, 255, 0];

        // All-invisible (`alpha == 0`) quads skip `xr_screen` AND `XrPass` completely:
        r.take_frame_stats();
        r.render_xr(
            crate::XrTarget::Framebuffer(&ext_fb, (layer_w, layer_h)),
            &DrawList {
                world: Some(base_frame.clone()),
                quads: vec![invisible_quad.clone()],
                ..Default::default()
            },
            Color::BLACK,
            &quad,
            &xr_views_sbs,
            None,
        );
        let stats_inv = r.take_frame_stats();
        ensure_eq!(
            stats_inv.passes,
            1,
            "all-transparent HUD quads skip xr_screen and XrPass (1 direct world pass)"
        );

        // VR-PPD stereo views (`±0.13` tangent over `256 × 256` = `875 × 656` px across the
        // `1.6 m × 1.2 m` `TheatreQuad`, matching headset ~22 px/deg trilinear LOD ~0.87):
        let hud_fov = FovTangents {
            left: -0.13,
            right: 0.13,
            up: 0.13,
            down: -0.13,
        };
        let hud_views_sbs = [
            XrEyeView::from_input(StereoEyeInput {
                pose: eye_inputs_sbs[0].pose,
                fov: hud_fov,
                viewport: eye_inputs_sbs[0].viewport,
            }),
            XrEyeView::from_input(StereoEyeInput {
                pose: eye_inputs_sbs[1].pose,
                fov: hud_fov,
                viewport: eye_inputs_sbs[1].viewport,
            }),
        ];
        let hud_quads = vec![
            Quad::new(Rect::new(388.0, 260.0, 60.0, 48.0), &hud_red),
            Quad::new(Rect::new(496.0, 368.0, 32.0, 32.0), &hud_cyan),
            Quad::new(Rect::new(576.0, 460.0, 60.0, 48.0), &hud_amber),
            invisible_quad,
        ];
        let tight_rects = hud_uv_rects(&hud_quads);
        ensure_eq!(tight_rects.len(), 3, "3 disjoint tight HUD UV sub-quads");

        let hud_list = DrawList {
            world: Some(base_frame.clone()),
            quads: hud_quads.clone(),
            ..Default::default()
        };

        // Frame 1: draws `xr_screen` + calls `generate_mipmap` (`Call::Other` = `generate_mipmap` + `invalidate_depth`).
        r.take_gl_counts();
        r.take_frame_stats();
        r.render_xr(
            crate::XrTarget::Framebuffer(&ext_fb, (layer_w, layer_h)),
            &hud_list,
            Color::BLACK,
            &quad,
            &hud_views_sbs,
            None,
        );
        let stats_f1 = r.take_frame_stats();
        let counts_f1 = r.take_gl_counts();
        ensure_eq!(
            stats_f1.passes,
            3,
            "HUD frame 1 runs xr_screen pass + world pass + XrPass"
        );
        ensure!(
            counts_f1.get(Call::Other) >= 2,
            "HUD frame 1 called generate_mipmap + invalidate_depth: {counts_f1:?}"
        );
        let rgba_hud_f1 = read_external(&r, "HUD frame 1 (tight sub-quads)")?;

        // Frame 2 with identical translucent HUD quads: skips `xr_screen` pass and `generate_mipmap`!
        r.take_gl_counts();
        r.take_frame_stats();
        r.render_xr(
            crate::XrTarget::Framebuffer(&ext_fb, (layer_w, layer_h)),
            &hud_list,
            Color::BLACK,
            &quad,
            &hud_views_sbs,
            None,
        );
        let stats_f2 = r.take_frame_stats();
        let counts_f2 = r.take_gl_counts();
        ensure_eq!(
            stats_f2.passes,
            2,
            "cached HUD frame 2 skips xr_screen pass completely"
        );
        ensure_eq!(
            counts_f2.get(Call::Other),
            1,
            "cached HUD frame 2 makes zero generate_mipmap calls (only 1 invalidate_depth)"
        );
        ensure!(
            stats_f2.total().draws < stats_f1.total().draws,
            "cached HUD frame 2 skips UI quad draws onto xr_screen"
        );
        let rgba_hud_f2 = read_external(&r, "HUD frame 2 (cached)")?;
        ensure!(
            rgba_hud_f2 == rgba_hud_f1,
            "cached HUD frame 2 pixels match frame 1 byte-for-byte"
        );

        // Opaque menu frame overwrites `xr_screen` and invalidates the translucent HUD cache:
        let magenta = r.create_rgba_texture(1, 1, &[255, 0, 255, 255]);
        r.render_xr(
            crate::XrTarget::Framebuffer(&ext_fb, (layer_w, layer_h)),
            &DrawList {
                quads: vec![Quad::new(Rect::SCREEN, &magenta)],
                ..Default::default()
            },
            Color::BLACK,
            &quad,
            &hud_views_sbs,
            None,
        );
        let _ = read_external(&r, "opaque menu overwrite")?;

        // Frame 3 with same `hud_list`: cache must rebuild `xr_screen` + `generate_mipmap`!
        r.take_gl_counts();
        r.take_frame_stats();
        r.render_xr(
            crate::XrTarget::Framebuffer(&ext_fb, (layer_w, layer_h)),
            &hud_list,
            Color::BLACK,
            &quad,
            &hud_views_sbs,
            None,
        );
        let stats_f3 = r.take_frame_stats();
        let counts_f3 = r.take_gl_counts();
        ensure_eq!(
            stats_f3.passes,
            3,
            "HUD frame 3 after opaque menu rebuilds xr_screen"
        );
        ensure_eq!(
            counts_f3.get(Call::Other),
            2,
            "HUD frame 3 after opaque menu calls generate_mipmap again"
        );
        let rgba_hud_f3 = read_external(&r, "HUD frame 3 (rebuilt after menu)")?;
        ensure!(
            rgba_hud_f3 == rgba_hud_f1,
            "rebuilt HUD frame 3 matches frame 1 byte-for-byte without menu magenta bleed"
        );

        // Tight HUD sub-quads vs full `[0..1, 0..1]` `TheatreQuad` pixel-for-pixel equivalence:
        // Prepending a `Rect::SCREEN` quad with a `[0, 0, 0, 0]` texture and `alpha = 1`
        // leaves every texel & mip level of `xr_screen` bit-for-bit identical while expanding
        // `hud_uv_rects` to `[UvRect::FULL]`!
        let mut full_forcing_quad = Quad::new(Rect::SCREEN, &clear_tex);
        full_forcing_quad.color = [255, 255, 255, 1];
        let mut full_quads = vec![full_forcing_quad];
        full_quads.extend(hud_quads);
        ensure_eq!(
            hud_uv_rects(&full_quads),
            vec![UvRect::FULL],
            "full_quads forces full [0..1, 0..1] TheatreQuad"
        );
        r.render_xr(
            crate::XrTarget::Framebuffer(&ext_fb, (layer_w, layer_h)),
            &DrawList {
                world: Some(base_frame),
                quads: full_quads,
                ..Default::default()
            },
            Color::BLACK,
            &quad,
            &hud_views_sbs,
            None,
        );
        let rgba_hud_full = read_external(&r, "HUD full-quad reference")?;
        for y in 0..layer_h {
            for x in 0..layer_w {
                let pt = pixel(&rgba_hud_f1, layer_w, x, y);
                let pf = pixel(&rgba_hud_full, layer_w, x, y);
                ensure_near!(
                    pt,
                    pf,
                    1,
                    "tight HUD sub-quads vs full TheatreQuad mismatch at ({x}, {y})"
                );
            }
        }

        Ok(format!(
            "multiview={} subquads={} cached_passes={}->{}",
            r.supports_multiview(),
            tight_rects.len(),
            stats_f1.passes,
            stats_f2.passes
        ))
    })();

    cleanup(&r);
    check_result
}

/// Verifies that `Destination::Canvas` and `Destination::Hidden` present directly
/// without allocating `frame_target` or calling `blitFramebuffer`, matching
/// `capture_scaled_with_overlay` across:
/// 1. `size == dst_size` + `supersample: 2` (`PostProcess` active) + asymmetric
///    UI/video quads + asymmetric `CanvasOverlay` (1 canvas pass, 3 `Owner::Targets`
///    textures, `Destination::Hidden` warm-up also keeping 3 textures).
/// 2. `size == dst_size` + `supersample: 1` and identity effects (`!through`,
///    exercising `offscreen_frame` + `world_framebuffer` depth onto a `depth: false`
///    canvas) + UI quad + `CanvasOverlay`, then releasing `offscreen_frame` and
///    `world_depth` on returning to `supersample: 2`.
/// 3. `size == dst_size` UI-only (`0` `Owner::Targets` bytes, `1` pass) and
///    `MenuLens` (`PostProcess` distortion + post-lens cursor quad + `CanvasOverlay`).
/// 4. `size != dst_size` letterboxed + `console_lift_px > 0` + non-identity
///    `GammaRamp` + `CanvasOverlay`, verifying upward lift, ramped letterbox bars,
///    unramped right-side-up overlay, and releasing `offscreen_frame` when
///    returning to native canvas size.
pub async fn canvas_destination_presents_world_lens_ramp_lift_and_overlay_without_blit(
    make: Make<'_>,
) -> Outcome {
    use super::{capture_scaled_with_overlay, ensure_near};
    use crate::gl::{Consts as C, Owner};
    use crate::{
        CanvasOverlay, Color, Destination, MenuLens, OverlayDisc, OverlayGlyph, OverlayPrimitive,
        OverlayRoundedBox, OverlaySprite, Quad, Rect,
    };
    use volya_engine_formats::video::{Chroma, Frame as VideoFrame, Plane as VideoPlane};

    let resize_canvas = |r: &Renderer, w: u32, h: u32| -> Result<(), Problem> {
        let raw = r.gl().context();
        let canvas = js_sys::Reflect::get(raw.as_ref(), &"canvas".into())
            .map_err(|e| Problem::Fail(format!("gl.canvas: {e:?}")))?;
        js_sys::Reflect::set(&canvas, &"width".into(), &w.into())
            .map_err(|e| Problem::Fail(format!("canvas.width: {e:?}")))?;
        js_sys::Reflect::set(&canvas, &"height".into(), &h.into())
            .map_err(|e| Problem::Fail(format!("canvas.height: {e:?}")))?;
        Ok(())
    };

    let read_canvas_top_down =
        |r: &Renderer, w: u32, h: u32, what: &str| -> Result<Vec<u8>, Problem> {
            let raw = r.gl().context();
            let err = raw.get_error();
            if err != C::NO_ERROR {
                return Err(Problem::Fail(format!("{what}: WebGL error 0x{err:x}")));
            }
            raw.bind_framebuffer(C::READ_FRAMEBUFFER, None);
            let row_bytes = (w * 4) as usize;
            let mut bottom_up = vec![0u8; row_bytes * h as usize];
            raw.read_pixels_with_opt_u8_array(
                0,
                0,
                w as i32,
                h as i32,
                C::RGBA,
                C::UNSIGNED_BYTE,
                Some(&mut bottom_up),
            )
            .map_err(|e| Problem::Fail(format!("{what}: readPixels: {e:?}")))?;
            r.gl().reset_state();
            let mut top_down = Vec::with_capacity(bottom_up.len());
            for y in (0..h as usize).rev() {
                top_down.extend_from_slice(&bottom_up[y * row_bytes..(y + 1) * row_bytes]);
            }
            Ok(top_down)
        };

    let compare_images = |actual: &[u8],
                          expected: &[u8],
                          w: u32,
                          h: u32,
                          tol: u8,
                          what: &str|
     -> Result<(), Problem> {
        ensure_eq!(actual.len(), expected.len(), "{what}: byte length");
        for y in 0..h {
            for x in 0..w {
                let pa = pixel(actual, w, x, y);
                let pe = pixel(expected, w, x, y);
                ensure_near!(pa, pe, tol, "{what} mismatch at ({x}, {y})");
            }
        }
        Ok(())
    };

    // Canvas height 100 (`100 % 3 == 1 != 0`) catches any top-down vs bottom-up
    // `gl_FragCoord.y % 3` scanline mismatch on `OverlayGlyph`.
    let dst = (128u32, 100u32);
    let r_init = make();
    resize_canvas(&r_init, dst.0, dst.1)?;
    drop(r_init);

    let run_checks = async {
        // 1. World (`supersample: 2` -> `through == true`) + asymmetric UI quad +
        //    Y'CbCr video quad + asymmetric `CanvasOverlay` at `size == dst_size`:
        let mut r = make();
        let white = r.owning(Owner::Images, || r.create_rgba_texture(1, 1, &[255; 4]));

        // Build asymmetric 3D world in left half (`x < 0`):
        // - Upper-left (`x in [-1, 0], y in [0, 1]`): farther red quad (`z = 1.5`)
        //   occluded by nearer green quad (`z = 0.8`), plus a back-facing magenta
        //   triangle (`z = 0.5`) that front-face culling must discard.
        // - Lower-left (`x in [-1, 0], y in [-1, 0]`): blue quad (`z = 1.0`).
        let push_quad = |out: &mut Vec<u8>,
                         indices: &mut Vec<u16>,
                         x0: f32,
                         x1: f32,
                         y0: f32,
                         y1: f32,
                         z: f32,
                         d3d_color: [u8; 4],
                         ccw_culled: bool| {
            let base = (out.len() / 32) as u16;
            let mut rest = [0u8; 8];
            rest[..4].copy_from_slice(&d3d_color);
            for p in [[x0, y0, z], [x0, y1, z], [x1, y1, z], [x1, y0, z]] {
                out.extend(vertex(p, 0, 0, rest));
            }
            if ccw_culled {
                indices.extend([base, base + 2, base + 1, base, base + 3, base + 2]);
            } else {
                indices.extend([base, base + 1, base + 2, base, base + 2, base + 3]);
            }
        };
        let mut vdata = Vec::new();
        let mut idata = Vec::new();
        push_quad(
            &mut vdata,
            &mut idata,
            -1.5,
            0.0,
            0.0,
            1.5,
            1.5,
            [0, 0, 0x7F, 0xFF],
            false,
        );
        push_quad(
            &mut vdata,
            &mut idata,
            -0.8,
            0.0,
            0.0,
            0.8,
            0.8,
            [0, 0x7F, 0, 0xFF],
            false,
        );
        push_quad(
            &mut vdata,
            &mut idata,
            -0.5,
            0.0,
            0.0,
            0.5,
            0.5,
            [0x7F, 0, 0x7F, 0xFF],
            true,
        );
        push_quad(
            &mut vdata,
            &mut idata,
            -1.0,
            0.0,
            -1.0,
            0.0,
            1.0,
            [0x7F, 0, 0, 0xFF],
            false,
        );

        let g = LevelGeom {
            header: None,
            vertex_buffers: vec![VertexBuffer {
                elements: Layout::VertexLit.elements(),
                layout: Some(Layout::VertexLit),
                stride: 32,
                vertex_count: (vdata.len() / 32) as u32,
                data: vdata,
            }],
            index_buffers: vec![idata.clone()],
            progressive_meshes: Vec::new(),
        };
        let surfaces = [surface(Program::VertexLit, Some(white))];
        let world_draw = WorldDraw {
            index_count: idata.len() as u32,
            ..draw(0, None)
        };
        let world = r
            .create_world(&g, &surfaces, &[world_draw], None)
            .map_err(fail("canvas world"))?;

        // 4-quadrant UI texture (TL=RED, TR=GREEN, BL=BLUE, BR=WHITE) in top-right:
        let quad_tex = r.owning(Owner::Images, || {
            let mut px = Vec::with_capacity(4 * 4 * 4);
            for y in 0..4u32 {
                for x in 0..4u32 {
                    let c = match (x >= 2, y >= 2) {
                        (false, false) => [255, 0, 0, 255],
                        (true, false) => [0, 255, 0, 255],
                        (false, true) => [0, 0, 255, 255],
                        (true, true) => [255, 255, 255, 255],
                    };
                    px.extend_from_slice(&c);
                }
            }
            r.create_rgba_texture(4, 4, &px)
        });

        // Asymmetric Y'CbCr video texture:
        let mut video = r.create_video_texture(4, 4);
        let luma_bytes = [
            220u8, 220, 220, 220, 220, 220, 220, 220, 40, 40, 40, 40, 40, 40, 40, 40,
        ];
        let cb_bytes = [40u8, 40, 200, 200];
        let cr_bytes = [200u8, 200, 40, 40];
        let vframe = VideoFrame {
            number: 0,
            coded: [
                VideoPlane {
                    data: &luma_bytes,
                    stride: 4,
                    width: 4,
                    height: 4,
                },
                VideoPlane {
                    data: &cb_bytes,
                    stride: 2,
                    width: 2,
                    height: 2,
                },
                VideoPlane {
                    data: &cr_bytes,
                    stride: 2,
                    width: 2,
                    height: 2,
                },
            ],
            chroma: Chroma::Yuv420,
            width: 4,
            height: 4,
            pic_x: 0,
            pic_y: 0,
        };
        r.update_video(&mut video, &vframe);
        let mut video_quad = Quad::new(Rect::new(560.0, 280.0, 192.0, 128.0), video.texture());
        video_quad.source = video.frame_rect();

        let ui_quad = Quad::new(Rect::new(560.0, 32.0, 384.0, 224.0), &quad_tex);

        let make_overlay = |r: &Renderer, lift: f32| -> CanvasOverlay {
            let frame_tex = r.owning(Owner::Images, || {
                r.create_rgba_texture(
                    2,
                    2,
                    &[
                        90, 110, 140, 220, 150, 160, 175, 220, 150, 160, 175, 220, 90, 110, 140,
                        220,
                    ],
                )
            });
            let mut atlas_px = vec![0u8; 16 * 16 * 4];
            for y in 2..6usize {
                for x in 2..6usize {
                    let i = (y * 16 + x) * 4;
                    atlas_px[i..i + 4].copy_from_slice(&[255, 255, 255, 255]);
                }
                for x in 10..14usize {
                    let c = match (x >= 12, y >= 4) {
                        (false, false) => [255, 0, 0, 255],
                        (true, false) => [0, 255, 0, 255],
                        (false, true) => [0, 0, 255, 255],
                        (true, true) => [255, 255, 255, 255],
                    };
                    let i = (y * 16 + x) * 4;
                    atlas_px[i..i + 4].copy_from_slice(&c);
                }
            }
            let atlas_tex = r.owning(Owner::Images, || r.create_rgba_texture(16, 16, &atlas_px));
            CanvasOverlay {
                console_lift_px: lift,
                zoom: None,
                frame: Some(frame_tex),
                atlas: Some(atlas_tex),
                primitives: vec![
                    OverlayPrimitive::Disc(OverlayDisc {
                        centre: [106.0, 82.0],
                        radius: 14.0,
                        backing: [12.0 / 255.0, 16.0 / 255.0, 22.0 / 255.0, 0.5],
                        frame_texel_px: 2.0,
                        frame_opacity: 0.8,
                        disc_alpha: 1.0,
                        active_fill: [0.0; 4],
                        rim_width: 2.5,
                        rim_color: [1.0, 1.0, 1.0, 1.0],
                        opacity: 1.0,
                    }),
                    OverlayPrimitive::ScanlinedGlyph(OverlayGlyph {
                        rect: [92.0, 50.0, 24.0, 15.0],
                        source: [3.0, 3.0, 2.0, 2.0],
                        color: [36.0 / 255.0, 178.0 / 255.0, 162.0 / 255.0, 1.0],
                        opacity: 1.0,
                    }),
                    OverlayPrimitive::RoundedBox(OverlayRoundedBox {
                        rect: [58.0, 70.0, 24.0, 24.0],
                        corner_radius: 4.0,
                        border_width: 2.0,
                        fill_color: [30.0 / 255.0, 34.0 / 255.0, 40.0 / 255.0, 0.9],
                        border_color: [1.0, 1.0, 1.0, 1.0],
                        opacity: 1.0,
                    }),
                    OverlayPrimitive::Sprite(OverlaySprite {
                        corners: [[62.0, 90.0], [62.0, 74.0], [78.0, 74.0], [78.0, 90.0]],
                        source: [10.0, 2.0, 4.0, 4.0],
                        color: [1.0, 1.0, 1.0, 1.0],
                        opacity: 1.0,
                    }),
                ],
            }
        };

        let overlay = make_overlay(&r, 0.0);
        let mut wf_ss2 = frame(world.clone(), None);
        wf_ss2.clear = [16.0 / 255.0, 32.0 / 255.0, 48.0 / 255.0];
        wf_ss2.effects = Some(ScreenEffects::identity());
        wf_ss2.presentation = Presentation {
            supersample: 2,
            pps: [0.0, 0.0],
            frame_time: 0.0,
            resets: 1,
        };
        let list_ss2 = DrawList {
            world: Some(wf_ss2.clone()),
            quads: vec![ui_quad.clone(), video_quad.clone()],
            ramp: None,
            picture: false,
            lens: None,
        };

        r.render(&Destination::Hidden(dst), &list_ss2, Color::BLACK);
        ensure_eq!(
            r.gpu_live_of(Owner::Targets).textures,
            3,
            "Destination::Hidden warm-up allocates only 3 PostProcess textures"
        );

        r.take_frame_stats();
        r.render_scaled_with_overlay(
            &Destination::Canvas(dst),
            &list_ss2,
            Color::BLACK,
            dst,
            Some(&overlay),
        );
        let stats_ss2 = r.take_frame_stats();
        ensure_eq!(
            r.gpu_live_of(Owner::Targets).textures,
            3,
            "direct Destination::Canvas supersampled world allocates zero frame/offscreen targets"
        );
        ensure_eq!(
            stats_ss2.passes,
            2,
            "supersampled world + UI + video + overlay uses 2 passes (scene + canvas)"
        );
        let actual_ss2 = read_canvas_top_down(&r, dst.0, dst.1, "canvas supersampled world")?;
        ensure!(
            pixel(&actual_ss2, dst.0, 20, 24)[1] > 240
                && pixel(&actual_ss2, dst.0, 20, 24)[0] < 5
                && pixel(&actual_ss2, dst.0, 20, 24)[2] < 5,
            "upper-left world is nearer green: {:?}",
            pixel(&actual_ss2, dst.0, 20, 24)
        );
        ensure!(
            pixel(&actual_ss2, dst.0, 20, 76)[2] > 240 && pixel(&actual_ss2, dst.0, 20, 76)[1] < 5,
            "lower-left world is blue: {:?}",
            pixel(&actual_ss2, dst.0, 20, 76)
        );
        ensure_near!(
            pixel(&actual_ss2, dst.0, 80, 12),
            [255, 0, 0, 255],
            2,
            "UI quad top-left is RED"
        );
        ensure_near!(
            pixel(&actual_ss2, dst.0, 110, 26),
            [255, 255, 255, 255],
            2,
            "UI quad bottom-right is WHITE"
        );

        let expected_ss2 =
            capture_scaled_with_overlay(&mut r, &list_ss2, Color::BLACK, dst, dst, Some(&overlay))
                .await?;
        compare_images(
            &actual_ss2,
            &expected_ss2,
            dst.0,
            dst.1,
            1,
            "canvas supersampled world + UI + video + overlay",
        )?;

        // 2. World (`supersample: 1`, identity effects -> `!through`):
        let mut wf_ss1 = wf_ss2.clone();
        wf_ss1.presentation = Presentation {
            supersample: 1,
            pps: [0.0, 0.0],
            frame_time: 0.0,
            resets: 2,
        };
        let list_ss1 = DrawList {
            world: Some(wf_ss1),
            quads: vec![ui_quad.clone()],
            ramp: None,
            picture: false,
            lens: None,
        };
        r.render_scaled_with_overlay(
            &Destination::Canvas(dst),
            &list_ss1,
            Color::BLACK,
            dst,
            Some(&overlay),
        );
        ensure_eq!(
            r.presentation_target(),
            Some(((128, 128), false)),
            "supersample 1 identity world bypasses PostProcess"
        );
        ensure_eq!(
            r.gpu_live_of(Owner::Targets).textures,
            5,
            "!through world allocates offscreen_frame + depth without frame_target"
        );
        let actual_ss1 = read_canvas_top_down(&r, dst.0, dst.1, "canvas !through world")?;
        ensure!(
            pixel(&actual_ss1, dst.0, 20, 24)[1] > 240 && pixel(&actual_ss1, dst.0, 20, 24)[0] < 5,
            "!through world depth test kept green over red: {:?}",
            pixel(&actual_ss1, dst.0, 20, 24)
        );
        let expected_ss1 =
            capture_scaled_with_overlay(&mut r, &list_ss1, Color::BLACK, dst, dst, Some(&overlay))
                .await?;
        compare_images(
            &actual_ss1,
            &expected_ss1,
            dst.0,
            dst.1,
            1,
            "canvas !through world + UI + overlay",
        )?;

        let mut list_ss2_back = list_ss2.clone();
        list_ss2_back.world.as_mut().unwrap().presentation.resets = 3;
        r.render_scaled_with_overlay(
            &Destination::Canvas(dst),
            &list_ss2_back,
            Color::BLACK,
            dst,
            Some(&overlay),
        );
        ensure_eq!(
            r.gpu_live_of(Owner::Targets).textures,
            3,
            "returning to supersample 2 releases offscreen_frame and world_depth"
        );
        drop(r);

        // 3. Fresh renderer: UI-only (`0` `Owner::Targets` bytes, `1` pass!) and `MenuLens`:
        let mut r_ui = make();
        let quad_tex_ui = r_ui.owning(Owner::Images, || {
            let mut px = Vec::with_capacity(4 * 4 * 4);
            for y in 0..4u32 {
                for x in 0..4u32 {
                    let c = match (x >= 2, y >= 2) {
                        (false, false) => [255, 0, 0, 255],
                        (true, false) => [0, 255, 0, 255],
                        (false, true) => [0, 0, 255, 255],
                        (true, true) => [255, 255, 255, 255],
                    };
                    px.extend_from_slice(&c);
                }
            }
            r_ui.create_rgba_texture(4, 4, &px)
        });
        let overlay_ui = make_overlay(&r_ui, 0.0);
        let clear_ui = Color {
            r: 20.0 / 255.0,
            g: 40.0 / 255.0,
            b: 70.0 / 255.0,
            a: 1.0,
        };
        let ui_only_list = DrawList {
            world: None,
            quads: vec![Quad::new(Rect::new(64.0, 48.0, 512.0, 384.0), &quad_tex_ui)],
            ramp: None,
            picture: false,
            lens: None,
        };
        r_ui.take_frame_stats();
        r_ui.render(&Destination::Canvas(dst), &ui_only_list, clear_ui);
        let stats_render_ui = r_ui.take_frame_stats();
        ensure_eq!(
            r_ui.gpu_live_of(Owner::Targets).texture_bytes,
            0,
            "Renderer::render UI-only allocates 0 Owner::Targets bytes"
        );
        ensure_eq!(
            stats_render_ui.passes,
            1,
            "Renderer::render UI-only uses 1 pass"
        );
        let actual_render_ui = read_canvas_top_down(&r_ui, dst.0, dst.1, "Renderer::render UI")?;
        let expected_render_ui =
            capture_scaled_with_overlay(&mut r_ui, &ui_only_list, clear_ui, dst, dst, None).await?;
        compare_images(
            &actual_render_ui,
            &expected_render_ui,
            dst.0,
            dst.1,
            1,
            "Renderer::render UI-only",
        )?;

        r_ui.take_frame_stats();
        r_ui.render_scaled_with_overlay(
            &Destination::Canvas(dst),
            &ui_only_list,
            clear_ui,
            dst,
            Some(&overlay_ui),
        );
        let stats_ui_ov = r_ui.take_frame_stats();
        ensure_eq!(
            r_ui.gpu_live_of(Owner::Targets).texture_bytes,
            0,
            "UI-only + CanvasOverlay allocates 0 Owner::Targets bytes"
        );
        ensure_eq!(stats_ui_ov.passes, 1, "UI-only + CanvasOverlay uses 1 pass");
        let actual_ui_ov = read_canvas_top_down(&r_ui, dst.0, dst.1, "canvas UI + overlay")?;
        let expected_ui_ov = capture_scaled_with_overlay(
            &mut r_ui,
            &ui_only_list,
            clear_ui,
            dst,
            dst,
            Some(&overlay_ui),
        )
        .await?;
        compare_images(
            &actual_ui_ov,
            &expected_ui_ov,
            dst.0,
            dst.1,
            1,
            "canvas UI-only + overlay",
        )?;

        // `MenuLens` (`drawn: 1`): quad 0 = background, quad 1 = lens map, quad 2 = post-lens cursor:
        let lens_map = r_ui.owning(Owner::Images, || {
            r_ui.create_rgba_texture(1, 1, &[255, 40, 0, 255])
        });
        let lens_list = DrawList {
            world: None,
            quads: vec![
                Quad::new(Rect::SCREEN, &quad_tex_ui),
                Quad::new(Rect::new(256.0, 192.0, 512.0, 384.0), &lens_map),
                Quad::new(Rect::new(720.0, 80.0, 192.0, 160.0), &quad_tex_ui),
            ],
            ramp: None,
            picture: false,
            lens: Some(MenuLens {
                drawn: 1,
                presentation: Presentation {
                    supersample: 2,
                    pps: [0.0, 0.0],
                    frame_time: 0.0,
                    resets: 1,
                },
            }),
        };
        r_ui.take_frame_stats();
        r_ui.render_scaled_with_overlay(
            &Destination::Canvas(dst),
            &lens_list,
            Color::BLACK,
            dst,
            Some(&overlay_ui),
        );
        let stats_lens = r_ui.take_frame_stats();
        ensure_eq!(
            r_ui.gpu_live_of(Owner::Targets).textures,
            3,
            "MenuLens + CanvasOverlay allocates only 3 PostProcess textures"
        );
        ensure_eq!(
            stats_lens.passes,
            3,
            "MenuLens + CanvasOverlay uses 3 passes (scene, distortion, canvas)"
        );
        let actual_lens = read_canvas_top_down(&r_ui, dst.0, dst.1, "canvas MenuLens")?;
        let expected_lens = capture_scaled_with_overlay(
            &mut r_ui,
            &lens_list,
            Color::BLACK,
            dst,
            dst,
            Some(&overlay_ui),
        )
        .await?;
        compare_images(
            &actual_lens,
            &expected_lens,
            dst.0,
            dst.1,
            1,
            "canvas MenuLens + cursor + overlay",
        )?;

        // 4. Letterboxed `size != dst_size` (`64 × 48` in `128 × 100`) +
        //    `console_lift_px = 10.0` + non-identity `GammaRamp` + `CanvasOverlay`:
        let ramp_table: [u16; 256] =
            std::array::from_fn(|i| (257 * i as u32 + 8192).min(65535) as u16);
        let lifted_overlay = make_overlay(&r_ui, 10.0);
        let ramped_list = DrawList {
            world: None,
            quads: vec![Quad::new(Rect::SCREEN, &quad_tex_ui)],
            ramp: Some(ramp_table),
            picture: false,
            lens: None,
        };
        let sub_size = (64u32, 48u32);
        r_ui.render_scaled_with_overlay(
            &Destination::Canvas(dst),
            &ramped_list,
            Color::BLACK,
            sub_size,
            Some(&lifted_overlay),
        );
        let actual_ramped =
            read_canvas_top_down(&r_ui, dst.0, dst.1, "canvas letterbox + lift + ramp")?;
        ensure_eq!(
            pixel(&actual_ramped, dst.0, 10, 95),
            [32, 32, 32, 255],
            "bottom lifted bar is mapped through gamma ramp entry(0)"
        );
        ensure_near!(
            pixel(&actual_ramped, dst.0, 20, 10),
            [255, 32, 32, 255],
            2,
            "lifted top-left quadrant is ramped RED"
        );
        ensure_near!(
            pixel(&actual_ramped, dst.0, 20, 75),
            [32, 32, 255, 255],
            2,
            "lifted bottom-left quadrant is ramped BLUE"
        );
        let expected_ramped = capture_scaled_with_overlay(
            &mut r_ui,
            &ramped_list,
            Color::BLACK,
            sub_size,
            dst,
            Some(&lifted_overlay),
        )
        .await?;
        compare_images(
            &actual_ramped,
            &expected_ramped,
            dst.0,
            dst.1,
            1,
            "canvas letterboxed + lifted + ramped + overlay",
        )?;

        let unramped_list = DrawList {
            ramp: None,
            ..ramped_list
        };
        r_ui.render_scaled_with_overlay(
            &Destination::Canvas(dst),
            &unramped_list,
            Color::BLACK,
            sub_size,
            Some(&lifted_overlay),
        );
        let actual_unramped =
            read_canvas_top_down(&r_ui, dst.0, dst.1, "canvas letterbox + lift unramped")?;
        ensure_eq!(
            pixel(&actual_unramped, dst.0, 10, 95),
            [0, 0, 0, 255],
            "unramped bottom lifted bar is opaque black"
        );
        let expected_unramped = capture_scaled_with_overlay(
            &mut r_ui,
            &unramped_list,
            Color::BLACK,
            sub_size,
            dst,
            Some(&lifted_overlay),
        )
        .await?;
        compare_images(
            &actual_unramped,
            &expected_unramped,
            dst.0,
            dst.1,
            1,
            "canvas letterboxed + lifted unramped + overlay",
        )?;
        drop(r_ui);

        // Switching back to native `dst` UI-only drops `offscreen_frame`:
        let mut r_clean = make();
        r_clean.render_scaled_with_overlay(
            &Destination::Canvas(dst),
            &unramped_list,
            Color::BLACK,
            sub_size,
            Some(&lifted_overlay),
        );
        ensure_eq!(
            r_clean.gpu_live_of(Owner::Targets).textures,
            1,
            "letterboxed UI-only allocates 1 offscreen_frame texture"
        );
        r_clean.render_scaled_with_overlay(
            &Destination::Canvas(dst),
            &ui_only_list,
            clear_ui,
            dst,
            Some(&overlay_ui),
        );
        ensure_eq!(
            r_clean.gpu_live_of(Owner::Targets).textures,
            0,
            "switching back to native dst UI-only drops offscreen_frame"
        );

        Ok(String::from(
            "world+ui+video+overlay, !through, lens, and lifted+ramped letterbox matched",
        ))
    }
    .await;

    let r_restore = make();
    let _ = resize_canvas(&r_restore, 4, 4);
    run_checks
}

/// #1339: particle sprites upload 4 vertices (96 bytes) per quad drawn through
/// the static 32-bit quad index buffer (including past 16,384 sprites / 65,536
/// vertices), non-sorted queues (`Early`, `Late`, `Glow`) group batches by
/// first-seen pass state, and `Strict` / `Distortion` coalesce consecutive
/// same-pass runs while preserving exact back-to-front draw order across
/// visible static draws.
pub async fn particles_batch_by_pass_coalesce_runs_and_upload_indexed_quads(
    make: Make<'_>,
) -> Outcome {
    use crate::stats::Part;
    use crate::world::Blend;

    let mut r = make();
    let white = r.create_rgba_texture(1, 1, &[255; 4]);
    let tint = r.create_rgba_texture(1, 1, &[128, 255, 128, 255]);
    let world = black_world(&mut r)?;

    // 1. Interleaved Early + Late + Glow batches: 5 Early (2 passes) + 2 Late (1 pass) + 2 Glow (1 pass)
    //    = 9 sprites (864 B) coalesced into 2 + 1 + 1 = 4 draws.
    let mut f = frame(world.clone(), None);
    let glow_pass = ParticlePass {
        program: ParticleProgram::Glow,
        blend: ParticleBlend::AlphaAdd,
        depth_write: false,
        clamp: true,
        base: Some(white.clone()),
        distort: None,
    };
    f.particles = vec![
        batch(
            pass(ParticleProgram::Set, ParticleBlend::Off, &white),
            ParticleQueue::Early,
            1.0,
            sprite(-0.45, -0.25, -0.25, 0.25, 0.5, 0xFFFF_0000),
        ),
        batch(
            pass(ParticleProgram::Set, ParticleBlend::Off, &tint),
            ParticleQueue::Early,
            1.0,
            sprite(-0.20, 0.0, -0.25, 0.25, 0.5, 0xFFFF_FFFF),
        ),
        batch(
            pass(ParticleProgram::Set, ParticleBlend::Off, &white),
            ParticleQueue::Early,
            1.0,
            sprite(0.05, 0.25, -0.25, 0.25, 0.5, 0xFF00_00FF),
        ),
        batch(
            pass(ParticleProgram::Set, ParticleBlend::Off, &tint),
            ParticleQueue::Early,
            1.0,
            sprite(0.30, 0.45, -0.25, 0.25, 0.5, 0xFFFF_FFFF),
        ),
        batch(
            pass(ParticleProgram::Set, ParticleBlend::Off, &white),
            ParticleQueue::Early,
            1.0,
            sprite(-0.45, -0.25, 0.30, 0.45, 0.5, 0xFF00_FF00),
        ),
        batch(
            pass(ParticleProgram::Blended, ParticleBlend::Add, &white),
            ParticleQueue::Late,
            1.0,
            sprite(-0.45, -0.25, -0.25, 0.25, 0.5, 0xFF00_4000),
        ),
        batch(
            pass(ParticleProgram::Blended, ParticleBlend::Add, &white),
            ParticleQueue::Late,
            1.0,
            sprite(0.05, 0.25, -0.25, 0.25, 0.5, 0xFF40_0000),
        ),
        ParticleBatch {
            pass: glow_pass.clone(),
            queue: ParticleQueue::Glow,
            cull: ParticleCull::CounterClockwise,
            key: 0.0,
            vertices: sprite(-0.20, 0.0, -0.25, 0.25, 0.5, 0x8040_0040),
        },
        ParticleBatch {
            pass: glow_pass,
            queue: ParticleQueue::Glow,
            cull: ParticleCull::CounterClockwise,
            key: 0.0,
            vertices: sprite(0.30, 0.45, -0.25, 0.25, 0.5, 0x8000_4040),
        },
    ];
    r.take_frame_stats();
    let img = pixels(&mut r, f, 64).await?;
    let p_stats = r.take_frame_stats().part(Part::Particles);
    ensure_eq!(
        r.last_particle_upload(),
        (9, 9 * 96),
        "9 sprites upload 864B (96B/sprite)"
    );
    ensure_eq!(
        p_stats.draws,
        4,
        "5 Early + 2 Late + 2 Glow coalesce into 4 draws"
    );
    ensure_eq!(
        p_stats.buffers,
        2,
        "VAO bound once for Early and once across Late+Glow"
    );
    expect_near(
        pixel(&img, 64, 10, 32),
        [255, 64, 0],
        "Early red + Late green",
    )?;
    expect_near(
        pixel(&img, 64, 42, 32),
        [64, 0, 255],
        "Early blue + Late red",
    )?;

    // 2. Strict coalescing with visible vs hidden strict-sorted static draws:
    //    Static draw 0 at sphere (0, 0, 1.0) -> distance² = 1.0 (blue, alpha 0.5).
    //    Static draw 1 at sphere (0, 0, 0.7) -> distance² = 0.49, hidden (radius 0).
    let blue_half = r.create_rgba_texture(1, 1, &[0, 0, 255, 128]);
    let mut strict_surf = surface(Program::SelfLight, Some(blue_half));
    strict_surf.blend = Blend::Alpha;
    strict_surf.depth_write = false;
    strict_surf.strict = true;
    let g = geom(Layout::VertexLit, 0, 0, [0; 8]);
    let mut d0 = draw(0, None);
    d0.sphere = [0.0, 0.0, 1.0, 4.0];
    let mut d1 = draw(0, None);
    d1.sphere = [0.0, 0.0, 0.7, 4.0];
    let strict_world = r
        .create_world(&g, &[strict_surf], &[d0, d1], None)
        .map_err(fail("strict world"))?;

    let strict_particles = vec![
        // Nearer (`key = 0.3`): half green
        batch(
            pass(ParticleProgram::Blended, ParticleBlend::Alpha, &white),
            ParticleQueue::Strict,
            0.3,
            sprite(-0.5, 0.5, -0.5, 0.5, 0.4, 0x8000_FF00),
        ),
        // Middle (`key = 0.8`, behind hidden d1 `0.49`, in front of visible d0 `1.0`): half green
        batch(
            pass(ParticleProgram::Blended, ParticleBlend::Alpha, &white),
            ParticleQueue::Strict,
            0.8,
            sprite(-0.5, 0.5, -0.5, 0.5, 0.6, 0x8000_FF00),
        ),
        // Far (`key = 1.5`, behind visible d0 `1.0`): opaque red
        batch(
            pass(ParticleProgram::Blended, ParticleBlend::Alpha, &white),
            ParticleQueue::Strict,
            1.5,
            sprite(-0.5, 0.5, -0.5, 0.5, 0.9, 0xFFFF_0000),
        ),
    ];
    let mut sf = frame(strict_world.clone(), None);
    // Keep d0 (`distance² = 1.0`) in the camera pass and hide d1 (`distance² = 0.49`):
    sf.drawn = Some(Arc::new(vec![true, false]));
    sf.particles = strict_particles.clone();
    r.take_frame_stats();
    let s_img = pixels(&mut r, sf, 64).await?;
    let s_stats = r.take_frame_stats().part(Part::Particles);
    ensure_eq!(
        s_stats.draws,
        2,
        "visible static draw splits key 1.5 from keys 0.8+0.3 while hidden d1 does not"
    );
    // Order: red (255,0,0) -> blue@0.5 (128,0,128) -> green@0.5 (64,128,64) -> green@0.5 (32,192,32).
    expect_near(
        pixel(&s_img, 64, 32, 32),
        [32, 192, 32],
        "strict static interleaved between far and coalesced near particles",
    )?;

    // Hide d0 too: all 3 Strict particle batches coalesce into 1 single draw!
    let mut sf_hidden = frame(strict_world, None);
    sf_hidden.drawn = Some(Arc::new(vec![false, false]));
    sf_hidden.particles = strict_particles;
    r.take_frame_stats();
    let sh_img = pixels(&mut r, sf_hidden, 64).await?;
    let sh_stats = r.take_frame_stats().part(Part::Particles);
    ensure_eq!(
        sh_stats.draws,
        1,
        "all 3 Strict batches coalesce into 1 draw when static draws are hidden"
    );
    // Order: red (255,0,0) -> green@0.5 (128,128,0) -> green@0.5 (64,192,0).
    expect_near(
        pixel(&sh_img, 64, 32, 32),
        [64, 192, 0],
        "coalesced Strict draw order",
    )?;

    // 3. Wide 32-bit quad index buffer past 16,384 sprites (> 65,535 vertices):
    r.reserve_particles(16_500);
    ensure!(
        r.particle_buffer_size() >= 16_500 * 96,
        "reserved >= 16,500 * 96B"
    );
    let mut many = Vec::with_capacity(16_500 * 4);
    let off_left = sprite(-9.0, -8.0, -0.5, 0.5, 0.5, 0xFFFF_0000);
    for _ in 0..16_499 {
        many.extend_from_slice(&off_left);
    }
    many.extend(sprite(-0.5, 0.5, -0.5, 0.5, 0.5, 0xFF00_FF80));
    let mut wf = frame(world, None);
    wf.particles = vec![batch(
        pass(ParticleProgram::Set, ParticleBlend::Off, &white),
        ParticleQueue::Early,
        1.0,
        many,
    )];
    let w_img = pixels(&mut r, wf, 32).await?;
    ensure_eq!(r.last_particle_upload(), (16_500, 16_500 * 96));
    ensure_eq!(
        at(&w_img, 32, 16, 16),
        [0, 255, 128],
        "quad 16,499 (vertices 65,996..65,999) renders via 32-bit quad indices"
    );
    Ok(String::new())
}

/// Shared tree visuals and repeated object models sharing `(surface, array, range)`
/// collapse into 1 instanced draw call each while preserving per-instance
/// transforms and lighting records, and non-contiguous owned static draws
/// (including `drawn`-culled gaps and progressive detail windows) coalesce via
/// `WEBGL_multi_draw` (#1296).
pub async fn world_batches_instanced_trees_models_and_multidraw_owned(make: Make<'_>) -> Outcome {
    use crate::stats::{Part, StaticCall};

    let mut r = make();
    let white = r.create_rgba_texture(1, 1, &[255; 4]);

    // 1. Three shared `Program::Tree` instances + three `Program::Model` instances
    // placed in horizontal bands (`y` in `[-0.9..-0.4]`, `[-0.2..0.2]`, `[0.4..0.9]`):
    let tree_tri = [[-2.0f32, -0.18, 0.0], [-2.0, 0.18, 0.0], [4.0, -0.18, 0.0]];
    let mut tree_vb = Vec::new();
    for p in tree_tri {
        tree_vb.extend(vertex(p, 0, 0, i16s(&[0, 0, 0, 0])));
    }
    let tree_geom = LevelGeom {
        header: None,
        vertex_buffers: vec![VertexBuffer {
            elements: Layout::Tree.elements(),
            layout: Some(Layout::Tree),
            stride: 32,
            vertex_count: 3,
            data: tree_vb,
        }],
        index_buffers: vec![vec![0, 1, 2]],
        progressive_meshes: Vec::new(),
    };

    let q = |v: f32| (v * 32767.0 / 12.0).round() as i16;
    let model_tri = [[0.05f32, -0.18], [0.05, 0.18], [4.0, -0.18]];
    let model_objs = ObjectGeometry {
        vertices: model_tri
            .iter()
            .flat_map(|&[x, y]| model_vertex([q(x), q(y), 0], UP, [0, 0]))
            .collect(),
        indices: vec![0, 1, 2],
        windows: Vec::new(),
    };

    let surfaces = [
        surface(Program::Tree, Some(white.clone())),
        surface(Program::Model, Some(white.clone())),
    ];
    let tree_at = |y: f32, bias_rgb: [f32; 3]| {
        let mut transform = IDENTITY;
        transform[3] = [-0.5, y, 1.0, 1.0];
        // TREE_FACTOR = 0.75, fs_vert multiplies by 2 -> 1.5 * bias_rgb.
        WorldDraw {
            surface: 0,
            transform,
            sphere: [0.0, y, 1.0, 10.0],
            tree: Some(TreeLight {
                scale: [0.0; 5],
                bias: [bias_rgb[0], bias_rgb[1], bias_rgb[2], 0.0, 0.0],
            }),
            ..draw(0, None)
        }
    };
    let model_at = |y: f32, hemi_w: f32| {
        let mut transform = IDENTITY;
        transform[3] = [0.0, y, 1.0, 1.0];
        WorldDraw {
            surface: 1,
            transform,
            sphere: [0.5, y, 1.0, 10.0],
            object: Some([0.0, 0.0, 0.0, hemi_w]),
            ..object_draw(1, [0.0; 4])
        }
    };

    let inst_draws = [
        tree_at(0.6, [0.5, 0.0, 0.0]),
        tree_at(0.0, [0.0, 0.5, 0.0]),
        tree_at(-0.6, [0.0, 0.0, 0.5]),
        model_at(0.6, 0.25),
        model_at(0.0, 0.5),
        model_at(-0.6, 0.75),
    ];
    let inst_world = r
        .create_world_with(&tree_geom, &model_objs, &surfaces, &inst_draws, None)
        .map_err(fail("instanced world"))?;
    let mut f = frame(inst_world, None);
    f.light.hemi = [1.0, 0.5, 0.0];
    r.take_frame_stats();
    r.take_static_calls();
    let img = pixels(&mut r, f, 64).await?;
    let early_stats = r.take_frame_stats().part(Part::WorldEarly);
    let static_calls = r.take_static_calls();
    ensure_eq!(
        early_stats.draws,
        2,
        "3 trees + 3 models collapse into 2 instanced draws: {static_calls:?}"
    );
    ensure_eq!(
        r.world_calls_emitted(),
        [0, 1, 1, 0, 0],
        "1 Shared tree batch + 1 Object model batch"
    );
    ensure!(
        static_calls
            .rows
            .contains(&("vs_tree", StaticCall::Shared, 1, 3)),
        "vs_tree batched 3 draws into 1 call: {static_calls:?}"
    );
    ensure!(
        static_calls
            .rows
            .contains(&("vs_model", StaticCall::Object, 1, 3)),
        "vs_model batched 3 draws into 1 call: {static_calls:?}"
    );
    // Left half (`x = 12`) shows the 3 trees (`y = 0.6` -> top row ~13, `0.0` -> 32, `-0.6` -> 51):
    // 2 * 0.75 * 0.5 * 255 = 191.
    expect_near(pixel(&img, 64, 12, 13), [191, 0, 0], "top tree (red)")?;
    expect_near(pixel(&img, 64, 12, 32), [0, 191, 0], "mid tree (green)")?;
    expect_near(pixel(&img, 64, 12, 51), [0, 0, 191], "bottom tree (blue)")?;
    // Right half (`x = 48`) shows the 3 models (`n = UP => (n.y*0.5+0.5)=1.0`, `2 * hemi_w * [1, 0.5, 0]`):
    expect_near(pixel(&img, 64, 48, 13), [128, 64, 0], "top model")?;
    expect_near(pixel(&img, 64, 48, 32), [255, 128, 0], "mid model")?;
    expect_near(pixel(&img, 64, 48, 51), [255, 191, 0], "bottom model")?;

    // 2. Non-contiguous owned level draws (draw 1 hidden between draws 0 and 2,
    // plus progressive owned draw 3 with `windows: [0, 2]`):
    let mut owned_vb = Vec::new();
    let band = |y0: f32, y1: f32, col: [u8; 4]| {
        let mut rest = [0u8; 8];
        rest[..4].copy_from_slice(&col);
        [[-1.0f32, y0, 1.0], [-1.0, y1, 1.0], [3.0, y0, 1.0]]
            .into_iter()
            .flat_map(move |p| vertex(p, 0, 0, rest))
    };
    owned_vb.extend(band(0.45, 0.95, [0, 0, 0x7F, 0xFF])); // draw 0 (top, red)
    owned_vb.extend(band(-0.15, 0.35, [0, 0x7F, 0, 0xFF])); // draw 1 (mid, green — hidden!)
    owned_vb.extend(band(-0.75, -0.25, [0x7F, 0, 0, 0xFF])); // draw 2 (low, blue)
    // Draw 3: progressive owned draw at bottom (`y` in `[-1.0..-0.8]`), 2 windows (cyan near, yellow far)
    owned_vb.extend(band(-1.0, -0.8, [0x7F, 0x7F, 0, 0xFF])); // window 0 (cyan)
    owned_vb.extend(band(-1.0, -0.8, [0, 0x7F, 0x7F, 0xFF])); // window 1 (yellow)

    let owned_geom = LevelGeom {
        header: None,
        vertex_buffers: vec![VertexBuffer {
            elements: Layout::VertexLit.elements(),
            layout: Some(Layout::VertexLit),
            stride: 32,
            vertex_count: 15,
            data: owned_vb,
        }],
        index_buffers: vec![(0..15u16).collect()],
        progressive_meshes: Vec::new(),
    };
    let prog_objs = ObjectGeometry {
        windows: vec![
            crate::world::DetailWindow::new(0, 1),
            crate::world::DetailWindow::new(3, 1),
        ],
        ..ObjectGeometry::default()
    };
    let v_surfaces = [surface(Program::VertexLit, Some(white))];
    let owned_draws = [
        WorldDraw {
            first_index: 0,
            index_count: 3,
            ..draw(0, None)
        },
        WorldDraw {
            first_index: 3,
            index_count: 3,
            ..draw(0, None)
        },
        WorldDraw {
            first_index: 6,
            index_count: 3,
            ..draw(0, None)
        },
        WorldDraw {
            first_index: 9,
            index_count: 6,
            sphere: [0.0, -0.9, 1.0, 100.0],
            windows: [0, 2],
            ..draw(0, None)
        },
    ];
    let owned_world = r
        .create_world_from(
            &mut owned_geom.source(),
            &prog_objs,
            &v_surfaces,
            &owned_draws,
            None,
        )
        .map_err(fail("owned world"))?;
    let mut of = frame(owned_world, None);
    of.drawn = Some(Arc::new(vec![true, false, true, true]));
    r.take_frame_stats();
    let o_img = pixels(&mut r, of, 64).await?;
    let o_stats = r.take_frame_stats().part(Part::WorldEarly);
    if r.gl().has_multi_draw() {
        ensure_eq!(
            o_stats.draws,
            1,
            "WEBGL_multi_draw coalesces split exclusive runs + progressive owned draw into 1 call"
        );
    }
    expect_near(pixel(&o_img, 64, 8, 8), [0xFE, 0, 0], "owned draw 0 shown")?;
    expect_near(
        pixel(&o_img, 64, 8, 28),
        [0, 0, 0],
        "owned draw 1 hidden by camera pass",
    )?;
    expect_near(
        pixel(&o_img, 64, 8, 46),
        [0, 0, 0xFE],
        "owned draw 2 shown after gap",
    )?;
    expect_near(
        pixel(&o_img, 64, 8, 62),
        [0, 0xFE, 0xFE],
        "progressive owned draw 3 window 0 shown",
    )?;
    Ok(String::new())
}
