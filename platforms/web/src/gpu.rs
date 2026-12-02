// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! Rendering on the page's `<canvas>` (docs/architecture/rendering.md),
//! through WebGL 2. `main.js` reports the canvas's CSS size and
//! `devicePixelRatio` ([`resize`]) and calls [`frame`] once per animation
//! frame. Without WebGL 2 the engine runs on without graphics and [`status`]
//! says why.

mod device;

use std::cell::{Cell, RefCell};
use std::sync::Arc;

use serde::Serialize;
use serde_json::json;
use volya_engine::core::diagnostics::Value;
use volya_engine::core::vfs::read_ahead::ReadAhead;
use volya_engine::formats::pe::Rgba;
use volya_engine::formats::ui::Resolution;
use volya_engine::level::LevelWorld;
use volya_engine::present::Presenter;
use volya_engine::render::{Color, DrawList, Quad, Rect, Renderer, VideoTexture, XrTarget};
use volya_engine_formats::dds::{Dds, Format};
use volya_engine_formats::video::TheoraVideo;
use wasm_bindgen::JsValue;
use web_sys::HtmlCanvasElement;

/// What shows where nothing is drawn.
const CLEAR: Color = Color::BLACK;
/// Most video frames decoded in one animation frame when playback lags.
const MAX_CATCH_UP: u64 = 4;
/// Largest capture side, in pixels.
const MAX_CAPTURE: u32 = 4096;

struct Gpu {
    device: device::Device,
    /// `None` once released at the game's exit ([`release`]), until it is
    /// made again ([`Gpu::renderer`]).
    renderer: Option<Renderer>,
    /// How BC textures reach the GPU, as the renderer was first made.
    textures: &'static str,
    /// What `debug_draw` shows when the game does not run.
    list: DrawList,
    video: Option<Playing>,
    /// The game's textures and videos.
    presenter: Presenter,
    /// HUD touch-controls textures (`Owner::Images`), built lazily while a game
    /// or synthetic touch overlay runs and dropped on [`release`] / [`clear_touch_art`].
    touch_art: Option<volya_engine::touch_art::TouchArt>,
    /// Previous overlay draw state when no game runs, so non-game canvas tests
    /// redraw when touch controls change.
    last_overlay_draw: Option<volya_engine::touch_controls::TouchOverlayDraw>,
    /// Whether the canvas shows something other than the current state.
    dirty: bool,
    /// WebGL 2's renderer: `UNMASKED_RENDERER_WEBGL` where the browser
    /// exposes `WEBGL_debug_renderer_info`, else `RENDERER`.
    renderer_name: String,
}

/// A video playing into a texture, looping.
struct Playing {
    /// Decodes from `source`, topped up from the game tree before each
    /// frame (only a window of the file is in memory).
    video: TheoraVideo<ReadAhead>,
    source: ReadAhead,
    texture: VideoTexture,
    fps: f64,
    /// Animation time of frame 0, set on the first animation frame.
    start: Option<f64>,
    /// Frames shown since `start`.
    shown: u64,
}

thread_local! {
    /// Whether the detail objects are drawn (`debug_render`).
    static DETAILS_DRAWN: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };

    static GPU: RefCell<Option<Gpu>> = const { RefCell::new(None) };
    /// Why there is no GPU, once initialisation failed.
    static UNAVAILABLE: RefCell<Option<String>> = const { RefCell::new(None) };
    /// Milliseconds from a frame's submission until the browser reported
    /// the GPU done with it, for frames reported since the last frame.
    static DONE_MS: RefCell<Vec<f64>> = const { RefCell::new(Vec::new()) };
    /// The latest samples' submitted-to-done times while the diagnostic
    /// log is on, milliseconds, for `level_stats`.
    static RECENT: RefCell<std::collections::VecDeque<f64>> = Default::default();
    /// The size the game last drew at and the canvas's, for the diagnostic
    /// log.
    static DRAWN: std::cell::Cell<Option<(Resolution, Resolution)>> =
        const { std::cell::Cell::new(None) };
    /// The draw calls and state changes of the last frame drawn (#387).
    static LAST_STATS: std::cell::Cell<volya_engine::render::stats::FrameStats> =
        std::cell::Cell::new(Default::default());
    /// Stationary `1.6 m × 1.2 m` world-space UI quad anchored for the current XR session.
    static XR_QUAD: Cell<Option<volya_engine::render::xr::TheatreQuad>> =
        const { Cell::new(None) };
    /// Whether `XR_QUAD` is currently locked for an open `cursor_shown` screen.
    static XR_CURSOR_ANCHORED: Cell<bool> = const { Cell::new(false) };
    /// Stereo XR world oversample factor in `[1.0, 2.0]` (`xr_set_render_scale`).
    static XR_OVERSAMPLE: Cell<f32> = const { Cell::new(1.0) };
    /// Whether single-pass multiview is allowed when the WebGL 2 context exposes it (`debug_render`).
    static MULTIVIEW_ENABLED: Cell<bool> = const { Cell::new(true) };
    /// The XR framebuffer, eye viewports, oversample, and multiview mode last
    /// logged as `"xr video mode"`.
    static XR_DRAWN: Cell<Option<XrDrawn>> = const { Cell::new(None) };
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct XrDrawn {
    layer: (u32, u32),
    left_eye: (u32, u32),
    right_eye: (u32, u32),
    oversample_bits: u32,
    multiview: &'static str,
}

fn error(e: impl std::fmt::Display) -> JsValue {
    JsValue::from_str(&e.to_string())
}

/// Records a lost WebGL context as the engine's end: the WebGL
/// specification fires `webglcontextlost` at the canvas (documented).
fn watch_context_loss(canvas: &HtmlCanvasElement) {
    use wasm_bindgen::JsCast;
    use wasm_bindgen::closure::Closure;
    let lost = Closure::<dyn FnMut()>::new(|| {
        let message = "webgl2: the WebGL context was lost";
        crate::diagnostics::end(1, "device_lost", message, &[]);
    });
    let _ =
        canvas.add_event_listener_with_callback("webglcontextlost", lost.as_ref().unchecked_ref());
    // For the canvas's lifetime, the engine's.
    lost.forget();
}

fn has_webxr() -> bool {
    js_sys::Reflect::get(&js_sys::global(), &"navigator".into())
        .ok()
        .filter(|nav| !nav.is_null() && !nav.is_undefined())
        .and_then(|nav| js_sys::Reflect::get(&nav, &"xr".into()).ok())
        .is_some_and(|xr| !xr.is_null() && !xr.is_undefined())
}

fn webgl_context_options(xr_compatible: bool) -> js_sys::Object {
    let options = js_sys::Object::new();
    for (key, value) in [
        ("alpha", false),
        ("antialias", false),
        ("depth", false),
        ("stencil", false),
    ] {
        let _ = js_sys::Reflect::set(&options, &key.into(), &value.into());
    }
    if xr_compatible {
        let _ = js_sys::Reflect::set(&options, &"xrCompatible".into(), &true.into());
    }
    options
}

fn configure_webgl_context(
    raw: Result<Option<js_sys::Object>, JsValue>,
    record_provoking: bool,
) -> Option<web_sys::WebGl2RenderingContext> {
    use wasm_bindgen::JsCast;
    let Ok(Some(gl)) = raw else {
        return None;
    };
    let gl: JsValue = gl.into();
    // The first vertex provoking (WebGL's default is the last): otherwise ANGLE's Metal backend rewrites the
    // indices of every draw whose program has a flat varying, world.wgsl's
    // among them, into a buffer of each draw's own (`requiresIndexRewrite`,
    // `getProvokingVertexConversionBuffer`; documented, WebKit's ANGLE), all
    // held until the submission finishes: the iPhone was killed at 2.5 GB
    // drawing the whole level at once, and lived without its static draws
    // (#443). The flat varyings are per draw, so the picture is the same.
    let call = |target: &JsValue, name: &str, args: &js_sys::Array| {
        js_sys::Reflect::get(target, &name.into())
            .ok()
            .and_then(|f| f.dyn_into::<js_sys::Function>().ok())
            .and_then(|f| f.apply(target, args).ok())
    };
    let first = call(
        &gl,
        "getExtension",
        &js_sys::Array::of1(&"WEBGL_provoking_vertex".into()),
    )
    .filter(|ext| !ext.is_null() && !ext.is_undefined())
    .and_then(|ext| {
        // FIRST_VERTEX_CONVENTION_WEBGL (WEBGL_provoking_vertex).
        call(
            &ext,
            "provokingVertexWEBGL",
            &js_sys::Array::of1(&0x8E4D.into()),
        )
    })
    .is_some();
    if record_provoking {
        PROVOKING_FIRST.set(first);
    }
    gl.dyn_into().ok()
}

/// Makes the canvas's WebGL 2 context opaque (`alpha: false`: WebGL's
/// default `alpha: true` makes the browser composite the canvas as a
/// translucent layer over the page backdrop, #1292; `XRWebGLLayer` sets its
/// own `alpha` independently, WebXR §9.2) and without antialiasing or a
/// depth or stencil buffer: the renderer draws into textures of its own and
/// blits its frame into the default framebuffer, whose depth buffer (a
/// canvas-size renderbuffer by default, Depth32Float on Metal: 15 MB at
/// 2868 × 1320) nothing reads (#443).
fn make_webgl_context(canvas: &HtmlCanvasElement) -> Option<web_sys::WebGl2RenderingContext> {
    let options = webgl_context_options(has_webxr());
    configure_webgl_context(
        canvas.get_context_with_context_options("webgl2", &options),
        true,
    )
}

#[cfg(feature = "test-ops")]
fn make_offscreen_webgl_context(
    canvas: &web_sys::OffscreenCanvas,
) -> Option<web_sys::WebGl2RenderingContext> {
    let options = webgl_context_options(false);
    configure_webgl_context(
        canvas.get_context_with_context_options("webgl2", &options),
        false,
    )
}

/// The `<canvas id="view">`'s WebGL 2 context, for `XRWebGLLayer` (`xr.js`).
pub fn webgl_context() -> Option<web_sys::WebGl2RenderingContext> {
    GPU.with(|g| {
        g.borrow()
            .as_ref()
            .map(|gpu| gpu.device.gl().context().clone())
    })
}

/// Whether the WebGL 2 context supports single-pass stereo multiview
/// (`OCULUS_multiview` or `OVR_multiview2`) and multiview is enabled.
pub fn xr_supports_multiview() -> bool {
    if !MULTIVIEW_ENABLED.get() {
        return false;
    }
    GPU.with(|g| {
        g.borrow().as_ref().is_some_and(|gpu| {
            gpu.renderer.as_ref().map_or_else(
                || gpu.device.gl().multiview().is_some(),
                |r| r.multiview_mode().is_some(),
            )
        })
    })
}

/// Resets the XR UI quad anchor on entering or leaving VR, and marks the
/// canvas dirty when returning to flat presentation.
pub fn set_xr_active(on: bool) {
    XR_QUAD.set(None);
    XR_CURSOR_ANCHORED.set(false);
    XR_DRAWN.set(None);
    if !on {
        let _ = with_gpu(|gpu| {
            gpu.dirty = true;
            Ok(())
        });
    }
}

/// Re-anchors the XR UI quad on the next XR frame (`XRReferenceSpace` `reset`).
pub fn xr_reanchor() {
    XR_QUAD.set(None);
    XR_CURSOR_ANCHORED.set(false);
}

/// Sets the stereo XR world oversample factor (`[1.0, 2.0]`; values `< 1.0` or
/// non-finite clamp/fall back to `1.0`) on the live [`Renderer`] and remembers
/// it across [`release`] / [`restore`].
pub fn set_xr_oversample(scale: f32) {
    let clamped = if scale.is_finite() {
        scale.clamp(1.0, 2.0)
    } else {
        1.0
    };
    XR_OVERSAMPLE.set(clamped);
    let _ = with_gpu(|gpu| {
        if let Some(renderer) = &mut gpu.renderer {
            renderer.set_xr_oversample(clamped);
        }
        Ok(())
    });
}

/// Updates the `1.6 m × 1.2 m` XR UI quad anchor from `viewer`:
/// - anchors on first frame or after [`xr_reanchor`];
/// - re-anchors and locks whenever `cursor_shown` transitions `false → true`
///   (e.g. opening Inventory, PDA, Pause menu, or Title menu after turning the head);
/// - follows `viewer`'s horizontal yaw while `!cursor_shown` over a live 3D world (`follow_hud`).
pub fn xr_sync_anchor(
    viewer: volya_engine::render::xr::Pose,
    cursor_shown: bool,
    follow_hud: bool,
) {
    let was_cursor = XR_CURSOR_ANCHORED.get();
    if XR_QUAD.get().is_none() || (cursor_shown && !was_cursor) || (!cursor_shown && follow_hud) {
        XR_QUAD.set(Some(volya_engine::render::xr::TheatreQuad::anchor(viewer)));
    }
    XR_CURSOR_ANCHORED.set(cursor_shown);
}

/// Intersects `ray_pose` (`targetRaySpace` in engine coordinates) with the
/// anchored XR theatre quad.
pub fn xr_ray_hit(
    ray_pose: volya_engine::render::xr::Pose,
) -> Option<volya_engine::render::xr::QuadHit> {
    let quad = XR_QUAD.get()?;
    let ray = volya_engine::render::xr::ControllerRay::from_pose(ray_pose);
    volya_engine::render::xr::ray_intersect_quad(ray.origin, ray.direction, &quad)
}

/// Sets up WebGL 2 on `canvas`; on failure records why and returns
/// normally.
pub async fn init(canvas: HtmlCanvasElement) {
    match connect(canvas).await {
        Ok(gpu) => GPU.with(|g| *g.borrow_mut() = Some(gpu)),
        Err(reason) => UNAVAILABLE.with(|u| *u.borrow_mut() = Some(reason)),
    }
}

async fn connect(canvas: HtmlCanvasElement) -> Result<Gpu, String> {
    watch_context_loss(&canvas);
    let context = make_webgl_context(&canvas);
    let (device, mut renderer, renderer_name) = device::Device::connect(canvas, context).await?;
    renderer.set_xr_oversample(XR_OVERSAMPLE.get());
    renderer.set_multiview_enabled(MULTIVIEW_ENABLED.get());
    Ok(Gpu {
        device,
        textures: renderer.texture_path().name(),
        renderer: Some(renderer),
        list: DrawList::default(),
        video: None,
        presenter: Presenter::new(),
        touch_art: None,
        last_overlay_draw: None,
        dirty: true,
        renderer_name,
    })
}

#[derive(Serialize)]
pub struct Status {
    /// `ready`, `unavailable` (see `message`) or `starting`.
    state: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    message: Option<String>,
    /// WebGL 2's renderer string.
    #[serde(skip_serializing_if = "Option::is_none")]
    renderer: Option<String>,
    /// How BC textures reach the GPU: `bc`, `etc2` (transcoded) or `rgba8`
    /// (decoded).
    #[serde(skip_serializing_if = "Option::is_none")]
    textures: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    format: Option<String>,
    /// Canvas size in pixels.
    #[serde(skip_serializing_if = "Option::is_none")]
    size: Option<[u32; 2]>,
}

/// The `debug_lose_device` op (tests): destroys the GPU device, as a lost
/// one; drawing stops for the rest of the run.
#[cfg(feature = "test-ops")]
pub fn lose_device() -> Result<(), JsValue> {
    GPU.with(|g| {
        let g = g.borrow();
        let gpu = g.as_ref().ok_or_else(|| error("no GPU"))?;
        gpu.device.lose().map_err(error)
    })
}

pub fn status() -> Status {
    let ready = GPU.with(|g| {
        g.borrow().as_ref().map(|gpu| Status {
            state: "ready",
            message: None,
            textures: Some(
                (gpu.renderer.as_ref()).map_or(gpu.textures, |r| r.texture_path().name()),
            ),
            renderer: Some(gpu.renderer_name.clone()),
            format: Some(gpu.device.format_name()),
            size: Some(gpu.device.size().into()),
        })
    });
    ready.unwrap_or_else(|| {
        let message = UNAVAILABLE.with(|u| u.borrow().clone());
        Status {
            state: if message.is_some() {
                "unavailable"
            } else {
                "starting"
            },
            message,
            textures: None,
            renderer: None,
            format: None,
            size: None,
        }
    })
}

/// Uploads about `budget` more bytes of `level`'s world before it shows
/// ([`Presenter::prepare_world`]); whether all of it is.
pub fn prepare_world(level: &Arc<LevelWorld>, budget: u64) -> Result<bool, JsValue> {
    with_gpu(|gpu| {
        let (_, renderer, presenter) = gpu.parts();
        crate::game::with_trees(|tree, _| presenter.prepare_world(renderer, tree, level, budget))?
            .map_err(error)
    })
}

/// Frees what was prepared for an abandoned load
/// ([`Presenter::abandon_prepared`]).
pub fn abandon_prepared() {
    let _ = with_gpu(|gpu| {
        if let Some(renderer) = &gpu.renderer {
            gpu.presenter.abandon_prepared(renderer);
        }
        Ok(())
    });
}

/// Releases every GPU resource the game drew with: the renderer's (its
/// programs, targets and prepared textures), the presenter's (the level's,
/// the menus' images, the videos'), the debug draw's and the samplers; as
/// the game's graphics device is destroyed at its exit, before the
/// shutdown's counts (docs/behavior/console-diagnostics.md 2.5). The
/// context stays: the renderer is made again when a game is launched
/// ([`restore`]).
pub fn release() {
    XR_DRAWN.set(None);
    GPU.with(|g| {
        if let Ok(mut g) = g.try_borrow_mut()
            && let Some(gpu) = g.as_mut()
        {
            gpu.video = None;
            gpu.list = DrawList::default();
            gpu.presenter = Presenter::new();
            gpu.touch_art = None;
            gpu.last_overlay_draw = None;
            gpu.renderer = None;
            let gl = gpu.device.gl();
            gl.forget_samplers();
            // A deleted program still in use lives until another is used
            // (WebGL 2 specification, 5.14.9).
            gl.context().use_program(None);
            gl.reset_state();
            gpu.dirty = false;
        }
    });
}

/// Drops cached [`volya_engine::touch_art::TouchArt`] textures when a game stops.
pub fn clear_touch_art() {
    GPU.with(|g| {
        if let Ok(mut g) = g.try_borrow_mut()
            && let Some(gpu) = g.as_mut()
        {
            gpu.touch_art = None;
            gpu.last_overlay_draw = None;
            gpu.dirty = true;
        }
    });
}

/// Reports the loaded [`volya_engine::touch_art::TouchArt`] state (`touch_controls_state` op).
#[cfg(feature = "test-ops")]
pub fn touch_art_info() -> serde_json::Value {
    GPU.with(|g| {
        let mut g = g.borrow_mut();
        let Some(gpu) = g.as_mut() else {
            return json!({ "art": "none", "art_missing": [] });
        };
        if crate::engine::is_running() && crate::engine::level_controls().is_some() {
            gpu.ensure_touch_art(true, false);
        }
        let kind = match &gpu.touch_art {
            Some(a) if a.is_game_art() => "game",
            Some(_) => "approximate",
            None => "none",
        };
        let missing = gpu
            .touch_art
            .as_ref()
            .map(|a| a.missing().to_vec())
            .unwrap_or_default();
        let palette = gpu.touch_art.as_ref().map(|a| {
            let p = a.palette();
            json!({ "teal": p.teal, "grey": p.grey })
        });
        json!({
            "art": kind,
            "art_missing": missing,
            "art_palette": palette,
        })
    })
}

/// Makes the renderer again after [`release`], for a game launched.
pub fn restore() {
    DRAWN.set(None);
    XR_DRAWN.set(None);
    let _ = with_gpu(|gpu| {
        gpu.renderer();
        Ok(())
    });
}

/// The level's first frames marked in the diagnostic log (#443).
const LOGGED_LEVEL_FRAMES: u32 = 10;

thread_local! {
    /// The level's frames drawn since its warm-up, up to
    /// [`LOGGED_LEVEL_FRAMES`] (that many before any warm-up).
    static LEVEL_FRAMES: Cell<u32> = const { Cell::new(LOGGED_LEVEL_FRAMES) };
    /// Whether WebGL 2 draws with the first vertex provoking
    /// ([`make_webgl_context`]), for the diagnostic log (#443).
    static PROVOKING_FIRST: Cell<bool> = const { Cell::new(false) };
    /// When a frame's submitted-to-done time was last sampled
    /// (`crate::now()`, ms).
    static DONE_SAMPLED: Cell<f64> = const { Cell::new(f64::NEG_INFINITY) };
}

/// The latest samples whose GPU times `level_stats` averages.
const RECENT_SAMPLES: usize = 2;

/// How often a frame's submitted-to-done time is sampled, ms (#669: the
/// fence is a synchronous message to WebKit's GPU process).
const DONE_SAMPLE_MS: f64 = 1000.0;

/// The longest [`submitted_work_done`] waits, milliseconds.
const WORK_DONE_TIMEOUT_MS: f64 = 30_000.0;

/// Resolves once the browser reports the GPU done with all work submitted
/// so far (fences, checked by polling the device each task turn), or after
/// [`WORK_DONE_TIMEOUT_MS`]; at once without graphics.
pub async fn submitted_work_done() -> Result<(), JsValue> {
    use std::sync::atomic::{AtomicBool, Ordering};
    let done = Arc::new(AtomicBool::new(false));
    let set = done.clone();
    let asked = GPU.with(|g| {
        g.borrow().as_ref().map(|gpu| {
            gpu.device
                .on_done(move || set.store(true, Ordering::Release))
        })
    });
    if asked.is_none() {
        return Ok(());
    }
    // A lost device may never report: given up on after a while (our
    // choice), the loading going on.
    let start = crate::now();
    while !done.load(Ordering::Acquire) && crate::now() - start < WORK_DONE_TIMEOUT_MS {
        crate::opfs::sleep(2).await?;
        GPU.with(|g| {
            if let Some(gpu) = g.borrow().as_ref() {
                gpu.device.poll();
            }
        });
    }
    Ok(())
}

/// Draws the level's start view into a frame of its own, never shown,
/// while its loading waits ([`crate::engine::level_to_prepare_scene`]): the
/// world is made from what was uploaded, and the browser and the GPU do
/// their first-draw work (programs, each draw call's first use) under the
/// loading image (#355, #376). Whole, in one submission (#448). Whether
/// there was a view to draw.
pub fn warm_up() -> Result<bool, JsValue> {
    with_gpu(|gpu| {
        let max = gpu.device.max_texture_size();
        let Some(mode) = crate::engine::render_size() else {
            return Ok(false);
        };
        let size = Resolution::new(mode.width.clamp(1, max), mode.height.clamp(1, max));
        let Some(scene) = crate::engine::level_to_prepare_scene(size) else {
            return Ok(false);
        };
        // Kept through the loading screen's frames until the level shows.
        let level = scene.world.as_ref().map(|w| w.world.clone());
        let (device, renderer, presenter) = gpu.parts();
        presenter.hold_world(level);
        let mode = [
            ("width", Value::Number(f64::from(size.width))),
            ("height", Value::Number(f64::from(size.height))),
            ("provoking_first", Value::Bool(PROVOKING_FIRST.get())),
        ];
        // The world is made here (its buffers, records and programs).
        crate::diagnostics::gpu_step("gpu.world_make", Some(renderer), &mode);
        let list = tracing::info_span!("render.scene").in_scope(|| {
            crate::game::with_trees(|tree, _| presenter.draw_list(renderer, tree, &scene, 0))
        })?;
        for e in presenter.take_errors() {
            web_sys::console::error_1(&format!("drawing: {e}").into());
        }
        crate::diagnostics::gpu_step("gpu.warm_up_draw", Some(renderer), &[]);
        tracing::info_span!("render.encode").in_scope(|| {
            device.render_hidden(renderer, &list, CLEAR, (size.width, size.height));
        });
        let emitted = renderer.world_calls_emitted();
        let kinds: Vec<(&str, Value)> = volya_engine::render::world::CALL_KINDS
            .iter()
            .zip(emitted)
            .map(|(&k, n)| (k, Value::Number(f64::from(n))))
            .collect();
        crate::diagnostics::gpu_step("gpu.warm_up_submitted", None, &kinds);
        LEVEL_FRAMES.set(0);
        Ok(true)
    })
}

/// Runs `f` with the renderer, `None` without graphics or once released
/// ([`release`]).
pub fn with_renderer<T>(f: impl FnOnce(&Renderer) -> T) -> Option<T> {
    GPU.with(|g| {
        g.borrow()
            .as_ref()
            .and_then(|gpu| gpu.renderer.as_ref())
            .map(f)
    })
}

fn with_gpu<T>(f: impl FnOnce(&mut Gpu) -> Result<T, JsValue>) -> Result<T, JsValue> {
    GPU.with(|g| match g.borrow_mut().as_mut() {
        Some(gpu) => f(gpu),
        None => {
            let reason = UNAVAILABLE.with(|u| u.borrow().clone());
            Err(error(format!(
                "graphics unavailable: {}",
                reason.as_deref().unwrap_or("starting")
            )))
        }
    })
}

/// Sizes the canvas to `width` × `height` CSS pixels at `dpr` device pixels
/// per CSS pixel.
pub fn resize(width: f64, height: f64, dpr: f64) {
    let _ = with_gpu(|gpu| {
        let max = gpu.device.max_texture_size();
        let pixels = |css: f64| ((css * dpr).round() as u32).clamp(1, max);
        let (width, height) = (pixels(width), pixels(height));
        if (width, height) != gpu.device.size() {
            gpu.device.resize(width, height);
            gpu.dirty = true;
        }
        Ok(())
    });
}

/// The canvas size in pixels, `None` without graphics.
pub fn resolution() -> Option<Resolution> {
    GPU.with(|g| {
        g.borrow().as_ref().map(|gpu| {
            let (width, height) = gpu.device.size();
            Resolution::new(width, height)
        })
    })
}

/// GPU memory of the static world shown, if any, with its objects'
/// share.
pub fn world_stats() -> serde_json::Value {
    GPU.with(|g| {
        let g = g.borrow();
        let world = g.as_ref().and_then(|gpu| gpu.presenter.world());
        let done =
            RECENT.with_borrow(|q| (!q.is_empty()).then(|| q.iter().sum::<f64>() / q.len() as f64));
        json!({
            "gpu_done_ms": done,
            "gpu_world_bytes": world.map(|w| w.gpu_bytes()),
            "gpu_texture_bytes": world.map(|w| w.texture_bytes()),
            "skipped_draws": world.map(|w| w.skipped()),
            "world_draws": world.map(|w| w.draw_count()),
            "object_draws": world.map(|w| w.object_draw_count()),
            "gpu_object_bytes": world.map(|w| w.object_gpu_bytes()),
            "gpu_object_texture_bytes": world.map(|w| w.object_texture_bytes()),
            "frame_commands": frame_commands(),
            "gpu_live": live_json(g.as_ref().map(|gpu| gpu.device.gl().live())),
            // The scenes' own (a level's), apart from what the renderer
            // keeps across games.
            "gpu_level": live_json(g.as_ref().map(|gpu| gpu.device.gl().live() - gpu.device.gl().kept())),
            "gpu_kept": live_json(g.as_ref().map(|gpu| gpu.device.gl().kept())),
            // Everything the context holds, by owner (docs/architecture/
            // memory.md, GPU memory).
            "gpu_owners": g.as_ref().map(|gpu| {
                volya_engine::render::gl::OWNERS
                    .iter()
                    .map(|&o| (o.name().to_owned(), live_json(Some(gpu.device.gl().live_of(o)))))
                    .collect::<serde_json::Map<_, _>>()
            }),
            "prepared_textures": g.as_ref().map(|gpu| gpu.renderer.as_ref().map_or(0, |r| r.prepared_count())),
            // The prefetched models' textures kept for the game type.
            "kept_textures": g.as_ref().map(|gpu| gpu.renderer.as_ref().map_or(0, |r| r.kept_count())),
            "preparing_world": g.as_ref().map(|gpu| gpu.presenter.preparing_world()),
            "presentation_target": g.as_ref().and_then(|gpu| gpu.renderer.as_ref()?.presentation_target()),
            "xr_ui_target": g.as_ref().and_then(|gpu| gpu.renderer.as_ref()?.xr_ui_target()),
            "multiview": g.as_ref().and_then(|gpu| gpu.renderer.as_ref()?.multiview_mode().map(|m| m.name())),
        })
    })
}

thread_local! {
    /// What [`live`] last saw.
    static LIVE_SEEN: Cell<volya_engine::render::gl::Live> = Cell::default();
}

/// The resources the context holds now; while the renderer is busy, as last
/// seen.
pub fn live() -> volya_engine::render::gl::Live {
    GPU.with(|g| match g.try_borrow() {
        Ok(g) => {
            let l = g
                .as_ref()
                .map(|gpu| gpu.device.gl().live())
                .unwrap_or_default();
            LIVE_SEEN.set(l);
            l
        }
        Err(_) => LIVE_SEEN.get(),
    })
}

/// What `dump_resources` prints (docs/behavior/console-diagnostics.md 2.2),
/// by their counterparts in the renderer: the textures no framebuffer
/// draws into, those drawn into as a colour (render targets; none is a
/// cube map), each program's vertex and fragment shader, the vertex arrays
/// for the vertex declarations. WebGL has no render-state blocks, and the
/// renderer no texture, matrix or constant lists, passes, shader elements
/// or shaders of the original's kind: 0.
pub fn resource_counts() -> volya_engine::core::console::ResourceCounts {
    let l = live();
    let mut counts = [0; 13];
    counts[0] = l.textures - l.targets - l.depths;
    counts[1] = l.targets;
    counts[3] = l.programs;
    counts[4] = l.programs;
    counts[5] = l.vertex_arrays;
    volya_engine::core::console::ResourceCounts(counts)
}

/// The resources of [`resource_counts`]' first five kinds that live, by
/// name (docs/behavior/console-diagnostics.md 2.5): the textures and colour
/// targets, each program as its vertex and its fragment shader.
pub fn remaining_resources() -> volya_engine::core::console::RemainingResources {
    let r = GPU.with(|g| match g.try_borrow() {
        Ok(g) => g.as_ref().map(|gpu| gpu.device.gl().remaining()),
        Err(_) => None,
    });
    let r = r.unwrap_or_default();
    let (vs, ps) = r
        .programs
        .into_iter()
        .map(|(n, vs, ps)| ((n, vs), (n, ps)))
        .unzip();
    volya_engine::core::console::RemainingResources([r.textures, r.targets, Vec::new(), vs, ps])
}

/// Resources the context holds.
fn live_json(l: Option<volya_engine::render::gl::Live>) -> serde_json::Value {
    l.map_or(serde_json::Value::Null, |l| {
        json!({
            "buffers": l.buffers,
            "buffer_bytes": l.buffer_bytes,
            "textures": l.textures,
            "texture_bytes": l.texture_bytes,
            "vertex_arrays": l.vertex_arrays,
        })
    })
}

/// The draw calls of the last frame presented.
pub fn last_draws() -> u32 {
    LAST_STATS.get().total().draws
}

/// The last frame's draw calls and state changes, in all and by part.
fn frame_commands() -> serde_json::Value {
    use volya_engine::render::stats::{Counts, Part};
    let s = LAST_STATS.get();
    let counts = |c: Counts| {
        json!({
            "draws": c.draws,
            "pipelines": c.pipelines,
            "bind_groups": c.bind_groups,
            "buffers": c.buffers,
        })
    };
    let parts: serde_json::Map<String, serde_json::Value> = Part::ALL
        .iter()
        .map(|&p| (p.name().to_owned(), counts(s.part(p))))
        .collect();
    json!({
        "total": counts(s.total()),
        "passes": s.passes,
        "submits": s.submits,
        "parts": parts,
    })
}

/// Sets the splash picture the game shows while it loads.
pub fn set_splash(image: &Rgba) {
    let _ = with_gpu(|gpu| {
        let (_, renderer, presenter) = gpu.parts();
        presenter.set_splash(renderer, image);
        Ok(())
    });
}

/// Whether the detail objects are drawn (tests, #415).
#[cfg(feature = "test-ops")]
pub fn set_details_drawn(on: bool) {
    DETAILS_DRAWN.set(on);
}

/// Whether single-pass multiview is enabled when supported (tests, #1323).
#[cfg(feature = "test-ops")]
pub fn set_multiview_enabled(on: bool) {
    MULTIVIEW_ENABLED.set(on);
    let _ = with_gpu(|gpu| {
        if let Some(renderer) = &mut gpu.renderer {
            renderer.set_multiview_enabled(on);
        }
        Ok(())
    });
}

thread_local! {
    /// Frames presented, for `debug_gl_calls`.
    static PRESENTED: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
    /// `PRESENTED` when the count began.
    #[cfg(feature = "test-ops")]
    static COUNTED_FROM: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// The `debug_gl_calls` op (tests, #429): with `on`, every WebGL 2 call in
/// this worker is counted by name from now on (`WebGL2RenderingContext`'s
/// methods wrapped); off, they are restored and the counts returned with
/// the frames presented meanwhile.
#[cfg(feature = "test-ops")]
pub fn gl_calls(on: bool) -> Result<serde_json::Value, JsValue> {
    let counts = gl_call_counts(on)?;
    if on {
        COUNTED_FROM.set(PRESENTED.get());
        return Ok(serde_json::Value::Null);
    }
    let counts: serde_json::Map<String, serde_json::Value> =
        counts.into_iter().map(|(k, v)| (k, json!(v))).collect();
    Ok(json!({ "frames": PRESENTED.get() - COUNTED_FROM.get(), "calls": counts }))
}

/// Starts counting WebGL 2's calls by name (every context's, by wrapping
/// `WebGL2RenderingContext`'s methods), or stops and returns the counts.
#[cfg(feature = "test-ops")]
pub fn gl_call_counts(on: bool) -> Result<Vec<(String, u64)>, JsValue> {
    const BODY: &str = "
        const p = globalThis.WebGL2RenderingContext?.prototype;
        if (!p) return null;
        const counting = globalThis.__volyaGlCalls;
        if (on) {
            if (counting) return null;
            const counts = {};
            const originals = {};
            for (const name of Object.getOwnPropertyNames(p)) {
                const d = Object.getOwnPropertyDescriptor(p, name);
                if (name === 'constructor' || typeof d.value !== 'function') continue;
                const f = d.value;
                originals[name] = f;
                p[name] = function () {
                    counts[name] = (counts[name] ?? 0) + 1;
                    return f.apply(this, arguments);
                };
            }
            globalThis.__volyaGlCalls = { counts, originals };
            return null;
        }
        if (!counting) return null;
        for (const [name, f] of Object.entries(counting.originals)) p[name] = f;
        delete globalThis.__volyaGlCalls;
        return JSON.stringify(counting.counts);
    ";
    let f = js_sys::Function::new_with_args("on", BODY);
    let counts = f.call1(&JsValue::NULL, &JsValue::from_bool(on))?;
    let counts: serde_json::Map<String, serde_json::Value> = counts
        .as_string()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    let mut counts: Vec<(String, u64)> = counts
        .into_iter()
        .map(|(k, v)| (k, v.as_u64().unwrap_or(0)))
        .collect();
    counts.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    Ok(counts)
}

/// One animation frame at `time` (milliseconds): advances video and
/// presents if anything changed.
pub fn frame(time: f64) {
    let _ = with_gpu(|gpu| {
        // Callbacks waiting on fences run.
        tracing::info_span!("render.poll").in_scope(|| gpu.device.poll());
        // A world drawn ahead of its level (`warm_up`) is held only while
        // the loading waits for it.
        if crate::engine::world_to_prepare().is_none() {
            gpu.presenter.hold_world(None);
        }
        let (width, height) = gpu.device.size();
        let canvas = Resolution::new(width, height);
        // The game draws at its video mode (#49), within the GPU's limit.
        let max = gpu.device.max_texture_size();
        let resolution = crate::engine::render_size().map_or(canvas, |r| {
            Resolution::new(r.width.clamp(1, max), r.height.clamp(1, max))
        });
        // The game's screen, redrawn every frame while it runs (videos and
        // the cursor animate); otherwise what `debug_draw` set.
        let list = crate::engine::has_draw_list().then(|| {
            let (_, renderer, presenter) = gpu.parts();
            tracing::info_span!("render.scene")
                .in_scope(|| crate::engine::draw_list(renderer, presenter, resolution))
        });
        let list = list.flatten();
        let overlay_draw = crate::input::touch_overlay_draw(time);
        let has_prims = overlay_draw.stick.is_some()
            || !overlay_draw.buttons.is_empty()
            || overlay_draw.console_strip.is_some();
        let has_overlay = has_prims || overlay_draw.console_lift > 0.0 || overlay_draw.zoom > 1.0;
        if gpu.renderer.is_some() || list.is_some() {
            gpu.ensure_touch_art(crate::engine::level_controls().is_some(), has_prims);
        }
        let canvas_overlay = has_overlay
            .then(|| {
                gpu.touch_art
                    .as_ref()
                    .map(|art| art.build_overlay(&overlay_draw))
            })
            .flatten();
        match list {
            Some(mut list) => {
                if !DETAILS_DRAWN.get()
                    && let Some(world) = &mut list.world
                {
                    world.details = None;
                }
                if DRAWN.get() != Some((resolution, canvas)) {
                    DRAWN.set(Some((resolution, canvas)));
                    tracing::info!(
                        width = resolution.width,
                        height = resolution.height,
                        canvas_width = canvas.width,
                        canvas_height = canvas.height,
                        "video mode"
                    );
                }
                // The level's first frames, each a step of its GPU work
                // named in the diagnostic log (#443).
                let logged = list.world.is_some() && LEVEL_FRAMES.get() < LOGGED_LEVEL_FRAMES;
                let frame = [("frame", Value::Number(f64::from(LEVEL_FRAMES.get() + 1)))];
                if logged {
                    LEVEL_FRAMES.set(LEVEL_FRAMES.get() + 1);
                    crate::diagnostics::gpu_step("gpu.level_frame", gpu.renderer.as_ref(), &frame);
                }
                gpu.present_at(
                    &list,
                    (resolution.width, resolution.height),
                    canvas_overlay.as_ref(),
                );
                // A save's picture: the frame's image to the game.
                if let Some((w, h, rgba)) = gpu.renderer.as_mut().and_then(|r| r.take_picture()) {
                    crate::engine::picture_frame(w, h, rgba);
                }
                // Its lists serve the next frame's.
                gpu.presenter.recycle(list);
                if logged {
                    // Submitted and presented; then once the browser
                    // reports the GPU done with it.
                    crate::diagnostics::gpu_step("gpu.level_frame_presented", None, &frame);
                    let n = LEVEL_FRAMES.get();
                    gpu.device.on_done_later(move || {
                        let frame = [("frame", Value::Number(f64::from(n)))];
                        crate::diagnostics::gpu_step("gpu.level_frame_done", None, &frame);
                    });
                }
                // Once the game stops, the debug list is drawn over it.
                gpu.last_overlay_draw = None;
                gpu.dirty = true;
            }
            None => {
                gpu.advance_video(time);
                if gpu.last_overlay_draw.as_ref() != Some(&overlay_draw) {
                    gpu.last_overlay_draw = Some(overlay_draw);
                    gpu.dirty = true;
                }
                // Nothing once the renderer is released.
                if gpu.dirty && gpu.renderer.is_some() {
                    let list = std::mem::take(&mut gpu.list);
                    gpu.present(&list, canvas_overlay.as_ref());
                    gpu.list = list;
                }
            }
        }
        gpu.gpu_times();
        Ok(())
    });
}

/// Clamped `1600 × 1200` (`4:3`) offscreen target resolution for the WebXR
/// world-space UI quad (`docs/architecture/vr.md` §World-space UI).
pub fn xr_ui_resolution() -> Resolution {
    let max = GPU.with(|g| {
        g.borrow()
            .as_ref()
            .map_or(u32::MAX, |gpu| gpu.device.max_texture_size())
    });
    Resolution::new(
        volya_engine::render::xr::XR_UI_TARGET_WIDTH.clamp(1, max),
        volya_engine::render::xr::XR_UI_TARGET_HEIGHT.clamp(1, max),
    )
}

/// One WebXR animation frame into `framebuffer` (`layer_size` pixels;
/// `XRWebGLLayer`): renders the stereo 3D world when present and composites
/// the `1600 × 1200` mipmapped world-space UI quad (plus `ray` when
/// `cursor_shown` holds) into `views`.
pub fn xr_frame(
    time: f64,
    framebuffer: &web_sys::WebGlFramebuffer,
    layer_size: (u32, u32),
    head_pose: Option<volya_engine::render::xr::Pose>,
    cursor_shown: bool,
    views: &[volya_engine::render::xr::XrEyeView],
    ray: Option<volya_engine::render::xr::ControllerRay>,
) {
    run_xr_frame(
        time,
        XrTarget::Framebuffer(framebuffer, layer_size),
        head_pose,
        cursor_shown,
        views,
        ray,
    );
}

/// One WebXR animation frame into a 2-layer `TEXTURE_2D_ARRAY` swapchain
/// (`eye_size` pixels per eye; `XRProjectionLayer` with `OCULUS_multiview` /
/// `OVR_multiview2`): renders the stereo 3D world and world-space UI quad /
/// controller ray in single-pass multiview.
pub fn xr_frame_multiview(
    time: f64,
    color_texture: &web_sys::WebGlTexture,
    eye_size: (u32, u32),
    head_pose: Option<volya_engine::render::xr::Pose>,
    cursor_shown: bool,
    views: &[volya_engine::render::xr::XrEyeView],
    ray: Option<volya_engine::render::xr::ControllerRay>,
) {
    run_xr_frame(
        time,
        XrTarget::TextureArray(color_texture, eye_size),
        head_pose,
        cursor_shown,
        views,
        ray,
    );
}

fn run_xr_frame(
    time: f64,
    target: XrTarget<'_>,
    head_pose: Option<volya_engine::render::xr::Pose>,
    cursor_shown: bool,
    views: &[volya_engine::render::xr::XrEyeView],
    ray: Option<volya_engine::render::xr::ControllerRay>,
) {
    let _ = with_gpu(|gpu| {
        tracing::info_span!("render.poll").in_scope(|| gpu.device.poll());
        if crate::engine::world_to_prepare().is_none() {
            gpu.presenter.hold_world(None);
        }
        let max = gpu.device.max_texture_size();
        let resolution = Resolution::new(
            volya_engine::render::xr::XR_UI_TARGET_WIDTH.clamp(1, max),
            volya_engine::render::xr::XR_UI_TARGET_HEIGHT.clamp(1, max),
        );
        let list = crate::engine::has_draw_list()
            .then(|| {
                let (_, renderer, presenter) = gpu.parts();
                tracing::info_span!("render.scene")
                    .in_scope(|| crate::engine::draw_list(renderer, presenter, resolution))
            })
            .flatten();
        let has_world = list
            .as_ref()
            .map_or_else(|| gpu.list.world.is_some(), |l| l.world.is_some());
        if let Some(viewer) = head_pose {
            xr_sync_anchor(viewer, cursor_shown, has_world);
        }
        let quad = XR_QUAD.get().unwrap_or_else(|| {
            let default_viewer = head_pose.unwrap_or_default();
            let q = volya_engine::render::xr::TheatreQuad::anchor(default_viewer);
            XR_QUAD.set(Some(q));
            q
        });
        let mode_dims = match target {
            XrTarget::Framebuffer(_, layer_size) => views.first().map(|first| {
                let left_eye = (
                    first.viewport[2].max(0) as u32,
                    first.viewport[3].max(0) as u32,
                );
                let right_eye = views.get(1).map_or(left_eye, |v| {
                    (v.viewport[2].max(0) as u32, v.viewport[3].max(0) as u32)
                });
                (layer_size, left_eye, right_eye)
            }),
            XrTarget::TextureArray(_, eye_size) => Some((eye_size, eye_size, eye_size)),
        };
        let encode = |renderer: &mut Renderer, list: &DrawList| {
            renderer.render_xr(target, list, CLEAR, &quad, views, ray);
        };
        let stats = match list {
            Some(mut list) => {
                if !DETAILS_DRAWN.get()
                    && let Some(world) = &mut list.world
                {
                    world.details = None;
                }
                let renderer = gpu.renderer();
                renderer.take_frame_stats();
                tracing::info_span!("render.encode").in_scope(|| encode(renderer, &list));
                let stats = renderer.take_frame_stats();
                gpu.presenter.recycle(list);
                stats
            }
            None => {
                gpu.advance_video(time);
                #[cfg(not(feature = "test-ops"))]
                let list = std::mem::take(&mut gpu.list);
                #[cfg(feature = "test-ops")]
                let mut list = std::mem::take(&mut gpu.list);
                #[cfg(feature = "test-ops")]
                if let Some(w) = &mut list.world {
                    w.stereo = crate::engine::xr_stereo().and_then(|(h, e)| {
                        volya_engine::render::xr::StereoViews::new(
                            h,
                            e,
                            volya_engine::render::xr::XR_WORLD_NEAR,
                            100.0,
                        )
                        .map(|s| s.eyes)
                    });
                }
                let renderer = gpu.renderer();
                renderer.take_frame_stats();
                tracing::info_span!("render.encode").in_scope(|| encode(renderer, &list));
                let stats = renderer.take_frame_stats();
                #[cfg(feature = "test-ops")]
                if let Some(w) = &mut list.world {
                    w.stereo = None;
                }
                gpu.list = list;
                stats
            }
        };
        if let Some((layer_size, left_eye, right_eye)) = mode_dims {
            let oversample = XR_OVERSAMPLE.get();
            let mv_mode = gpu.renderer().multiview_mode();
            let multiview = match (&target, mv_mode) {
                (XrTarget::TextureArray(..), Some(m)) => m.name(),
                (XrTarget::Framebuffer(..), Some(m))
                    if oversample > 1.0 + f32::EPSILON && left_eye == right_eye =>
                {
                    m.name()
                }
                _ => "none",
            };
            let drawn = XrDrawn {
                layer: layer_size,
                left_eye,
                right_eye,
                oversample_bits: oversample.to_bits(),
                multiview,
            };
            if XR_DRAWN.get() != Some(drawn) {
                XR_DRAWN.set(Some(drawn));
                if right_eye == left_eye {
                    tracing::info!(
                        layer_width = layer_size.0,
                        layer_height = layer_size.1,
                        eye_width = left_eye.0,
                        eye_height = left_eye.1,
                        oversample = f64::from(oversample),
                        multiview,
                        "xr video mode"
                    );
                } else {
                    tracing::info!(
                        layer_width = layer_size.0,
                        layer_height = layer_size.1,
                        eye_width = left_eye.0,
                        eye_height = left_eye.1,
                        right_eye_width = right_eye.0,
                        right_eye_height = right_eye.1,
                        oversample = f64::from(oversample),
                        multiview,
                        "xr video mode"
                    );
                }
            }
        }
        LAST_STATS.set(stats);
        if has_world {
            use volya_engine::core::diagnostics::metric;
            let t = stats.total();
            metric("render.draws", f64::from(t.draws));
            metric("render.pipelines", f64::from(t.pipelines));
            metric("render.bind_groups", f64::from(t.bind_groups));
            metric("render.buffers", f64::from(t.buffers));
        }
        gpu.watch_done();
        PRESENTED.set(PRESENTED.get() + 1);
        gpu.dirty = true;
        gpu.gpu_times();
        Ok(())
    });
}

impl Gpu {
    /// The renderer, made again on the context after [`release`].
    fn renderer(&mut self) -> &mut Renderer {
        self.parts().1
    }

    /// The device, the renderer (made again after [`release`]) and the
    /// presenter, for drawing.
    fn parts(&mut self) -> (&mut device::Device, &mut Renderer, &mut Presenter) {
        let device = &mut self.device;
        let renderer = self.renderer.get_or_insert_with(|| {
            let mut r = Renderer::new(device.gl());
            r.set_xr_oversample(XR_OVERSAMPLE.get());
            r.set_multiview_enabled(MULTIVIEW_ENABLED.get());
            r
        });
        (device, renderer, &mut self.presenter)
    }

    /// The diagnostic log's GPU times (#355), while it is on: the time
    /// from a frame's submission until the GPU is done with all work
    /// submitted so far (`gpu.done_ms`, a frame a second; the fences are
    /// checked when polled, once a frame, so it is rounded up to frames).
    fn gpu_times(&mut self) {
        if !crate::diagnostics::on() {
            return;
        }
        for ms in DONE_MS.with(|d| std::mem::take(&mut *d.borrow_mut())) {
            volya_engine::core::diagnostics::metric("gpu.done_ms", ms);
            RECENT.with_borrow_mut(|q| {
                if q.len() == RECENT_SAMPLES {
                    q.pop_front();
                }
                q.push_back(ms);
            });
        }
    }

    /// Asks to be told when the GPU is done with the work submitted so far
    /// (`gpu.done_ms`), while the diagnostic log is on, a frame a second.
    fn watch_done(&self) {
        let submitted = crate::now();
        if !crate::diagnostics::on() || submitted - DONE_SAMPLED.get() < DONE_SAMPLE_MS {
            return;
        }
        DONE_SAMPLED.set(submitted);
        self.device.on_done_later(move || {
            let ms = crate::now() - submitted;
            DONE_MS.with(|d| d.borrow_mut().push(ms));
        });
    }

    fn ensure_touch_art(&mut self, want_for_level: bool, has_overlay_primitives: bool) {
        let game_running = crate::engine::is_running();
        let needs_game_art = game_running
            && (want_for_level || has_overlay_primitives)
            && self.touch_art.as_ref().is_none_or(|a| !a.is_game_art());
        if needs_game_art {
            let renderer = self.renderer();
            if let Some(art) = crate::engine::build_touch_art(renderer) {
                self.touch_art = Some(art);
                return;
            }
        }
        if !game_running && has_overlay_primitives && self.touch_art.is_none() {
            let renderer = self.renderer();
            let art = volya_engine::touch_art::TouchArt::approximate(renderer);
            self.touch_art = Some(art);
        }
    }

    fn present(&mut self, list: &DrawList, overlay: Option<&volya_engine::render::CanvasOverlay>) {
        self.present_at(list, self.device.size(), overlay);
    }

    /// Presents `list` drawn at `size`, scaled to fit the canvas, with optional
    /// touch controls `overlay`.
    fn present_at(
        &mut self,
        list: &DrawList,
        size: (u32, u32),
        overlay: Option<&volya_engine::render::CanvasOverlay>,
    ) {
        let (device, renderer, _) = self.parts();
        let Some(frame) = tracing::info_span!("render.acquire").in_scope(|| device.acquire())
        else {
            // Stays dirty: drawn on the next frame.
            return;
        };
        renderer.take_frame_stats();
        tracing::info_span!("render.encode").in_scope(|| {
            device.render_scaled(renderer, &frame, list, CLEAR, size, overlay);
        });
        let stats = renderer.take_frame_stats();
        LAST_STATS.set(stats);
        if list.world.is_some() {
            use volya_engine::core::diagnostics::metric;
            let t = stats.total();
            metric("render.draws", f64::from(t.draws));
            metric("render.pipelines", f64::from(t.pipelines));
            metric("render.bind_groups", f64::from(t.bind_groups));
            metric("render.buffers", f64::from(t.buffers));
        }
        self.watch_done();
        tracing::info_span!("render.present").in_scope(|| self.device.present(frame));
        PRESENTED.set(PRESENTED.get() + 1);
        self.dirty = false;
    }

    fn advance_video(&mut self, now: f64) {
        let (Some(playing), Some(renderer)) = (&mut self.video, &self.renderer) else {
            return;
        };
        let frame_ms = 1000.0 / playing.fps;
        let start = *playing.start.get_or_insert(now);
        let mut due = ((now - start) / frame_ms) as u64 + 1;
        if due > playing.shown + MAX_CATCH_UP {
            // Far behind (e.g. a hidden page): slow down instead of skipping.
            playing.start = Some(now - playing.shown as f64 * frame_ms);
            due = playing.shown + 1;
        }
        let mut failed = None;
        while playing.shown < due {
            let topped = crate::game::with_trees(|tree, _| playing.source.top_up(tree));
            if let Err(e) = topped
                .map_err(|e| std::io::Error::other(format!("{e:?}")))
                .and_then(|r| r)
            {
                failed = Some(e);
                break;
            }
            match playing.video.next_frame() {
                Ok(Some(frame)) => {
                    renderer.update_video(&mut playing.texture, &frame);
                    playing.shown += 1;
                    self.dirty = true;
                }
                // Loops: the next pass starts where this one ended.
                Ok(None) if playing.shown > 0 => {
                    playing.start = Some(start + playing.shown as f64 * frame_ms);
                    playing.shown = 0;
                    failed = playing.video.rewind().err();
                    break;
                }
                Ok(None) => {
                    failed = Some(std::io::Error::other("no frames"));
                    break;
                }
                Err(e) => {
                    failed = Some(e);
                    break;
                }
            }
        }
        if let Some(e) = failed {
            web_sys::console::error_1(&format!("video: {e}").into());
            self.video = None;
        }
    }
}

/// Debugging: draws the texture (`.dds`) or video (`.ogm`) at `path` in the
/// game tree over the whole screen, or clears the screen when `path` is
/// absent or empty. Returns what was loaded.
pub fn debug_draw(path: Option<&str>) -> Result<serde_json::Value, JsValue> {
    let Some(path) = path.filter(|p| !p.is_empty()) else {
        return with_gpu(|gpu| {
            gpu.list.quads.clear();
            gpu.video = None;
            gpu.dirty = true;
            Ok(serde_json::Value::Null)
        });
    };
    // Fails early, before reading the file, without a GPU.
    with_gpu(|_| Ok(()))?;
    let is_video = path.to_ascii_lowercase().ends_with(".ogm");
    // A video streams from the file; a texture is read whole.
    let (bytes, source) = if is_video {
        let source =
            crate::game::with_trees(|tree, _| ReadAhead::open(tree, path))?.map_err(error)?;
        (Vec::new(), Some(source))
    } else {
        (crate::game::read(path)?, None)
    };
    with_gpu(|gpu| {
        let info;
        let quad = if let Some(source) = source {
            let video = TheoraVideo::open(source.clone()).map_err(error)?;
            let info_ = video.info().clone();
            let texture = gpu
                .renderer()
                .create_video_texture(info_.width, info_.height);
            let mut quad = Quad::new(Rect::SCREEN, texture.texture());
            quad.source = texture.frame_rect();
            let fps = f64::from(info_.fps_numerator) / f64::from(info_.fps_denominator.max(1));
            info = json!({
                "kind": "video",
                "width": info_.width,
                "height": info_.height,
                "fps": fps,
                "texture": texture.texture().size(),
            });
            gpu.video = Some(Playing {
                video,
                source,
                texture,
                fps,
                start: None,
                shown: 0,
            });
            quad
        } else {
            let dds = Dds::parse(&bytes).map_err(error)?;
            let texture = gpu.renderer().create_texture(path, &dds).map_err(error)?;
            let format = match dds.format {
                Format::Masked(m) => format!("{}-bit", m.bits),
                f => format!("{f:?}"),
            };
            info = json!({
                "kind": "texture",
                "width": dds.width,
                "height": dds.height,
                "format": format,
                "mips": dds.mip_levels,
                "faces": dds.faces,
            });
            gpu.video = None;
            Quad::new(Rect::SCREEN, &texture)
        };
        gpu.list.quads = vec![quad];
        gpu.dirty = true;
        Ok(info)
    })
}

#[derive(Serialize)]
pub struct Capture {
    width: u32,
    height: u32,
    /// RGBA, 8 bits per channel, rows top to bottom, as base64, which the
    /// page turns back into a `Uint8Array` named `rgba`: written
    /// as a JSON array of numbers, a 1024 × 768 frame took about 35 MiB of
    /// the wasm heap to send, which never shrinks (#432).
    #[serde(rename = "rgba_base64", serialize_with = "base64")]
    rgba: Vec<u8>,
}

impl Capture {
    /// The capture as JSON, written into a buffer of its final size.
    pub fn to_json(&self) -> String {
        let mut out = Vec::with_capacity(self.rgba.len().div_ceil(3) * 4 + 64);
        serde_json::to_writer(&mut out, self).expect("a capture serializes");
        String::from_utf8(out).expect("JSON is UTF-8")
    }
}

/// `bytes` as standard base64 (RFC 4648, with padding), written straight
/// into the serializer's output.
fn base64<S: serde::Serializer>(bytes: &[u8], s: S) -> Result<S::Ok, S::Error> {
    struct Base64<'a>(&'a [u8]);
    impl std::fmt::Display for Base64<'_> {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            const DIGITS: &[u8; 64] =
                b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
            let mut quad = [0u8; 4];
            for chunk in self.0.chunks(3) {
                let b = [
                    chunk[0],
                    *chunk.get(1).unwrap_or(&0),
                    *chunk.get(2).unwrap_or(&0),
                ];
                let n = u32::from(b[0]) << 16 | u32::from(b[1]) << 8 | u32::from(b[2]);
                for (k, q) in quad.iter_mut().enumerate() {
                    *q = if k <= chunk.len() {
                        DIGITS[(n >> (18 - 6 * k) & 63) as usize]
                    } else {
                        b'='
                    };
                }
                // ASCII digits only.
                f.write_str(std::str::from_utf8(&quad).unwrap())?;
            }
            Ok(())
        }
    }
    s.collect_str(&Base64(bytes))
}

/// Debugging and tests: renders the current frame offscreen at
/// `width` × `height` and reads it back (docs/testing.md): the game's screen
/// built for that size while the game runs, else the debug draw list. When
/// `with_overlay` is `true`, scales the game frame to `(width, height)`
/// (defaulting `0` to the canvas size) and composites the live [`TouchArt`]
/// canvas overlay onto it.
pub async fn debug_capture(
    mut width: u32,
    mut height: u32,
    with_overlay: bool,
) -> Result<Capture, JsValue> {
    if with_overlay {
        let rgba = with_gpu(|gpu| {
            let (cw, ch) = gpu.device.size();
            if width == 0 {
                width = cw;
            }
            if height == 0 {
                height = ch;
            }
            width = width.clamp(1, MAX_CAPTURE);
            height = height.clamp(1, MAX_CAPTURE);
            let overlay_draw = crate::input::touch_overlay_draw(crate::now());
            gpu.ensure_touch_art(true, true);
            let overlay = gpu
                .touch_art
                .as_ref()
                .map(|art| art.build_overlay(&overlay_draw));
            let max = gpu.device.max_texture_size();
            let canvas = Resolution::new(width, height);
            let render_res = crate::engine::render_size().map_or(canvas, |r| {
                Resolution::new(r.width.clamp(1, max), r.height.clamp(1, max))
            });
            let fallback = gpu.list.clone();
            let (_, renderer, presenter) = gpu.parts();
            let list =
                crate::engine::draw_list(renderer, presenter, render_res).unwrap_or(fallback);
            Ok(renderer.capture_scaled_with_overlay(
                &list,
                (render_res.width, render_res.height),
                width,
                height,
                CLEAR,
                overlay.as_ref(),
            ))
        })?
        .await
        .map_err(error)?;
        return Ok(Capture {
            width,
            height,
            rgba,
        });
    }
    if !(1..=MAX_CAPTURE).contains(&width) || !(1..=MAX_CAPTURE).contains(&height) {
        return Err(error(format!("capture size {width}×{height}")));
    }
    let pixels = with_gpu(|gpu| {
        // The game's screen as it would be at this size, else the debug list.
        let resolution = Resolution::new(width, height);
        let fallback = gpu.list.clone();
        let (_, renderer, presenter) = gpu.parts();
        let list = crate::engine::draw_list(renderer, presenter, resolution).unwrap_or(fallback);
        Ok(renderer.capture(&list, width, height, CLEAR))
    })?;
    let rgba = pixels.await.map_err(error)?;
    Ok(Capture {
        width,
        height,
        rgba,
    })
}

#[cfg(feature = "test-ops")]
thread_local! {
    static SELFTEST: RefCell<Option<std::rc::Rc<device::SelftestDevice>>> =
        const { RefCell::new(None) };
}

/// The render self-test's device, made at its first use.
#[cfg(feature = "test-ops")]
async fn selftest_gpu() -> Result<std::rc::Rc<device::SelftestDevice>, JsValue> {
    if let Some(gpu) = SELFTEST.with_borrow(|g| g.clone()) {
        return Ok(gpu);
    }
    let gpu = std::rc::Rc::new(device::SelftestDevice::new().await.map_err(error)?);
    SELFTEST.with_borrow_mut(|g| *g = Some(gpu.clone()));
    Ok(gpu)
}

/// The `render_selftest` op: runs the render check `check` on a renderer of
/// its own (`{note}`, or `{skip}` with why), or lists the checks.
#[cfg(feature = "test-ops")]
pub async fn render_selftest(check: Option<&str>) -> Result<serde_json::Value, JsValue> {
    use volya_engine::render::selftest;
    let Some(check) = check else {
        return Ok(json!(selftest::names()));
    };
    let renderers = SelftestRenderers::new().await?;
    let outcome = selftest::run(check, &|| renderers.make()).await;
    outcome_json(outcome)
}

/// The `render_game_selftest` op: runs the render check on game data
/// `check` (`volya_engine::selftest`) on the imported game opened for it
/// and renderers of its own: `{note, frames}` (the frames it kept for
/// inspection, with `frames`, each `{name, width, height, rgba_base64}`,
/// and the files it kept, each `{name, base64}`), or `{skip}`; or lists
/// `suite`'s checks. With `user_config` the check starts from it as the
/// user configuration file; `references` are the suite's files it reads.
#[cfg(feature = "test-ops")]
pub async fn render_game_selftest(
    suite: Option<&str>,
    check: Option<&str>,
    frames: bool,
    user_config: Option<Vec<u8>>,
    references: Vec<(String, Vec<u8>)>,
) -> Result<serde_json::Value, JsValue> {
    use volya_engine::selftest::{self, Context, HeapCount};
    let Some(check) = check else {
        return Ok(json!(selftest::names(suite.unwrap_or_default())));
    };
    let tree = crate::game::OwnTree::open().await?;
    let renderers = SelftestRenderers::new().await?;
    let make = || renderers.make();
    let count = |on: bool| gl_call_counts(on).unwrap_or_default();
    let heap = || {
        let (allocations, bytes, live) = crate::counting::traffic();
        HeapCount {
            allocations,
            bytes,
            live,
        }
    };
    let mut context = Context::new(tree.tree(), &make, frames)
        .with_root(tree.root())
        .with_gl_calls(&count)
        .with_heap(&heap);
    if let Some(user) = user_config {
        context = context.with_user_config(user);
    }
    context = context.with_references(references);
    let outcome = selftest::run(check, &context).await;
    let kept = context.take_frames();
    let files = context.take_files();
    drop(context);
    tree.close().await;
    let mut result = outcome_json(outcome)?;
    let kept: Vec<_> = kept
        .iter()
        .map(|f| {
            json!({
                "name": f.name,
                "width": f.width,
                "height": f.height,
                "rgba_base64": Base64Value(&f.rgba),
                "compare": f.compare,
            })
        })
        .collect();
    result["frames"] = json!(kept);
    let files: Vec<_> = files
        .iter()
        .map(|(name, bytes)| json!({ "name": name, "base64": Base64Value(bytes) }))
        .collect();
    result["files"] = json!(files);
    Ok(result)
}

/// `bytes` as a base64 JSON string.
pub(crate) struct Base64Value<'a>(pub(crate) &'a [u8]);

impl Serialize for Base64Value<'_> {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        base64(self.0, s)
    }
}

#[cfg(feature = "test-ops")]
fn outcome_json(
    outcome: volya_engine::render::selftest::Outcome,
) -> Result<serde_json::Value, JsValue> {
    use volya_engine::render::selftest::Problem;
    match outcome {
        Ok(note) => Ok(json!({ "note": note })),
        Err(Problem::Skip(reason)) => Ok(json!({ "skip": reason })),
        Err(Problem::Fail(message)) => Err(error(message)),
    }
}

/// Fresh renderers on the self-test's device.
#[cfg(feature = "test-ops")]
struct SelftestRenderers {
    gpu: std::rc::Rc<device::SelftestDevice>,
}

#[cfg(feature = "test-ops")]
impl SelftestRenderers {
    async fn new() -> Result<Self, JsValue> {
        Ok(Self {
            gpu: selftest_gpu().await?,
        })
    }

    fn make(&self) -> Renderer {
        self.gpu.make()
    }
}

/// The `debug_draw_particles` op (tests): sets the debug draw list to a
/// world without geometry holding particle batches of `case`, the scenes
/// of the native `particles_queue_blend_cull_and_distort` render test
/// (docs/behavior/particle-drawing.md 4.5 – 7), so `debug_capture` reads
/// them back: `blend` (two `BLEND` sprites back to front, 64 × 64), `set`
/// (the `SET` alpha test and culling, 64 × 64), `plain` (a `SET` sprite
/// over the top left quarter, 256 × 256) and `distort` (`plain` with a
/// distortion sprite over the screen, 256 × 256).
#[cfg(feature = "test-ops")]
pub fn debug_draw_particles(case: &str) -> Result<serde_json::Value, JsValue> {
    use volya_engine::render::particles::{
        ParticleBatch, ParticleBlend, ParticleCull, ParticlePass, ParticleProgram, ParticleQueue,
        ParticleVertex,
    };
    use volya_engine::render::world::WorldLight;
    use volya_engine::render::{Texture, WorldFrame};

    /// A facing quad of particle-drawing.md 4.4 at depth `z`.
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
    let pass = |program, blend, base: &Texture| ParticlePass {
        program,
        blend,
        depth_write: program == ParticleProgram::Set,
        clamp: true,
        base: Some(base.clone()),
        distort: None,
    };
    let batch = |pass, queue, key, vertices| ParticleBatch {
        pass,
        queue,
        cull: ParticleCull::None,
        key,
        vertices,
    };
    with_gpu(|gpu| {
        let r = gpu.renderer();
        let white = r.create_rgba_texture(1, 1, &[255; 4]);
        let world = (r.create_world(&Default::default(), &[], &[], None)).map_err(error)?;
        let blend = |key, argb| {
            batch(
                pass(ParticleProgram::Blended, ParticleBlend::Alpha, &white),
                ParticleQueue::Strict,
                key,
                sprite(-0.25, 0.25, -0.25, 0.25, 0.5, argb),
            )
        };
        let set = |x0, x1, argb| {
            batch(
                pass(ParticleProgram::Set, ParticleBlend::Off, &white),
                ParticleQueue::Early,
                1.0,
                sprite(x0, x1, -0.25, 0.25, 0.5, argb),
            )
        };
        let left = batch(
            pass(ParticleProgram::Set, ParticleBlend::Off, &white),
            ParticleQueue::Early,
            1.0,
            sprite(-2.0, 0.0, 0.0, 2.0, 0.5, 0xFFFF_FFFF),
        );
        let particles = match case {
            // Nearer first in the queue; drawn farther (larger key) first.
            "blend" => vec![blend(1.0, 0x8000_FF00), blend(2.0, 0x80FF_0000)],
            "set" => {
                let mut culled = blend(1.0, 0xFFFF_FFFF);
                culled.cull = ParticleCull::Clockwise;
                vec![
                    set(-0.25, 0.0, 0xC7FF_FFFF),
                    set(0.0, 0.25, 0xCAFF_FFFF),
                    culled,
                ]
            }
            "plain" => vec![left],
            "distort" => {
                let red = r.create_rgba_texture(1, 1, &[255, 127, 0, 255]);
                let mut distort = pass(ParticleProgram::Distort, ParticleBlend::Alpha, &white);
                distort.distort = Some(red);
                vec![
                    left,
                    batch(
                        distort,
                        ParticleQueue::Distortion,
                        1.0,
                        sprite(-2.0, 2.0, -2.0, 2.0, 0.4, 0xFFFF_FFFF),
                    ),
                ]
            }
            other => return Err(error(format!("unknown case {other}"))),
        };
        // Looking along +z from the origin, near 0.1, far 100, square.
        let (n, z) = (0.1, 100.0);
        let mut identity = [[0.0; 4]; 4];
        (0..4).for_each(|i| identity[i][i] = 1.0);
        let mut projection = identity;
        projection[2] = [0.0, 0.0, z / (z - n), 1.0];
        projection[3] = [0.0, 0.0, -n * z / (z - n), 0.0];
        gpu.list = DrawList {
            world: Some(WorldFrame {
                world,
                view: identity,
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
                sky: None,
                clear: [0.0; 3],
                particles,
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
            }),
            ..Default::default()
        };
        gpu.video = None;
        gpu.dirty = true;
        Ok(json!({}))
    })
}

/// The `debug_draw_lights` op (tests): sets the debug draw list to a black
/// vertex-lit triangle at depth 1 facing up, the scenes of the native
/// `light_passes_add_to_the_image` and `glows_add_after_the_world` render
/// tests (docs/behavior/dynamic-lights.md 6, glows.md 6), 16 × 16, read
/// back with `debug_capture`: `none` (no
/// light), `point` and `spot` (a light far above, colour (¼, ⅛, 0), white
/// attenuation textures: 2 · c = (128, 64, 0) at the centre), `glow` (a
/// glow sprite in front with b = 128: (64, 64, 64)) and `hidden` (the glow
/// behind the triangle: black).
#[cfg(feature = "test-ops")]
pub fn debug_draw_lights(case: &str) -> Result<serde_json::Value, JsValue> {
    use volya_engine::render::particles::{
        ParticleBatch, ParticleBlend, ParticleCull, ParticlePass, ParticleProgram, ParticleQueue,
        ParticleVertex,
    };
    use volya_engine::render::world::{
        Blend, LightElement, LightPass, LightProgram, LightTextures, Program, Surface, WorldLight,
    };
    use volya_engine::render::{WorldDraw, WorldFrame};
    use volya_engine_formats::level_geom::{Layout, LevelGeom, VertexBuffer};

    let mut identity = [[0.0; 4]; 4];
    (0..4).for_each(|i| identity[i][i] = 1.0);
    // One screen-covering triangle at depth 1, normal (0, 1, 0), black.
    let mut data = Vec::new();
    for p in [[-3.0f32, -3.0, 1.0], [-3.0, 9.0, 1.0], [9.0, -3.0, 1.0]] {
        data.extend(p.iter().flat_map(|c| c.to_le_bytes()));
        data.extend([128, 255, 128, 255, 128, 128, 255, 0, 255, 128, 128, 0]);
        data.extend([0; 8]);
    }
    let geom = LevelGeom {
        header: None,
        vertex_buffers: vec![VertexBuffer {
            elements: Layout::VertexLit.elements(),
            layout: Some(Layout::VertexLit),
            stride: 32,
            vertex_count: 3,
            data,
        }],
        index_buffers: vec![vec![0, 1, 2]],
        progressive_meshes: Vec::new(),
    };
    // A light pass whose frustum holds everything (clip (0, 0, ½, 1)).
    let mut everywhere = [[0.0; 4]; 4];
    everywhere[3] = [0.0, 0.0, 0.5, 1.0];
    let light = |spot: bool| LightPass {
        spot,
        position: [0.0, 1000.0, 1.0, if spot { 0.125 } else { 0.0625 }],
        colour: [0.25, 0.125, 0.0, 1.0],
        xform: everywhere,
        frustum: everywhere,
    };
    let glow = |white: &volya_engine::render::Texture, z: f32| ParticleBatch {
        pass: ParticlePass {
            program: ParticleProgram::Glow,
            blend: ParticleBlend::AlphaAdd,
            depth_write: false,
            clamp: true,
            base: Some(white.clone()),
            distort: None,
        },
        queue: ParticleQueue::Glow,
        cull: ParticleCull::CounterClockwise,
        key: 0.0,
        vertices: [
            ([-0.25, -0.25, z], [0.0, 1.0]),
            ([-0.25, 0.25, z], [0.0, 0.0]),
            ([0.25, -0.25, z], [1.0, 1.0]),
            ([0.25, 0.25, z], [1.0, 0.0]),
        ]
        .into_iter()
        .map(|(position, uv)| ParticleVertex {
            position,
            colour: 0x8080_8080,
            uv,
        })
        .collect(),
    };
    with_gpu(|gpu| {
        let r = gpu.renderer();
        let white = r.create_rgba_texture(1, 1, &[255; 4]);
        r.set_light_textures(LightTextures {
            att: white.clone(),
            attclip: white.clone(),
            attpoint: white.clone(),
        });
        let surface = Surface {
            program: Program::VertexLit,
            blend: Blend::Off,
            depth_write: true,
            fog: false,
            alpha_ref: None,
            detail_scale: None,
            priority: 1,
            strict: false,
            object_lod: true,
            textures: [Some(white.clone()), None, None, None],
            env: None,
            light: Some(LightElement {
                program: LightProgram::VertexLit,
                alpha_ref: 0,
                priority: 1,
            }),
        };
        let draw = WorldDraw {
            surface: 0,
            vertex_buffer: 0,
            first_vertex: 0,
            index_buffer: 0,
            first_index: 0,
            index_count: 3,
            transform: identity,
            sphere: [0.0, 0.0, 1.0, 10.0],
            tree: None,
            object: None,
            windows: [0, 0],
            kept: None,
        };
        let world = r
            .create_world(&geom, &[surface], &[draw], None)
            .map_err(error)?;
        let (lights, particles) = match case {
            "none" => (Vec::new(), Vec::new()),
            "point" => (vec![light(false)], Vec::new()),
            "spot" => (vec![light(true)], Vec::new()),
            "glow" => (Vec::new(), vec![glow(&white, 0.5)]),
            "hidden" => (Vec::new(), vec![glow(&white, 2.0)]),
            other => return Err(error(format!("unknown case {other}"))),
        };
        // Looking along +z from the origin, near 0.1, far 100, square.
        let (n, z) = (0.1, 100.0);
        let mut projection = identity;
        projection[2] = [0.0, 0.0, z / (z - n), 1.0];
        projection[3] = [0.0, 0.0, -n * z / (z - n), 0.0];
        gpu.list = DrawList {
            world: Some(WorldFrame {
                world,
                view: identity,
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
                sky: None,
                clear: [0.0; 3],
                particles,
                lights,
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
            }),
            ..Default::default()
        };
        gpu.video = None;
        gpu.dirty = true;
        Ok(json!({}))
    })
}

/// The `debug_draw_pattern` op (tests): sets the debug draw list to four
/// distinct quadrant colours in `1024 × 768` UI coordinates (red top-left,
/// green top-right, blue bottom-left, yellow bottom-right) with zero game data,
/// verifying upright unmirrored stereo quad orientation and canvas restore.
#[cfg(feature = "test-ops")]
pub fn debug_draw_pattern() -> Result<serde_json::Value, JsValue> {
    with_gpu(|gpu| {
        let r = gpu.renderer();
        let red = r.create_rgba_texture(1, 1, &[255, 0, 0, 255]);
        let green = r.create_rgba_texture(1, 1, &[0, 255, 0, 255]);
        let blue = r.create_rgba_texture(1, 1, &[0, 0, 255, 255]);
        let yellow = r.create_rgba_texture(1, 1, &[255, 255, 0, 255]);
        let quad = |x: f32, y: f32, tex: &volya_engine::render::Texture| {
            Quad::new(
                Rect {
                    x,
                    y,
                    width: 512.0,
                    height: 384.0,
                },
                tex,
            )
        };
        gpu.list = DrawList {
            quads: vec![
                quad(0.0, 0.0, &red),
                quad(512.0, 0.0, &green),
                quad(0.0, 384.0, &blue),
                quad(512.0, 384.0, &yellow),
            ],
            ..Default::default()
        };
        gpu.video = None;
        gpu.dirty = true;
        Ok(json!({}))
    })
}

/// The `debug_draw_stereo_world` op (tests): sets the debug draw list to a
/// synthetic 4-quadrant 3D stereo [`WorldFrame`] at `z = 1.0 m` (red top-left,
/// green top-right, blue bottom-left, yellow bottom-right) with zero game data,
/// verifying WebXR stereo world supersampling (`100%`–`200%`), `Owner::Targets`
/// GPU memory scaling, and full-viewport `quad_flipped` downsampling.
#[cfg(feature = "test-ops")]
pub fn debug_draw_stereo_world() -> Result<serde_json::Value, JsValue> {
    use volya_engine::render::present::ScreenEffects;
    use volya_engine::render::world::{Blend, Program, Surface, WorldLight};
    use volya_engine::render::{WorldDraw, WorldFrame};
    use volya_engine_formats::level_geom::{Layout, LevelGeom, VertexBuffer};

    let mut identity = [[0.0; 4]; 4];
    (0..4).for_each(|i| identity[i][i] = 1.0);
    let quad_verts = |x0: f32, x1: f32, y0: f32, y1: f32, z: f32| {
        let corners = [[x0, y0, z], [x0, y1, z], [x1, y1, z], [x1, y0, z]];
        let mut out = Vec::with_capacity(4 * 32);
        for p in corners {
            out.extend(p.iter().flat_map(|c| c.to_le_bytes()));
            out.extend([128, 255, 128, 255, 128, 128, 255, 0, 255, 128, 128, 0]);
            out.extend([0xFF, 0xFF, 0xFF, 0xFF, 0, 0, 0, 0]);
        }
        out
    };
    let mut data = Vec::with_capacity(24 * 32);
    data.extend(quad_verts(-2.5, 0.0, 0.0, 2.5, 1.0));
    data.extend(quad_verts(0.0, 2.5, 0.0, 2.5, 1.0));
    data.extend(quad_verts(-2.5, 0.0, -2.5, 0.0, 1.0));
    data.extend(quad_verts(0.0, 2.5, -2.5, 0.0, 1.0));
    // Farther full-view magenta quad (`z = 2.0`, drawn after `0..4`) and closer
    // back-facing cyan quad (`z = 0.5`, counter-clockwise): direct-to-layer
    // depth testing occludes the former and unflipped `FrontFace::Cw` culling
    // rejects the latter.
    data.extend(quad_verts(-2.5, 2.5, -2.5, 2.5, 2.0));
    data.extend(quad_verts(2.5, -2.5, -2.5, 2.5, 0.5));
    let geom = LevelGeom {
        header: None,
        vertex_buffers: vec![VertexBuffer {
            elements: Layout::VertexLit.elements(),
            layout: Some(Layout::VertexLit),
            stride: 32,
            vertex_count: 24,
            data,
        }],
        index_buffers: vec![vec![0, 1, 2, 0, 2, 3]],
        progressive_meshes: Vec::new(),
    };
    with_gpu(|gpu| {
        let r = gpu.renderer();
        let colours = [
            r.create_rgba_texture(1, 1, &[255, 0, 0, 255]),
            r.create_rgba_texture(1, 1, &[0, 255, 0, 255]),
            r.create_rgba_texture(1, 1, &[0, 0, 255, 255]),
            r.create_rgba_texture(1, 1, &[255, 255, 0, 255]),
            r.create_rgba_texture(1, 1, &[255, 0, 255, 255]),
            r.create_rgba_texture(1, 1, &[0, 255, 255, 255]),
        ];
        let surfaces: Vec<Surface<volya_engine::render::Texture>> = colours
            .into_iter()
            .map(|tex| Surface {
                program: Program::SelfLight,
                blend: Blend::Off,
                depth_write: true,
                fog: false,
                alpha_ref: None,
                detail_scale: None,
                priority: 1,
                strict: false,
                object_lod: true,
                textures: [Some(tex), None, None, None],
                env: None,
                light: None,
            })
            .collect();
        let draws: Vec<WorldDraw> = (0..6)
            .map(|i| WorldDraw {
                surface: i,
                vertex_buffer: 0,
                first_vertex: i * 4,
                index_buffer: 0,
                first_index: 0,
                index_count: 6,
                transform: identity,
                sphere: [0.0, 0.0, 1.0, 10.0],
                tree: None,
                object: None,
                windows: [0, 0],
                kept: None,
            })
            .collect();
        let world = r
            .create_world(&geom, &surfaces, &draws, None)
            .map_err(error)?;
        let (n, z) = (0.1, 100.0);
        let mut projection = identity;
        projection[2] = [0.0, 0.0, z / (z - n), 1.0];
        projection[3] = [0.0, 0.0, -n * z / (z - n), 0.0];
        gpu.list = DrawList {
            world: Some(WorldFrame {
                world,
                view: identity,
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
                sky: None,
                clear: [0.0; 3],
                particles: Vec::new(),
                lights: Vec::new(),
                presentation: Default::default(),
                effects: Some(ScreenEffects::identity()),
                details: None,
                billboards: None,
                projected: None,
                filtering: Default::default(),
                geometry_lod: 1.0,
                drawn: None,
                stereo: None,
                first_person: None,
            }),
            ..Default::default()
        };
        gpu.video = None;
        gpu.dirty = true;
        Ok(json!({}))
    })
}
