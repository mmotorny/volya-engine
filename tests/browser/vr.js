// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

// WebXR (`immersive-vr`) browser suite (#1288, #1295, #1304, #1305, #1306, #1308, #1310, #1319, #1265, #1266, #1299):
// Home's symmetric Play button with subtle mode icon, This screen / VR radios
// (`volya-engine.launch-mode`) and synchronous `requestSession`, Settings VR
// Player height (`150 – 210 cm`, default `165 cm` -> `1.53 m` eye),
// Resolution scale (`50% – 200%`, default `100%`) and Foveated rendering
// (`Off` `0` / `Low` `0.25` default / `Medium` `0.5` / `High` `1.0`) controls
// with hybrid WebXR + offscreen supersampling and live `XRWebGLLayer.fixedFoveation`,
// stationary `local` reference space, stereo `1.6 m × 1.2 m` world-space UI
// quad + 3D controller ray in `XRWebGLLayer.framebuffer`, head-turn UI
// re-anchoring and ray-driven `on_screen_keyboard`, Quest Touch `xr-standard`
// controller mapping (hysteresis and Left Grip chord), seated standing-eye /
// sprint / B-crouch / unclamped 1:1 3D head translation / 30° snap-turn
// locomotion, and `XRSession` `visibilitychange` / `end`.

import { assert, assertEqual } from "./harness.js";

const base = location.pathname.slice(0, location.pathname.indexOf("/__test/") + 1);
const view = () => document.getElementById("view");
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

async function until(ok, what, ms = 5000) {
  const end = performance.now() + ms;
  while (!(await ok())) {
    assert(performance.now() < end, what);
    await sleep(15);
  }
}

/** Standard OpenGL column-major off-axis frustum (`XRView.projectionMatrix`). */
function glFrustum(l, r, d, u, n = 0.1, f = 100.0) {
  const w = r - l;
  const h = u - d;
  const depth = f - n;
  return new Float32Array([
    2 / w, 0, 0, 0,
    0, 2 / h, 0, 0,
    (r + l) / w, (u + d) / h, -(f + n) / depth, -1,
    0, 0, (-2 * f * n) / depth, 0,
  ]);
}

/**
 * Unit quaternion rotating around WebXR `+y` by `yawRad` (`-pi/2` turns 90° right
 * to face `+x`), and shortest-arc quaternion aiming WebXR `-z` from `origin` to `target`.
 */
function yawQuat(yawRad) {
  const h = yawRad * 0.5;
  return { x: 0, y: Math.sin(h), z: 0, w: Math.cos(h) };
}

function aimRayAt(origin, target) {
  let dx = target[0] - origin[0];
  let dy = target[1] - origin[1];
  let dz = target[2] - origin[2];
  const len = Math.hypot(dx, dy, dz) || 1;
  dx /= len;
  dy /= len;
  dz /= len;
  if (dz > 0.999999) return { x: 0, y: 1, z: 0, w: 0 };
  const qx = dy;
  const qy = -dx;
  const qz = 0;
  const qw = 1 - dz;
  const qlen = Math.hypot(qx, qy, qz, qw) || 1;
  return { x: qx / qlen, y: qy / qlen, z: qz / qlen, w: qw / qlen };
}

function makeButton(pressed = false, value = pressed ? 1 : 0) {
  return { pressed, touched: pressed || value > 0, value };
}

function makeController(handedness, origin = [0, -0.35, 0], target = [0, 0, -1.8]) {
  return {
    handedness,
    targetRayMode: "tracked-pointer",
    targetRaySpace: { kind: "ray", handedness },
    gripSpace: { kind: "grip", handedness },
    rayPosition: { x: origin[0], y: origin[1], z: origin[2] },
    rayOrientation: aimRayAt(origin, target),
    gamepad: {
      mapping: "xr-standard",
      axes: [0, 0, 0, 0],
      buttons: [
        makeButton(), // 0: trigger
        makeButton(), // 1: squeeze / grip
        makeButton(), // 2: placeholder / touchpad
        makeButton(), // 3: thumbstick click (L3 / R3)
        makeButton(), // 4: X / A
        makeButton(), // 5: Y / B
      ],
    },
    aimAt(orig, tgt) {
      this.rayPosition = { x: orig[0], y: orig[1], z: orig[2] };
      this.rayOrientation = aimRayAt(orig, tgt);
    },
  };
}

/**
 * Installs a standards-faithful mock `navigator.xr` + `XRWebGLLayer` backed by
 * a real `1024 × 512` WebGL 2 framebuffer on the engine's context.
 */
function installMockWebXR(config = {}) {
  const state = {
    supported: config.supported ?? true,
    layers: config.layers ?? false,
    enabledFeatures: config.enabledFeatures ?? null,
    viewerX: config.viewerX ?? 0,
    viewerY: config.viewerY ?? 0,
    viewerZ: config.viewerZ ?? 0,
    viewerYaw: config.viewerYaw ?? 0,
    nativeScaleFactor: "nativeScaleFactor" in config ? config.nativeScaleFactor : 1.25,
    nativeProjectionScaleFactor:
      "nativeProjectionScaleFactor" in config ? config.nativeProjectionScaleFactor : undefined,
    baseEyeWidth: config.baseEyeWidth ?? null,
    baseEyeHeight: config.baseEyeHeight ?? null,
    foveationMode: config.foveationMode ?? "writable",
    nativeScaleQueries: [],
    projNativeScaleQueries: [],
    layerInits: [],
    projLayerInits: [],
    bindingSessions: [],
    failFirstLayerCompat: false,
    failFirstBindingCompat: false,
    throwCreateProjectionLayer: false,
    maxProjScaleFactor: null,
    reverseViewsOrder: false,
    requests: [],
    lastLayer: null,
    lastProjLayer: null,
    lastSession: null,
    lastReferenceSpace: null,
    nextSessionFactory: null,
    left: makeController("left", [-0.25, -0.40, -0.1], [-0.4, 0.0, -1.8]),
    right: makeController("right", [0.35, -0.55, -0.1], [0.0, 0.0, -1.8]),
  };

  class MockXRWebGLLayer {
    static getNativeFramebufferScaleFactor(session) {
      state.nativeScaleQueries.push(session);
      if (typeof state.nativeScaleFactor === "function") {
        return state.nativeScaleFactor(session);
      }
      return state.nativeScaleFactor;
    }

    constructor(session, gl, options = {}) {
      state.layerInits.push({ ...options });
      if (state.failFirstLayerCompat) {
        state.failFirstLayerCompat = false;
        throw new DOMException("Context not XR compatible", "InvalidStateError");
      }
      this.session = session;
      this.gl = gl;
      this.options = options;
      const scale = options.framebufferScaleFactor ?? 1;
      this.eyeWidth = state.baseEyeWidth ? Math.round(state.baseEyeWidth * scale) : 512;
      this.eyeHeight = state.baseEyeHeight ? Math.round(state.baseEyeHeight * scale) : 512;
      this.framebufferWidth = this.eyeWidth * 2;
      this.framebufferHeight = this.eyeHeight;
      if (state.foveationMode === "readonly") {
        Object.defineProperty(this, "fixedFoveation", {
          configurable: true,
          enumerable: true,
          get: () => null,
        });
      } else if (state.foveationMode !== "unsupported") {
        this.fixedFoveation = 0;
      }

      let tex = null;
      let depthRb = null;
      let fb = { mockFramebuffer: true };
      if (typeof gl?.createTexture === "function") {
        // Save and restore WebGL bindings so `Gl`'s state cache stays untouched.
        const prevDrawFb = gl.getParameter(gl.DRAW_FRAMEBUFFER_BINDING);
        const prevTex = gl.getParameter(gl.TEXTURE_BINDING_2D);
        const prevRb = gl.getParameter(gl.RENDERBUFFER_BINDING);
        tex = gl.createTexture();
        gl.bindTexture(gl.TEXTURE_2D, tex);
        gl.texStorage2D(gl.TEXTURE_2D, 1, gl.RGBA8, this.framebufferWidth, this.framebufferHeight);
        fb = gl.createFramebuffer();
        gl.bindFramebuffer(gl.DRAW_FRAMEBUFFER, fb);
        gl.framebufferTexture2D(gl.DRAW_FRAMEBUFFER, gl.COLOR_ATTACHMENT0, gl.TEXTURE_2D, tex, 0);
        if (options.depth) {
          depthRb = gl.createRenderbuffer();
          gl.bindRenderbuffer(gl.RENDERBUFFER, depthRb);
          gl.renderbufferStorage(
            gl.RENDERBUFFER,
            gl.DEPTH_COMPONENT24,
            this.framebufferWidth,
            this.framebufferHeight,
          );
          gl.framebufferRenderbuffer(
            gl.DRAW_FRAMEBUFFER,
            gl.DEPTH_ATTACHMENT,
            gl.RENDERBUFFER,
            depthRb,
          );
        }
        gl.bindRenderbuffer(gl.RENDERBUFFER, prevRb);
        gl.bindFramebuffer(gl.DRAW_FRAMEBUFFER, prevDrawFb);
        gl.bindTexture(gl.TEXTURE_2D, prevTex);
      }

      this.colorTexture = tex;
      this.depthRenderbuffer = depthRb;
      this.framebuffer = fb;
      state.lastLayer = this;
    }

    getViewport(xrView) {
      const { eyeWidth: w, eyeHeight: h } = this;
      if (xrView.eye === "left") return { x: 0, y: 0, width: w, height: h };
      return { x: w, y: 0, width: w, height: h };
    }

    readPixels() {
      const { gl, framebuffer, framebufferWidth: w, framebufferHeight: h } = this;
      const prevReadFb = gl.getParameter(gl.READ_FRAMEBUFFER_BINDING);
      gl.bindFramebuffer(gl.READ_FRAMEBUFFER, framebuffer);
      const out = new Uint8Array(w * h * 4);
      gl.readPixels(0, 0, w, h, gl.RGBA, gl.UNSIGNED_BYTE, out);
      gl.bindFramebuffer(gl.READ_FRAMEBUFFER, prevReadFb);
      return out;
    }
  }

  class MockXRWebGLBinding {
    constructor(session, gl) {
      state.bindingSessions.push(session);
      if (state.failFirstBindingCompat) {
        state.failFirstBindingCompat = false;
        throw new DOMException("Context not XR compatible", "InvalidStateError");
      }
      this.session = session;
      this.gl = gl;
    }

    get nativeProjectionScaleFactor() {
      state.projNativeScaleQueries.push(this.session);
      if (typeof state.nativeProjectionScaleFactor === "function") {
        return state.nativeProjectionScaleFactor(this.session);
      }
      return state.nativeProjectionScaleFactor;
    }

    createProjectionLayer(options = {}) {
      state.projLayerInits.push({ ...options });
      if (state.throwCreateProjectionLayer) {
        throw new DOMException("texture-array unsupported", "NotSupportedError");
      }
      const scale = options.scaleFactor ?? 1;
      if (state.maxProjScaleFactor !== null && scale > state.maxProjScaleFactor + 1e-6) {
        throw new DOMException("scaleFactor exceeds runtime limit", "NotSupportedError");
      }
      const eyeWidth = state.baseEyeWidth ? Math.round(state.baseEyeWidth * scale) : 512;
      const eyeHeight = state.baseEyeHeight ? Math.round(state.baseEyeHeight * scale) : 512;
      const gl = this.gl;
      let tex = { mockArrayTexture: true, eyeWidth, eyeHeight };
      if (typeof gl?.createTexture === "function" && typeof gl?.texStorage3D === "function") {
        const prevTexArray = gl.getParameter(gl.TEXTURE_BINDING_2D_ARRAY);
        tex = gl.createTexture();
        gl.bindTexture(gl.TEXTURE_2D_ARRAY, tex);
        gl.texStorage3D(gl.TEXTURE_2D_ARRAY, 1, gl.RGBA8, eyeWidth, eyeHeight, 2);
        gl.bindTexture(gl.TEXTURE_2D_ARRAY, prevTexArray);
      }
      const projLayer = {
        options: { ...options },
        eyeWidth,
        eyeHeight,
        framebufferWidth: eyeWidth * 2,
        framebufferHeight: eyeHeight,
        colorTexture: tex,
        readPixels() {
          const prevReadFb = gl.getParameter(gl.READ_FRAMEBUFFER_BINDING);
          const readFb = gl.createFramebuffer();
          gl.bindFramebuffer(gl.READ_FRAMEBUFFER, readFb);
          const stitched = new Uint8Array(eyeWidth * 2 * eyeHeight * 4);
          const layerBuf = new Uint8Array(eyeWidth * eyeHeight * 4);
          for (let layerIdx = 0; layerIdx < 2; layerIdx += 1) {
            gl.framebufferTextureLayer(
              gl.READ_FRAMEBUFFER,
              gl.COLOR_ATTACHMENT0,
              tex,
              0,
              layerIdx,
            );
            gl.readPixels(0, 0, eyeWidth, eyeHeight, gl.RGBA, gl.UNSIGNED_BYTE, layerBuf);
            for (let y = 0; y < eyeHeight; y += 1) {
              const src = y * eyeWidth * 4;
              const dst = (y * eyeWidth * 2 + layerIdx * eyeWidth) * 4;
              stitched.set(layerBuf.subarray(src, src + eyeWidth * 4), dst);
            }
          }
          gl.bindFramebuffer(gl.READ_FRAMEBUFFER, prevReadFb);
          gl.deleteFramebuffer(readFb);
          return stitched;
        },
      };
      if (state.foveationMode === "readonly") {
        Object.defineProperty(projLayer, "fixedFoveation", {
          configurable: true,
          enumerable: true,
          get: () => null,
        });
      } else if (state.foveationMode !== "unsupported") {
        projLayer.fixedFoveation = 0;
      }
      state.lastProjLayer = projLayer;
      return projLayer;
    }

    getViewSubImage(projLayer, xrView) {
      return {
        colorTexture: projLayer.colorTexture,
        viewport: { x: 0, y: 0, width: projLayer.eyeWidth, height: projLayer.eyeHeight },
        imageIndex: xrView.eye === "right" ? 1 : 0,
      };
    }
  }

  class MockXRSession extends EventTarget {
    constructor() {
      super();
      this.visibilityState = "visible";
      this.renderState = {};
      this.ended = false;
      if (state.enabledFeatures !== null) {
        this.enabledFeatures = state.enabledFeatures;
      }
      this.inputSources = [state.left, state.right];
      this._rafId = 0;
      this._callbacks = new Map();
    }

    updateRenderState(patch) {
      this.renderState = { ...this.renderState, ...patch };
    }

    async requestReferenceSpace(type) {
      if (type !== "local") {
        throw new DOMException(`${type} unsupported`, "NotSupportedError");
      }
      const space = new EventTarget();
      space.type = type;
      state.lastReferenceSpace = space;
      return space;
    }

    requestAnimationFrame(cb) {
      const id = ++this._rafId;
      this._callbacks.set(id, cb);
      return id;
    }

    cancelAnimationFrame(id) {
      this._callbacks.delete(id);
    }

    stepFrame(timeMs) {
      const pending = [...this._callbacks.entries()];
      this._callbacks.clear();
      const leftProj = glFrustum(-1.1, 0.9, -1.0, 1.0);
      const rightProj = glFrustum(-0.9, 1.1, -1.0, 1.0);
      const { viewerX: x, viewerY: y, viewerZ: z, viewerYaw: yaw } = state;
      const headRot = yawQuat(yaw);
      // Right vector of `Ry(yaw)` in right-handed WebXR is `(cos(yaw), 0, -sin(yaw))`.
      const rx = Math.cos(yaw) * 0.032;
      const rz = -Math.sin(yaw) * 0.032;
      const views = [
        {
          eye: "left",
          projectionMatrix: leftProj,
          transform: {
            position: { x: x - rx, y, z: z - rz, w: 1 },
            orientation: { ...headRot },
          },
        },
        {
          eye: "right",
          projectionMatrix: rightProj,
          transform: {
            position: { x: x + rx, y, z: z + rz, w: 1 },
            orientation: { ...headRot },
          },
        },
      ];
      if (state.reverseViewsOrder) views.reverse();
      const xrFrame = {
        session: this,
        getViewerPose: () => ({
          transform: {
            position: { x, y, z, w: 1 },
            orientation: { ...headRot },
          },
          views,
        }),
        getPose: (space) => {
          const ctrl = space.handedness === "left" ? state.left : state.right;
          return {
            transform: {
              position: { ...ctrl.rayPosition, w: 1 },
              orientation: { ...ctrl.rayOrientation },
            },
          };
        },
      };
      for (const [, cb] of pending) cb(timeMs, xrFrame);
    }

    async end() {
      if (this.ended) return;
      this.ended = true;
      this._callbacks.clear();
      this.dispatchEvent(new Event("end"));
    }
  }

  const xr = {
    async isSessionSupported(mode) {
      return Boolean(state.supported && mode === "immersive-vr");
    },
    requestSession(mode, options) {
      state.requests.push({ mode, options });
      if (state.nextSessionFactory) return state.nextSessionFactory(mode, options);
      const s = new MockXRSession();
      state.lastSession = s;
      return Promise.resolve(s);
    },
  };

  globalThis.XRWebGLLayer = MockXRWebGLLayer;
  if (state.layers) {
    globalThis.XRWebGLBinding = MockXRWebGLBinding;
  } else {
    delete globalThis.XRWebGLBinding;
  }
  Object.defineProperty(navigator, "xr", {
    configurable: true,
    value: xr,
  });
  return { state, MockXRSession };
}

function pixelAt(rgba, width, x, y) {
  const i = (y * width + x) * 4;
  return [rgba[i], rgba[i + 1], rgba[i + 2], rgba[i + 3]];
}

const inputState = () => volya.call("input_state");

async function actionsSince(before) {
  const after = await inputState();
  return {
    after,
    actions: after.recent
      .filter((a) => a.seq > before.count)
      .map((a) => (a.action === "cursor" ? "cursor" : `${a.action} ${a.control}${a.double ? " double" : ""}`)),
  };
}

export const tests = {
  "Home offers symmetric Play button with subtle mode icon, This screen / VR radios, localStorage persistence, and synchronous requestSession": async () => {
    const { LAUNCH_MODE_KEY, screens } = await import(`${base}game-ui.js`);
    const visibleButtons = () =>
      [...document.querySelectorAll("#game .panel.ready button")].filter((b) => !b.closest("[hidden]"));

    localStorage.removeItem(LAUNCH_MODE_KEY);
    delete globalThis.volyaLaunchMode;
    try {
      // Without WebXR support (absent or `isSessionSupported` false), Home renders plain Play
      // with NO `.play-mode-icon` and NO `.play-split` / `.play-menu`.
      for (const unsupported of [undefined, { supported: false }]) {
        if (!unsupported) {
          Object.defineProperty(navigator, "xr", { configurable: true, value: undefined });
        } else {
          installMockWebXR(unsupported);
        }
        await screens.showHome({ imported: true });
        assertEqual(
          visibleButtons().map((b) => [b.textContent, b.className]),
          [["Play", "primary play"]],
          "Home without WebXR",
        );
        assert(!document.querySelector("#game .play-mode-icon"), "no mode icon without WebXR");
        assert(!document.querySelector("#game .play-split"), "no split control without WebXR");
        assert(!document.querySelector("#game .play-menu"), "no launch mode menu without WebXR");
      }

      // With `immersive-vr` supported, Home defaults to VR mode (even when localStorage holds an
      // unrecognized value) and renders symmetric `Play` + `.play-mode-icon[data-mode="vr"]` + chevron.
      localStorage.setItem(LAUNCH_MODE_KEY, "unrecognized");
      const { state } = installMockWebXR({ supported: true });
      await screens.showHome({ imported: true });

      let split = document.querySelector("#game .panel.ready .play-split");
      assert(split, "split hero control rendered");
      assertEqual(
        visibleButtons().map((b) => [b.textContent, b.className, b.getAttribute("aria-label")]),
        [
          ["Play", "primary play", null],
          ["", "primary play-more", "Launch mode"],
        ],
        "Home VR closed split buttons",
      );
      let [play, playMore] = visibleButtons();
      let modeIcon = play.querySelector(".play-mode-icon");
      assert(modeIcon, "Play has subtle inline mode icon");
      assertEqual(modeIcon.dataset.mode, "vr", "defaults to vr mode icon");
      assertEqual(modeIcon.getAttribute("aria-hidden"), "true", "mode icon aria-hidden");
      assertEqual(modeIcon.querySelector("svg")?.getAttribute("width"), "16", "16x16 SVG width");
      assertEqual(modeIcon.querySelector("svg")?.getAttribute("height"), "16", "16x16 SVG height");
      const vrIconPath = modeIcon.innerHTML;

      let playMenu = split.querySelector(".play-menu");
      assert(playMenu && playMenu.hidden, "dropdown menu starts hidden");
      assertEqual(playMenu.getAttribute("role"), "radiogroup", "radiogroup role");
      assertEqual(playMore.getAttribute("aria-expanded"), "false", "aria-expanded closed");

      let options = [...playMenu.querySelectorAll("label.play-mode-option")];
      assertEqual(
        options.map((opt) => {
          const input = opt.querySelector('input[type="radio"][name="launch-mode"]');
          return [opt.textContent, input?.value, input?.checked];
        }),
        [
          ["This screen", "screen", false],
          ["VR", "vr", true],
        ],
        "symmetric This screen and VR radio options in order",
      );

      const splitRect = split.getBoundingClientRect();
      const moreRect = playMore.getBoundingClientRect();
      assert(Math.abs(splitRect.height - 64) <= 2, `split height ${splitRect.height}`);
      assert(moreRect.width >= 44 && Math.abs(moreRect.height - splitRect.height) <= 1, "chevron tap target");

      // Clicking the chevron opens the menu beneath `.play-split` without layout shift;
      // ArrowDown focuses the checked radio, Escape closes and refocuses chevron, and outside click closes.
      const topBefore = split.getBoundingClientRect().top;
      playMore.click();
      assert(!playMenu.hidden, "chevron opened menu");
      assertEqual(playMore.getAttribute("aria-expanded"), "true", "aria-expanded open");
      assertEqual(split.getBoundingClientRect().top, topBefore, "no layout shift when opening menu");
      const menuRect = playMenu.getBoundingClientRect();
      assert(
        menuRect.top >= splitRect.bottom && menuRect.bottom <= window.innerHeight,
        "menu sits cleanly beneath split button without clipping",
      );
      for (const opt of options) {
        assert(opt.getBoundingClientRect().height >= 44 - 1, "comfortable radio tap target");
      }

      document.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true }));
      assert(playMenu.hidden, "Escape closed menu");
      assertEqual(playMore.getAttribute("aria-expanded"), "false", "aria-expanded after Escape");
      assertEqual(document.activeElement, playMore, "Escape returned focus to chevron");

      playMore.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowDown", bubbles: true, cancelable: true }));
      assert(!playMenu.hidden, "ArrowDown opened menu");
      assertEqual(document.activeElement, options[1].querySelector("input"), "ArrowDown focused checked VR radio");

      document.querySelector("#game .game-title").click();
      assert(playMenu.hidden, "outside click closed menu");
      assertEqual(playMore.getAttribute("aria-expanded"), "false", "aria-expanded after outside click");

      // Selecting "This screen" persists to `localStorage`, updates `.play-mode-icon` to `data-mode="screen"`,
      // closes `.play-menu`, and survives re-rendering Home (unless overridden by `volyaLaunchMode`).
      playMore.click();
      assert(!playMenu.hidden, "menu open before selecting This screen");
      options[0].click();
      assert(playMenu.hidden, "selecting This screen closed menu");
      assertEqual(playMore.getAttribute("aria-expanded"), "false", "aria-expanded after selecting This screen");
      assertEqual(localStorage.getItem(LAUNCH_MODE_KEY), "screen", "screen mode persisted to localStorage");
      assertEqual(play.textContent, "Play", "primary label stays Play");
      assertEqual(play.querySelector(".play-mode-icon")?.dataset.mode, "screen", "icon switched to screen");
      assert(play.querySelector(".play-mode-icon").innerHTML !== vrIconPath, "screen SVG differs from VR headset SVG");
      assertEqual(
        options.map((opt) => opt.querySelector("input").checked),
        [true, false],
        "This screen radio checked",
      );

      // `volyaLaunchMode` override applies without overwriting `localStorage`.
      globalThis.volyaLaunchMode = "vr";
      await screens.showHome({ imported: true });
      assertEqual(document.querySelector("#game .play-mode-icon")?.dataset.mode, "vr", "volyaLaunchMode override applied");
      assertEqual(localStorage.getItem(LAUNCH_MODE_KEY), "screen", "localStorage untouched under override");
      delete globalThis.volyaLaunchMode;

      // Re-render Home: persisted `"screen"` mode restores from `localStorage`.
      await screens.showHome({ imported: true });
      split = document.querySelector("#game .panel.ready .play-split");
      [play, playMore] = visibleButtons();
      playMenu = split.querySelector(".play-menu");
      options = [...playMenu.querySelectorAll("label.play-mode-option")];
      assertEqual(play.querySelector(".play-mode-icon")?.dataset.mode, "screen", "persisted screen mode restored");
      assertEqual(
        options.map((opt) => opt.querySelector("input").checked),
        [true, false],
        "persisted This screen radio checked",
      );

      // Clicking `Play` in `"screen"` mode disables controls with "Starting…" and launches flat 2D
      // without calling `requestSession`, restoring `Play` + screen icon afterwards.
      state.requests.length = 0;
      const problem = document.querySelector("#game .callout.problem");
      play.click();
      assert(
        play.disabled && playMore.disabled && options.every((opt) => opt.querySelector("input").disabled),
        "split control and radios disabled while launching flat 2D",
      );
      assertEqual(play.textContent, "Starting…", "Starting… label during flat launch");
      assertEqual(state.requests.length, 0, "This screen mode did not call requestSession");

      await until(() => !play.disabled, "split control re-enabled after flat launch attempt");
      assert(!playMore.disabled && options.every((opt) => !opt.querySelector("input").disabled), "controls re-enabled");
      assertEqual(play.textContent, "Play", "Play label restored after flat launch");
      assertEqual(play.querySelector(".play-mode-icon")?.dataset.mode, "screen", "screen icon restored after flat launch");
      assertEqual(state.requests.length, 0, "no XRSession requested on flat launch");
      assertEqual(volya.xr.isActive(), false, "XR stayed inactive on flat launch");
      assertEqual(problem.querySelector("strong")?.textContent, "The game couldn't start", "flat launch ran");

      // Switching back to "VR" persists `"vr"`, switches `.play-mode-icon` to `data-mode="vr"`,
      // and clicking `Play` synchronously calls `requestSession("immersive-vr")`.
      playMore.click();
      options[1].click();
      assert(playMenu.hidden, "selecting VR closed menu");
      assertEqual(localStorage.getItem(LAUNCH_MODE_KEY), "vr", "vr mode persisted to localStorage");
      assertEqual(play.querySelector(".play-mode-icon")?.dataset.mode, "vr", "icon switched back to vr");

      // Refused XR session shows "VR couldn't start" without falling back to flat 2D.
      let rejectPending;
      let calledDuringDispatch = false;
      let dispatching = false;
      state.nextSessionFactory = () => {
        calledDuringDispatch = dispatching;
        return new Promise((_, reject) => {
          rejectPending = reject;
        });
      };
      dispatching = true;
      play.click();
      dispatching = false;

      assertEqual(calledDuringDispatch, true, "requestSession called synchronously inside click");
      assertEqual(state.requests.length, 1, "one session request");
      assertEqual(state.requests[0].mode, "immersive-vr", "session mode");
      assertEqual(
        state.requests[0].options,
        { optionalFeatures: ["layers"] },
        "requests optional WebXR layers without floor space",
      );
      assert(
        play.disabled && playMore.disabled && options.every((opt) => opt.querySelector("input").disabled),
        "split segments and radios disabled while starting VR",
      );
      assertEqual(play.textContent, "Starting…", "starting label");
      assert(problem.hidden, "prior problem callout hidden while starting");

      rejectPending(new Error("Headset disconnected"));
      await until(() => !play.disabled, "buttons re-enabled after rejection");
      assert(!playMore.disabled, "chevron re-enabled");
      assertEqual(play.textContent, "Play", "Play label restored");
      assertEqual(play.querySelector(".play-mode-icon")?.dataset.mode, "vr", "vr icon restored");
      assert(problem && !problem.hidden, "problem callout shown");
      assertEqual(problem.querySelector("strong")?.textContent, "VR couldn't start", "problem title");
      assertEqual(
        problem.querySelector("span")?.textContent,
        "The browser reported: Headset disconnected.",
        "problem detail",
      );
      assertEqual((await inputState()).capture, false, "did not fall back to flat 2D");

      // When `requestSession` succeeds, `Play` enters XR (`XRWebGLLayer` created) and calls `launch`,
      // ending the XRSession cleanly when `launch` fails (no game files imported).
      state.nextSessionFactory = null;
      state.lastLayer = null;
      play.click();
      await until(() => state.lastSession?.ended === true && !play.disabled, "session ended on launch failure");
      assert(state.lastLayer !== null, "entered XRSession before launch");
      assertEqual(volya.xr.isActive(), false, "XR inactive after launch failure");
      assertEqual(problem.querySelector("strong")?.textContent, "The game couldn't start", "launch failure title");

      // UX audit board Home VR states (`home-vr`, `home-vr-screen`, `home-vr-menu`,
      // `home-vr-starting`, `home-vr-failed`) stay deterministic even when `localStorage` holds `"screen"`.
      localStorage.setItem(LAUNCH_MODE_KEY, "screen");
      const checkUxState = async (stateId, verify) => {
        const frame = Object.assign(document.createElement("iframe"), { width: 1280, height: 800 });
        frame.style.cssText = "position: fixed; left: -5000px; top: 0";
        frame.src = `${base}ux-audit/frame.html#desktop/${stateId}`;
        document.body.append(frame);
        try {
          await until(
            () => frame.contentDocument?.documentElement?.dataset.ready === "true",
            `ux-audit ${stateId} ready`,
          );
          verify(frame.contentDocument);
        } finally {
          frame.remove();
        }
      };
      await checkUxState("home-vr", (doc) => {
        assertEqual(doc.querySelector("#game button.play")?.textContent, "Play", "home-vr Play");
        assertEqual(doc.querySelector("#game .play-mode-icon")?.dataset.mode, "vr", "home-vr icon");
        assert(doc.querySelector("#game .play-menu")?.hidden, "home-vr menu closed");
      });
      await checkUxState("home-vr-screen", (doc) => {
        assertEqual(doc.querySelector("#game button.play")?.textContent, "Play", "home-vr-screen Play");
        assertEqual(doc.querySelector("#game .play-mode-icon")?.dataset.mode, "screen", "home-vr-screen icon");
      });
      await checkUxState("home-vr-menu", (doc) => {
        const menu = doc.querySelector("#game .play-menu");
        assert(menu && !menu.hidden, "home-vr-menu open");
        assertEqual(
          [...menu.querySelectorAll("label.play-mode-option")].map((l) => [
            l.textContent,
            l.querySelector("input")?.checked,
          ]),
          [
            ["This screen", false],
            ["VR", true],
          ],
          "home-vr-menu radios",
        );
      });
      await checkUxState("home-vr-starting", (doc) => {
        const btn = doc.querySelector("#game button.play");
        assert(btn?.disabled && btn.textContent === "Starting…", "home-vr-starting disabled Starting…");
      });
      await checkUxState("home-vr-failed", (doc) => {
        assertEqual(
          doc.querySelector("#game .callout.problem strong")?.textContent,
          "VR couldn't start",
          "home-vr-failed callout",
        );
      });
    } finally {
      localStorage.removeItem(LAUNCH_MODE_KEY);
      delete globalThis.volyaLaunchMode;
    }
  },

  "stereo 1.6 m × 1.2 m world-space UI quad and 3D controller ray render into XRWebGLLayer": async () => {
    const { state } = installMockWebXR({ supported: true });
    await volya.call("debug_draw_pattern");
    await volya.call("debug_cursor_shown", { on: false });

    const session = await volya.xr.enter();
    try {
      assert(volya.xr.isActive(), "XR active");
      const layer = state.lastLayer;
      assert(layer, "XRWebGLLayer created");
      assertEqual(
        layer.options,
        { antialias: false, depth: true, stencil: false, framebufferScaleFactor: 1.25 },
        "XRWebGLLayer options",
      );
      assert(
        state.nativeScaleQueries.length === 1 && state.nativeScaleQueries[0] === session,
        "queried getNativeFramebufferScaleFactor(session)",
      );
      assertEqual(layer.fixedFoveation, 0.25, "default fixedFoveation (Low)");
      assertEqual(state.lastReferenceSpace?.type, "local", "stationary local reference space");

      let t = 100;
      session.stepFrame((t += 16));
      assertEqual(
        (await volya.call("level_stats")).xr_ui_target,
        [[1600, 1200], 11],
        "1600x1200 11-mip world-space UI target allocated",
      );
      const pixels = layer.readPixels();

      // Black surround outside the 1.6 m × 1.2 m quad in both eye viewports.
      for (const [x, y, label] of [
        [30, 256, "left outer surround"],
        [256, 50, "left bottom surround"],
        [256, 460, "left top surround"],
        [512 + 30, 256, "right inner surround"],
        [512 + 256, 50, "right bottom surround"],
        [512 + 256, 460, "right top surround"],
      ]) {
        assertEqual(pixelAt(pixels, 1024, x, y), [0, 0, 0, 255], label);
      }

      // Upright, unmirrored 4-quadrant colours in both left and right eyes
      // (`y` in WebGL framebuffer is bottom-up: `300` is upper half, `210` is lower half).
      assertEqual(pixelAt(pixels, 1024, 230, 300), [255, 0, 0, 255], "left eye top-left red");
      assertEqual(pixelAt(pixels, 1024, 340, 300), [0, 255, 0, 255], "left eye top-right green");
      assertEqual(pixelAt(pixels, 1024, 230, 210), [0, 0, 255, 255], "left eye bottom-left blue");
      assertEqual(pixelAt(pixels, 1024, 340, 210), [255, 255, 0, 255], "left eye bottom-right yellow");

      assertEqual(pixelAt(pixels, 1024, 512 + 170, 300), [255, 0, 0, 255], "right eye top-left red");
      assertEqual(pixelAt(pixels, 1024, 512 + 280, 300), [0, 255, 0, 255], "right eye top-right green");
      assertEqual(pixelAt(pixels, 1024, 512 + 170, 210), [0, 0, 255, 255], "right eye bottom-left blue");
      assertEqual(pixelAt(pixels, 1024, 512 + 280, 210), [255, 255, 0, 255], "right eye bottom-right yellow");

      // Measure horizontal seam (`red` → `green` at `y = 300`) in each 512-px eye viewport:
      // 64 mm IPD + asymmetric frusta shift left eye's projection right of right eye's.
      const findSeam = (xOffset) => {
        for (let lx = 150; lx < 420; lx++) {
          const [r, g] = pixelAt(pixels, 1024, xOffset + lx, 300);
          if (g > r) return lx;
        }
        return -1;
      };
      const leftSeam = findSeam(0);
      const rightSeam = findSeam(512);
      assert(
        leftSeam > rightSeam + 40,
        `stereo disparity: left seam ${leftSeam} px vs right seam ${rightSeam} px`,
      );

      // Count non-black pixels in the lower surround (`y = 60..150`) before enabling cursor ray.
      const countBeamPixels = (buf, xOffset) => {
        let count = 0;
        for (let y = 60; y <= 150; y += 2) {
          for (let lx = 100; lx < 480; lx += 1) {
            const [, g, b] = pixelAt(buf, 1024, xOffset + lx, y);
            if (b > 140 && g > 100) count++;
          }
        }
        return count;
      };
      assertEqual(countBeamPixels(pixels, 0), 0, "no ray beam when cursor hidden (left)");
      assertEqual(countBeamPixels(pixels, 512), 0, "no ray beam when cursor hidden (right)");

      // Turn `cursor_shown` on: 3D controller beam appears in both eyes' lower surround
      // and reaches the hit point at the quad's centre without drawing a white hit square
      // over the UI quad or overshooting into the upper half (`y > 256`).
      state.right.aimAt([0.35, -0.55, -0.1], [0.0, 0.0, -1.8]);
      await volya.call("debug_cursor_shown", { on: true });
      session.stepFrame((t += 16));
      const withRay = layer.readPixels();
      assert(countBeamPixels(withRay, 0) > 5, "3D ray beam visible in left eye surround");
      assert(countBeamPixels(withRay, 512) > 5, "3D ray beam visible in right eye surround");

      const countQuadBeamPixels = (buf, xOffset, yMin, yMax) => {
        let count = 0;
        for (let y = yMin; y <= yMax; y += 1) {
          for (let lx = 150; lx < 420; lx += 1) {
            const [r, g, b] = pixelAt(buf, 1024, xOffset + lx, y);
            // Red, green and yellow quadrants have `b == 0`; blue quadrant has `g == 0`;
            // only the cyan 3D beam (`[160, 225, 255, 230]`) sets both `g > 180` and `b > 180`.
            if (r > 120 && g > 180 && b > 180) count++;
          }
        }
        return count;
      };
      assert(
        countQuadBeamPixels(withRay, 0, 180, 254) > 5,
        "3D ray beam reaches hit point across lower-right quad in left eye",
      );
      assert(
        countQuadBeamPixels(withRay, 512, 180, 254) > 5,
        "3D ray beam reaches hit point across lower-right quad in right eye",
      );
      assertEqual(
        countQuadBeamPixels(withRay, 0, 259, 330),
        0,
        "3D ray beam terminates at hit point without overshooting upper quad (left)",
      );
      assertEqual(
        countQuadBeamPixels(withRay, 512, 259, 330),
        0,
        "3D ray beam terminates at hit point without overshooting upper quad (right)",
      );

      const hasHitSquare = (buf, cx) => {
        for (let dy = -3; dy <= 3; dy++) {
          for (let dx = -3; dx <= 3; dx++) {
            const [r, g, b] = pixelAt(buf, 1024, cx + dx, 256 + dy);
            if (r > 235 && g > 235 && b > 235) return true;
          }
        }
        return false;
      };
      assert(!hasHitSquare(withRay, leftSeam), "no white hit square obstructing quad centre in left eye");
      assert(!hasHitSquare(withRay, 512 + rightSeam), "no white hit square obstructing quad centre in right eye");
      // Pixels immediately above the hit tip (`dy = +2`, previously covered by the 2.4 cm hit square)
      // preserve the UI quad's unobstructed top-left red and top-right green texels.
      assertEqual(pixelAt(withRay, 1024, leftSeam - 2, 258), [255, 0, 0, 255], "left eye UI unobstructed left of tip");
      assertEqual(pixelAt(withRay, 1024, leftSeam + 2, 258), [0, 255, 0, 255], "left eye UI unobstructed right of tip");
      assertEqual(
        pixelAt(withRay, 1024, 512 + rightSeam - 2, 258),
        [255, 0, 0, 255],
        "right eye UI unobstructed left of tip",
      );
      assertEqual(
        pixelAt(withRay, 1024, 512 + rightSeam + 2, 258),
        [0, 255, 0, 255],
        "right eye UI unobstructed right of tip",
      );

      // Aiming off-screen (below the quad's y = -0.60 bottom edge) keeps the 3D beam
      // visible in space.
      state.right.aimAt([0.35, -0.55, -0.1], [0.0, -0.80, -1.8]);
      session.stepFrame((t += 16));
      const missRay = layer.readPixels();
      assert(countBeamPixels(missRay, 0) > 5, "off-screen ray beam visible in left eye");
      assert(countBeamPixels(missRay, 512) > 5, "off-screen ray beam visible in right eye");
      assert(!hasHitSquare(missRay, leftSeam), "no hit square on quad when ray misses");
      return `stereo seam L=${leftSeam}px R=${rightSeam}px`;
    } finally {
      await volya.call("debug_cursor_shown", { on: false });
      await volya.xr.exit();
    }
  },

  "Quest Touch xr-standard input: ray cursor, trigger click, sticks, buttons, hysteresis and Left Grip chord": async () => {
    const { state } = installMockWebXR({ supported: true });
    // Ensure a flat gamepad in `navigator.getGamepads` does not conflict while XR is active.
    const origGetGamepads = navigator.getGamepads;
    navigator.getGamepads = () => [
      {
        index: 0,
        mapping: "standard",
        axes: [0, 0, 0, 0],
        buttons: Array.from({ length: 16 }, (_, i) => makeButton(i === 0)),
      },
    ];

    const session = await volya.xr.enter();
    try {
      await volya.call("input_capture", { on: true });
      await volya.call("debug_cursor_shown", { on: true });

      let t = 500;
      // Aim right controller at UI `(256, 192)` (`u = 0.25, v = 0.25` -> `(-0.4, 0.30, -1.8)` in `local`).
      state.right.aimAt([0.2, -0.30, 0.0], [-0.4, 0.30, -1.8]);
      session.stepFrame((t += 16));
      const s1 = await inputState();
      assert(
        Math.abs(s1.ui[0] - 256) < 0.5 && Math.abs(s1.ui[1] - 192) < 0.5,
        `ray UI position ${JSON.stringify(s1.ui)}`,
      );
      assert(
        Math.abs(s1.cursor[0] - -0.5) < 1e-2 && Math.abs(s1.cursor[1] - -0.5) < 1e-2,
        `ray normalized cursor ${JSON.stringify(s1.cursor)}`,
      );
      assert(!s1.held.includes("enter"), "flat getGamepads() paused during XR");

      // Right trigger hysteresis (`0.5` ignored, `0.7` presses left mouse, `0.45` stays held, `0.2` releases).
      let before = await inputState();
      state.right.gamepad.buttons[0] = makeButton(false, 0.5);
      session.stepFrame((t += 16));
      assertEqual((await actionsSince(before)).actions, [], "trigger 0.5 ignored");

      state.right.gamepad.buttons[0] = makeButton(false, 0.7);
      session.stepFrame((t += 16));
      assertEqual((await actionsSince(before)).actions, ["press mouse_left"], "trigger 0.7 presses left mouse");

      before = await inputState();
      state.right.gamepad.buttons[0] = makeButton(false, 0.45);
      session.stepFrame((t += 16));
      assertEqual((await actionsSince(before)).actions, [], "trigger 0.45 stays held");
      assert((await inputState()).held.includes("mouse_left"), "mouse_left still held");

      state.right.gamepad.buttons[0] = makeButton(false, 0.2);
      session.stepFrame((t += 16));
      assertEqual((await actionsSince(before)).actions, ["release mouse_left"], "trigger 0.2 releases");

      // Moving left controller while right stays still switches active ray hand to left:
      // UI `(768, 576)` (`u = 0.75, v = 0.75` -> `(+0.4, -0.30, -1.8)` in `local`).
      state.left.aimAt([-0.2, -0.30, 0.0], [0.4, -0.30, -1.8]);
      session.stepFrame((t += 16));
      const sLeft = await inputState();
      assert(
        Math.abs(sLeft.ui[0] - 768) < 0.5 && Math.abs(sLeft.ui[1] - 576) < 0.5,
        `left hand ray UI ${JSON.stringify(sLeft.ui)}`,
      );

      // When `cursor_shown` is false (live level), triggers emit no mouse clicks.
      await volya.call("debug_cursor_shown", { on: false });
      before = await inputState();
      state.left.gamepad.buttons[0] = makeButton(true, 1.0);
      session.stepFrame((t += 16));
      state.left.gamepad.buttons[0] = makeButton(false, 0.0);
      session.stepFrame((t += 16));
      assertEqual((await actionsSince(before)).actions, [], "triggers reserved in live level");

      // Sticks (`axes[2], axes[3]`): left stick drives `left_x`/`left_y` (arrow keys when `!pad_cursor`).
      before = await inputState();
      state.left.gamepad.axes = [0, 0, -0.8, 0.75];
      state.right.gamepad.axes = [0, 0, 0.6, -0.5];
      session.stepFrame((t += 16));
      assertEqual((await actionsSince(before)).actions, ["press left", "press down"], "left stick axes");
      before = await inputState();
      state.left.gamepad.axes = [0, 0, 0, 0];
      state.right.gamepad.axes = [0, 0, 0, 0];
      session.stepFrame((t += 16));
      assertEqual((await actionsSince(before)).actions, ["release left", "release down"], "left stick neutral");

      // Face and stick-click buttons (`L3`, `X`, `Y`, `R3`, `A`, `B`).
      const buttonCases = [
        [state.left, 3, "left_stick"],
        [state.left, 4, "west"],
        [state.left, 5, "north"],
        [state.right, 3, "right_stick"],
        [state.right, 4, "enter"], // South -> Enter
        [state.right, 5, "escape"], // East -> Escape
      ];
      for (const [ctrl, idx, expected] of buttonCases) {
        before = await inputState();
        ctrl.gamepad.buttons[idx] = makeButton(true, 1.0);
        session.stepFrame((t += 16));
        ctrl.gamepad.buttons[idx] = makeButton(false, 0.0);
        session.stepFrame((t += 16));
        assertEqual(
          (await actionsSince(before)).actions,
          [`press ${expected}`, `release ${expected}`],
          `Touch button ${ctrl.handedness}[${idx}]`,
        );
      }

      // Right Grip (`right.buttons[1]`) hysteresis: `0.5` ignored, `0.85` -> `menu` (`escape`),
      // `0.7` stays held, `0.4` -> released.
      before = await inputState();
      state.right.gamepad.buttons[1] = makeButton(false, 0.5);
      session.stepFrame((t += 16));
      assertEqual((await actionsSince(before)).actions, [], "Right Grip 0.5 ignored");

      state.right.gamepad.buttons[1] = makeButton(true, 0.85);
      session.stepFrame((t += 16));
      assertEqual((await actionsSince(before)).actions, ["press escape"], "Right Grip 0.85 presses Menu");

      before = await inputState();
      state.right.gamepad.buttons[1] = makeButton(true, 0.7);
      session.stepFrame((t += 16));
      assertEqual((await actionsSince(before)).actions, [], "Right Grip 0.7 stays held");
      assert((await inputState()).held.includes("escape"), "Menu still held at 0.7");

      state.right.gamepad.buttons[1] = makeButton(false, 0.4);
      session.stepFrame((t += 16));
      assertEqual((await actionsSince(before)).actions, ["release escape"], "Right Grip 0.4 releases");

      // Left Grip chord (`Left Grip` hold + `R3` -> `left_shoulder` + `right_stick` WITHOUT `view`).
      before = await inputState();
      state.left.gamepad.buttons[1] = makeButton(true, 0.9);
      session.stepFrame((t += 16));
      assertEqual(
        (await actionsSince(before)).actions,
        ["press left_shoulder"],
        "Left Grip hold emits left_shoulder without view",
      );

      state.right.gamepad.buttons[3] = makeButton(true, 1.0);
      session.stepFrame((t += 16));
      state.right.gamepad.buttons[3] = makeButton(false, 0.0);
      session.stepFrame((t += 16));
      state.left.gamepad.buttons[1] = makeButton(false, 0.1);
      session.stepFrame((t += 16));
      assertEqual(
        (await actionsSince(before)).actions,
        [
          "press left_shoulder",
          "press right_stick",
          "release right_stick",
          "release left_shoulder",
        ],
        "Left Grip + R3 chord suppresses view",
      );

      // Left Grip tap & release alone -> `left_shoulder` press/release + clean `view` tap!
      before = await inputState();
      state.left.gamepad.buttons[1] = makeButton(true, 0.9);
      session.stepFrame((t += 16));
      state.left.gamepad.buttons[1] = makeButton(false, 0.0);
      session.stepFrame((t += 16));
      assertEqual(
        (await actionsSince(before)).actions,
        ["press left_shoulder", "release left_shoulder", "press view", "release view"],
        "Left Grip unchorded release emits view tap",
      );
    } finally {
      navigator.getGamepads = origGetGamepads;
      await volya.call("debug_cursor_shown", { on: false });
      await volya.call("input_capture", { on: false });
      await volya.xr.exit();
    }
  },

  "world-space UI quad re-anchors on cursor_shown after head turn and drives on_screen_keyboard via controller ray": async () => {
    const { state } = installMockWebXR({ supported: true });
    const textEntryRoot = document.getElementById("text-entry");
    const textEntryInput = textEntryRoot?.querySelector("input");

    await volya.call("debug_draw_pattern");
    await volya.call("debug_cursor_shown", { on: false });

    const session = await volya.xr.enter();
    try {
      await volya.call("input_capture", { on: true });
      let t = 1200;
      // Frame 1 at initial facing (`viewerYaw = 0`, looking along `-z`, `!cursor_shown`).
      session.stepFrame((t += 16));

      // Turn head 90° right in `referenceSpace` (`viewerYaw = -pi/2`, facing `+x`,
      // right vector along `+z`) and open the save-name screen (`cursor_shown` `false -> true`).
      state.viewerYaw = -Math.PI / 2;
      const kbInit = await volya.call("debug_save_keyboard", { on: true });
      assertEqual(kbInit.focused, false, "save field starts unfocused");
      assertEqual(kbInit.keyboard, null, "on_screen_keyboard starts closed");

      // Map `(uiX, uiY)` in `1024 × 768` onto the re-anchored `+x` quad (`x = +1.8 m` in `local`).
      const pointOnTurnedQuad = ([uiX, uiY]) => [
        1.8,
        (0.5 - uiY / 768) * 1.2,
        (uiX / 1024 - 0.5) * 1.6,
      ];
      const rayOrigin = [0.2, -0.35, 0.25];
      const clickAt = async (uiPt) => {
        state.right.aimAt(rayOrigin, pointOnTurnedQuad(uiPt));
        state.right.gamepad.buttons[0] = makeButton(true, 1.0);
        session.stepFrame((t += 16));
        state.right.gamepad.buttons[0] = makeButton(false, 0.0);
        session.stepFrame((t += 16));
      };

      // Step one frame with ray aimed at the save-name field on the `+x` quad:
      // verifies `XR_QUAD` re-anchored in front of the 90°-turned head!
      const [fx, fy, fw, fh] = kbInit.field;
      const fieldCentre = [fx + fw * 0.5, fy + fh * 0.5];
      state.right.aimAt(rayOrigin, pointOnTurnedQuad(fieldCentre));
      session.stepFrame((t += 16));
      assertEqual(
        (await volya.call("level_stats")).xr_ui_target,
        [[1600, 1200], 11],
        "save keyboard rendered at 1600x1200 with 11 mip levels while hit-testing in 1024x768 UI units",
      );

      // Verify the UI quad rendered into both 90°-turned eye viewports (non-black field/ray pixels)
      // and DOM `#text-entry` stayed hidden so system virtual keyboards never interrupt XR.
      const turnedPixels = state.lastLayer.readPixels();
      let litLeft = 0;
      let litRight = 0;
      for (let y = 120; y < 400; y += 4) {
        for (let lx = 80; lx < 432; lx += 4) {
          const [lr, lg, lb] = pixelAt(turnedPixels, 1024, lx, y);
          const [rr, rg, rb] = pixelAt(turnedPixels, 1024, 512 + lx, y);
          if (lr + lg + lb > 0) litLeft++;
          if (rr + rg + rb > 0) litRight++;
        }
      }
      assert(litLeft > 10 && litRight > 10, `re-anchored UI drawn in both eyes (L=${litLeft}, R=${litRight})`);
      assert(textEntryRoot.hidden && document.activeElement !== textEntryInput, "DOM text-entry suppressed in XR");

      // Slightly turn head while `cursor_shown` stays true (`+8°` glance): quad stays stationary
      // at the `+x` anchor so clicking the field still hits cleanly!
      state.viewerYaw = -Math.PI / 2 + 0.14;
      await clickAt(fieldCentre);
      let kb = await volya.call("debug_save_keyboard", {});
      assertEqual(kb.focused, true, "controller ray trigger focused save field");
      assert(kb.keyboard !== null, "clicking save field in XR opened OnScreenKeyboard");
      assert(textEntryRoot.hidden && document.activeElement !== textEntryInput, "DOM text-entry still hidden");

      // Hovering `Shift` with the 3D controller ray highlights `Shift`, then clicking types `"Vr"` and `Done`.
      state.right.aimAt(rayOrigin, pointOnTurnedQuad(kbInit.keys.Shift));
      session.stepFrame((t += 16));
      kb = await volya.call("debug_save_keyboard", {});
      assertEqual(kb.keyboard.selected, "Shift", "ray hover highlighted Shift");

      await clickAt(kbInit.keys.Shift);
      await clickAt(kbInit.keys.V);
      await clickAt(kbInit.keys.Shift);
      await clickAt(kbInit.keys.r);
      await clickAt(kbInit.keys.r);
      await clickAt(kbInit.keys.Backspace);
      kb = await volya.call("debug_save_keyboard", {});
      assertEqual(kb.name, "Vr", "typed Vr via controller ray on OnScreenKeyboard");

      await clickAt(kbInit.keys.Done);
      kb = await volya.call("debug_save_keyboard", {});
      assertEqual(kb.focused, false, "Done unfocused save field");
      assertEqual(kb.keyboard, null, "Done closed OnScreenKeyboard");
      assertEqual(kb.name, "Vr", "typed save name preserved");
    } finally {
      await volya.call("debug_save_keyboard", { on: false });
      await volya.call("debug_draw", {});
      await volya.call("input_capture", { on: false });
      await volya.xr.exit();
    }
  },

  "XRSession visibilitychange pauses and resumes, quit exits XRSession, and end restores canvas loop": async () => {
    const { state } = installMockWebXR({ supported: true });
    await volya.call("debug_draw_pattern");

    const session = await volya.xr.enter();
    assertEqual(state.lastReferenceSpace?.type, "local", "local reference space requested");
    let t = 2000;
    session.stepFrame((t += 16));
    const beforeBlur = (await volya.status()).frames;

    // `"visible-blurred"` pauses engine updates across XR frames.
    session.visibilityState = "visible-blurred";
    session.dispatchEvent(new Event("visibilitychange"));
    session.stepFrame((t += 16));
    session.stepFrame((t += 16));
    session.stepFrame((t += 16));
    assertEqual((await volya.status()).frames, beforeBlur, "paused while visible-blurred");

    // Returning to `"visible"` resumes XR frame stepping.
    session.visibilityState = "visible";
    session.dispatchEvent(new Event("visibilitychange"));
    session.stepFrame((t += 16));
    assertEqual((await volya.status()).frames, beforeBlur + 1, "resumed when visible");

    // Headset-initiated session `end` returns presentation to `<canvas id="view">` on `window.requestAnimationFrame`.
    await session.end();
    assertEqual(volya.xr.isActive(), false, "XR inactive after session end");
    const afterEndFrames = (await volya.status()).frames;
    await until(
      async () => (await volya.status()).frames >= afterEndFrames + 2,
      "window.requestAnimationFrame resumed after XR end",
    );
    assertEqual(
      (await inputState()).screen,
      [view().clientWidth, view().clientHeight],
      "canvas input screen size restored",
    );
    const canvasCapture = await volya.call("debug_capture", { width: 64, height: 48 });
    assertEqual(pixelAt(canvasCapture.rgba, 64, 16, 12), [255, 0, 0, 255], "canvas top-left red");
    assertEqual(pixelAt(canvasCapture.rgba, 64, 48, 36), [255, 255, 0, 255], "canvas bottom-right yellow");

    // Re-enter `local` XR (`viewerY = 0`) and verify quitting game (`input_capture` `true -> false`)
    // ends the XRSession automatically.
    state.viewerY = 0;
    const localSession = await volya.xr.enter();
    await volya.call("input_capture", { on: true });
    localSession.stepFrame((t += 16));
    const localPixels = state.lastLayer.readPixels();
    assertEqual(pixelAt(localPixels, 1024, 230, 300), [255, 0, 0, 255], "local stereo top-left red");
    assertEqual(pixelAt(localPixels, 1024, 340, 210), [255, 255, 0, 255], "local stereo bottom-right yellow");

    await volya.call("input_capture", { on: false });
    await until(() => localSession.ended && !volya.xr.isActive(), "quit to Home ended XRSession");

    await volya.call("debug_draw", {});
  },

  "Stationary local XR level locomotion: seated height keeps standing eye and sprint, B toggles crouch, 30° snap-turn hysteresis, right-stick pitch lock, and referenceSpace reset": async () => {
    const { state } = installMockWebXR({
      supported: true,
      viewerX: 1.2,
      viewerY: 0.0,
      viewerZ: -0.8,
      viewerYaw: 0,
    });
    await volya.call("debug_cursor_shown", { on: false });
    await volya.call("debug_xr_level", { on: true });

    const session = await volya.xr.enter();
    try {
      assertEqual(state.lastReferenceSpace?.type, "local", "stationary local reference space");
      await volya.call("input_capture", { on: true });
      let t = 0;

      // Frame 1 seated/off-centre in `local` `[1.2, 0.0, -0.8]`: anchors directly onto Marked One's
      // standing `base_eye` (`feet.y + 1.53`) with `posture === 0` (crouch NOT forced!).
      session.stepFrame((t += 16));
      let lvl = await volya.call("debug_xr_level", {});
      assertEqual(lvl.posture, 0, "seated viewerY=0 stays standing");
      assert(
        Math.abs(lvl.eye[0]) < 1e-4 &&
          Math.abs(lvl.position[1]) < 0.01 &&
          Math.abs(lvl.eye[1] - (lvl.position[1] + 1.53)) < 1e-4 &&
          Math.abs(lvl.eye[2]) < 1e-4,
        `seated spawn anchored to standing base_eye: ${JSON.stringify(lvl)}`,
      );
      assert(Math.abs(lvl.yaw) < 1e-4, `initial yaw ${lvl.yaw}`);

      // Push right stick diagonally (`rx = 0.8 >= 0.65`, `ry = -0.95`):
      // steps stage yaw by exact `+30°` (`+pi/6`), keeps `eye` XZ stationary, and locks pitch (`direction[1] == 0`)!
      state.right.gamepad.axes = [0, 0, 0.8, -0.95];
      session.stepFrame((t += 16));
      lvl = await volya.call("debug_xr_level", {});
      assert(
        Math.abs(lvl.yaw - Math.PI / 6) < 1e-4,
        `+30° snap turn: expected ${Math.PI / 6}, got ${lvl.yaw}`,
      );
      assert(
        Math.abs(lvl.eye[0]) < 1e-4 && Math.abs(lvl.eye[2]) < 1e-4,
        `snap turn pivoted in place without XZ jump: ${JSON.stringify(lvl.eye)}`,
      );
      assert(Math.abs(lvl.direction[1]) < 1e-5, `right_y caused zero pitch tilt: ${JSON.stringify(lvl.direction)}`);

      // Holding `rx = 0.8` across frames does not spin continuously; `0.5` (`>= 0.35`) stays latched.
      session.stepFrame((t += 16));
      session.stepFrame((t += 16));
      state.right.gamepad.axes = [0, 0, 0.5, 0.95];
      session.stepFrame((t += 16));
      state.right.gamepad.axes = [0, 0, 0.85, 0.95];
      session.stepFrame((t += 16));
      lvl = await volya.call("debug_xr_level", {});
      assert(Math.abs(lvl.yaw - Math.PI / 6) < 1e-4, `hysteresis prevented repeat turn: ${lvl.yaw}`);
      assert(Math.abs(lvl.direction[1]) < 1e-5, `positive right_y also caused zero pitch tilt`);

      // Dropping `|rx| < 0.35` re-arms; deflecting `rx = -0.8` steps `-30°` back to `0`.
      state.right.gamepad.axes = [0, 0, 0.2, 0];
      session.stepFrame((t += 16));
      state.right.gamepad.axes = [0, 0, -0.8, 0];
      session.stepFrame((t += 16));
      state.right.gamepad.axes = [0, 0, 0, 0];
      lvl = await volya.call("debug_xr_level", {});
      assert(Math.abs(lvl.yaw) < 1e-4, `-30° snap turn returned yaw to 0: ${lvl.yaw}`);

      // Physical head drop (`viewerY = -0.60`) and large room lean/step (`dx = +0.80`, `dz = -0.50` ->
      // world `+0.50`, norm `~1.118 m > 0.90 m`) NEVER force crouch (`posture === 0`) or move `PlayerBody`,
      // while translating `eye` 1:1 unclamped with zero world swim!
      state.viewerX = 2.0;
      state.viewerY = -0.60;
      state.viewerZ = -1.3;
      session.stepFrame((t += 16));
      lvl = await volya.call("debug_xr_level", {});
      assertEqual(lvl.posture, 0, "physical head drop never forces crouch");
      assert(
        Math.abs(lvl.position[0]) < 1e-4 && Math.abs(lvl.position[2]) < 1e-4,
        `physical room shift never moves PlayerBody: ${JSON.stringify(lvl.position)}`,
      );
      assert(
        Math.abs(lvl.eye[0] - 0.80) < 1e-4 &&
          Math.abs(lvl.eye[1] - (lvl.position[1] + 1.53 - 0.60)) < 1e-4 &&
          Math.abs(lvl.eye[2] - 0.50) < 1e-4,
        `unclamped 1:1 3D head translation (> 0.90 m): ${JSON.stringify(lvl.eye)}`,
      );
      const offLen = Math.hypot(lvl.eye[0], lvl.eye[1] - (lvl.position[1] + 1.53), lvl.eye[2]);
      assert(Math.abs(offLen - Math.hypot(0.80, -0.60, 0.50)) < 1e-4, `unclamped 3D head offset norm: ${offLen}`);

      state.viewerX = 1.2;
      state.viewerY = 0.0;
      state.viewerZ = -0.8;
      session.stepFrame((t += 16));

      // `B` button (`right.gamepad.buttons[5]`, `east`) toggles crouch (`posture === 1`,
      // `eye.y = feet.y + 1.275`) and pressing `B` again restores standing (`posture === 0`).
      state.right.gamepad.buttons[5] = makeButton(true, 1.0);
      session.stepFrame((t += 16));
      state.right.gamepad.buttons[5] = makeButton(false, 0.0);
      session.stepFrame((t += 16));
      lvl = await volya.call("debug_xr_level", {});
      assertEqual(lvl.posture, 1, "B button toggles crouch on");
      assert(
        Math.abs(lvl.eye[1] - (lvl.position[1] + 1.275)) < 1e-4,
        `crouch eye height 1.275: ${lvl.eye[1]}`,
      );

      state.right.gamepad.buttons[5] = makeButton(true, 1.0);
      session.stepFrame((t += 16));
      state.right.gamepad.buttons[5] = makeButton(false, 0.0);
      session.stepFrame((t += 16));
      lvl = await volya.call("debug_xr_level", {});
      assertEqual(lvl.posture, 0, "B button toggles crouch off");
      assert(
        Math.abs(lvl.eye[1] - (lvl.position[1] + 1.53)) < 1e-4,
        `standing eye height 1.53 restored: ${lvl.eye[1]}`,
      );

      // Seated `L3` (`left.gamepad.buttons[3]`) while pushing left stick forward engages sprint!
      state.left.gamepad.axes = [0, 0, 0, -1.0];
      state.left.gamepad.buttons[3] = makeButton(true, 1.0);
      session.stepFrame((t += 16));
      state.left.gamepad.buttons[3] = makeButton(false, 0.0);
      session.stepFrame((t += 16));
      lvl = await volya.call("debug_xr_level", {});
      assertEqual(lvl.posture, 0, "still standing while sprinting");
      assertEqual(lvl.sprint, true, "seated L3 engaged sprint");
      state.left.gamepad.axes = [0, 0, 0, 0];
      session.stepFrame((t += 16));

      // Turn head `90°` right (`viewerYaw = -pi/2` -> world `+pi/2`), then fire `XRReferenceSpace`
      // `reset` when the headset recenter shifts `local` pose to `[-0.5, -0.4, 0.9]` and `viewerYaw = +pi/3`:
      // re-anchors cleanly onto Marked One's `base_eye` without jumping or losing world `+pi/2` facing!
      state.viewerYaw = -Math.PI / 2;
      session.stepFrame((t += 16));
      lvl = await volya.call("debug_xr_level", {});
      assert(Math.abs(lvl.yaw - Math.PI / 2) < 1e-4, `world yaw +90° before reset: ${lvl.yaw}`);
      const posBeforeReset = lvl.position;

      state.viewerX = -0.5;
      state.viewerY = -0.4;
      state.viewerZ = 0.9;
      state.viewerYaw = Math.PI / 3;
      state.lastReferenceSpace.dispatchEvent(new Event("reset"));
      session.stepFrame((t += 16));
      lvl = await volya.call("debug_xr_level", {});
      assert(
        Math.abs(lvl.eye[0] - posBeforeReset[0]) < 1e-4 &&
          Math.abs(lvl.eye[1] - (posBeforeReset[1] + 1.53)) < 1e-4 &&
          Math.abs(lvl.eye[2] - posBeforeReset[2]) < 1e-4,
        `referenceSpace reset re-anchored eye cleanly: ${JSON.stringify(lvl.eye)} vs ${JSON.stringify(posBeforeReset)}`,
      );
      assert(
        Math.abs(lvl.yaw - Math.PI / 2) < 1e-4,
        `referenceSpace reset preserved world facing: ${lvl.yaw}`,
      );
    } finally {
      await volya.call("debug_xr_level", { on: false });
      await volya.call("input_capture", { on: false });
      await volya.xr.exit();
    }
  },

  "XRWebGLLayer uses getNativeFramebufferScaleFactor (including makeXRCompatible retry) and falls back cleanly when absent or invalid": async () => {
    const { state } = installMockWebXR({
      supported: true,
      baseEyeWidth: 400,
      baseEyeHeight: 400,
      nativeScaleFactor: 1.25,
    });
    const gl = view().getContext("webgl2");
    let compatCalls = 0;
    gl.makeXRCompatible = async () => {
      compatCalls += 1;
    };

    await volya.call("debug_draw_pattern");
    await volya.call("debug_cursor_shown", { on: false });
    try {
      // 1. Native scale factor (`1.25`) passed on both initial attempt and `makeXRCompatible()` retry,
      // scaling each eye viewport from `400 × 400` to `500 × 500` (`1000 × 500` layer framebuffer).
      state.failFirstLayerCompat = true;
      const session = await volya.xr.enter();
      assertEqual(compatCalls, 1, "makeXRCompatible awaited on InvalidStateError");
      assert(
        state.nativeScaleQueries.length === 1 && state.nativeScaleQueries[0] === session,
        "queried getNativeFramebufferScaleFactor(session)",
      );
      assertEqual(
        state.layerInits,
        [
          { antialias: false, depth: true, stencil: false, framebufferScaleFactor: 1.25 },
          { antialias: false, depth: true, stencil: false, framebufferScaleFactor: 1.25 },
        ],
        "both XRWebGLLayer attempts received framebufferScaleFactor",
      );
      assertEqual(state.lastLayer.framebufferWidth, 1000, "scaled stereo framebufferWidth");
      assertEqual(state.lastLayer.framebufferHeight, 500, "scaled stereo framebufferHeight");

      session.stepFrame(16);
      const scaledPixels = state.lastLayer.readPixels();
      assertEqual(pixelAt(scaledPixels, 1000, 220, 290), [255, 0, 0, 255], "scaled left eye top-left red");
      assertEqual(pixelAt(scaledPixels, 1000, 330, 205), [255, 255, 0, 255], "scaled left eye bottom-right yellow");
      assertEqual(pixelAt(scaledPixels, 1000, 500 + 170, 290), [255, 0, 0, 255], "scaled right eye top-left red");
      assertEqual(pixelAt(scaledPixels, 1000, 500 + 280, 205), [255, 255, 0, 255], "scaled right eye bottom-right yellow");
      await volya.xr.exit();

      // 2. Invalid, non-positive, non-finite, or throwing `getNativeFramebufferScaleFactor` falls back to `1.0`
      // by omitting `framebufferScaleFactor` from `XRWebGLLayerInit`.
      const fallbackCases = [
        ["zero", 0],
        ["negative", -1],
        ["NaN", Number.NaN],
        ["Infinity", Number.POSITIVE_INFINITY],
        ["undefined", undefined],
        [
          "throwing",
          () => {
            throw new DOMException("Session ended", "InvalidStateError");
          },
        ],
      ];
      for (const [label, factor] of fallbackCases) {
        state.nativeScaleFactor = factor;
        state.layerInits.length = 0;
        await volya.xr.enter();
        assertEqual(
          state.layerInits,
          [{ antialias: false, depth: true, stencil: false }],
          `omitted framebufferScaleFactor for ${label}`,
        );
        assert(!("framebufferScaleFactor" in state.lastLayer.options), `no framebufferScaleFactor key (${label})`);
        assertEqual(state.lastLayer.framebufferWidth, 800, `1.0 fallback width (${label})`);
        assertEqual(state.lastLayer.framebufferHeight, 400, `1.0 fallback height (${label})`);
        await volya.xr.exit();
      }

      // 3. Runtimes without static `XRWebGLLayer.getNativeFramebufferScaleFactor` also fall back cleanly.
      delete globalThis.XRWebGLLayer.getNativeFramebufferScaleFactor;
      state.layerInits.length = 0;
      await volya.xr.enter();
      assertEqual(
        state.layerInits,
        [{ antialias: false, depth: true, stencil: false }],
        "omitted framebufferScaleFactor when static helper is absent",
      );
      assertEqual(state.lastLayer.framebufferWidth, 800, "1.0 fallback width when helper absent");
      await volya.xr.exit();
    } finally {
      delete gl.makeXRCompatible;
      await volya.call("debug_draw", {});
      await volya.xr.exit();
    }
  },

  "Settings VR Player height (150–210 cm), Resolution scale (50%–200%), and Foveated rendering (Off/Low/Medium/High): VR-only visibility, live XR camera height, crouch clamp, live fixedFoveation, read-only tolerance, Delete saves and settings reset, and UX audit states": async () => {
    const { screens } = await import(`${base}game-ui.js`);
    const {
      VR_FOVEATION_KEY,
      VR_PLAYER_HEIGHT_KEY,
      VR_RENDER_SCALE_KEY,
      clearVrFoveation,
      clearVrSettings,
      setVrFoveation,
      setVrPlayerHeightCm,
      vrFoveation,
    } = await import(`${base}xr.js`);
    const findPanel = (labelText) =>
      [...document.querySelectorAll("#game .panel")].find(
        (p) => p.querySelector(".label")?.textContent === labelText,
      );
    const findButton = (label) =>
      [...document.querySelectorAll("#game button")].find((b) => b.textContent === label);
    const vrControls = () => {
      const panel = findPanel("VR");
      if (!panel) return null;
      const items = [...panel.querySelectorAll(".vr-setting")];
      return {
        panel,
        items,
        byLabel(label) {
          const item = items.find((el) => el.querySelector(".vr-setting-head strong")?.textContent === label);
          return item
            ? {
                item,
                slider: item.querySelector("input.vr-setting-slider"),
                optionsGroup: item.querySelector(".vr-setting-options"),
                options: [...item.querySelectorAll("label.vr-setting-option")].map((opt) => ({
                  label: opt.querySelector("span")?.textContent,
                  input: opt.querySelector('input[type="radio"]'),
                  element: opt,
                })),
                readout: item.querySelector(".vr-setting-value"),
                note: item.querySelector(".note"),
              }
            : null;
        },
      };
    };

    clearVrSettings();
    delete globalThis.volyaVrSupported;
    delete globalThis.volyaVrPlayerHeight;
    delete globalThis.volyaVrRenderScale;
    delete globalThis.volyaVrFoveation;
    try {
      // 1. Without `immersive-vr` support, Settings renders zero VR controls.
      for (const unsupported of [undefined, { supported: false }]) {
        if (!unsupported) {
          Object.defineProperty(navigator, "xr", { configurable: true, value: undefined });
        } else {
          installMockWebXR(unsupported);
        }
        await screens.showSettings();
        assert(!findPanel("VR"), "VR panel hidden when immersive-vr unsupported");
        assert(!document.querySelector("#game .vr-setting-slider"), "no VR slider when unsupported");
        assert(!document.querySelector("#game .vr-setting-options"), "no VR foveation control when unsupported");
      }

      // 2. With `immersive-vr` supported, Settings renders Player height (`165 cm (default)`),
      //    Resolution scale (`100% (default)`), and Foveated rendering (`Low (default)`)
      //    stacked in the VR panel (no Anti-aliasing control, #1348).
      const { state } = installMockWebXR({
        supported: true,
        viewerX: 0.4,
        viewerY: -0.2,
        viewerZ: -0.5,
        viewerYaw: 0,
      });
      await screens.showSettings();
      let vr = vrControls();
      assert(vr && vr.items.length === 3, "VR panel shown with three stacked settings");
      assert(!vr.byLabel("Anti-aliasing"), "VR panel has no Anti-aliasing control (#1348)");

      let heightCtl = vr.byLabel("Player height");
      let scaleCtl = vr.byLabel("Resolution scale");
      let fovCtl = vr.byLabel("Foveated rendering");
      assert(heightCtl?.slider && heightCtl?.readout, "Player height slider and readout rendered");
      assert(scaleCtl?.slider && scaleCtl?.readout, "Resolution scale slider and readout rendered");
      assert(fovCtl?.optionsGroup && fovCtl?.readout, "Foveated rendering options and readout rendered");

      assertEqual(heightCtl.readout.textContent, "165 cm (default)", "default Player height readout");
      assertEqual(
        [
          heightCtl.slider.type,
          heightCtl.slider.min,
          heightCtl.slider.max,
          heightCtl.slider.step,
          heightCtl.slider.value,
          heightCtl.slider.getAttribute("aria-label"),
        ],
        ["range", "150", "210", "1", "165", "Player height"],
        "Player height slider attributes",
      );
      assertEqual(
        heightCtl.note?.textContent,
        "Standing height in VR (sets eye level relative to the world).",
        "Player height note",
      );

      assertEqual(scaleCtl.readout.textContent, "100% (default)", "default Resolution scale readout");
      assertEqual(
        [
          scaleCtl.slider.type,
          scaleCtl.slider.min,
          scaleCtl.slider.max,
          scaleCtl.slider.step,
          scaleCtl.slider.value,
          scaleCtl.slider.getAttribute("aria-label"),
        ],
        ["range", "50", "200", "5", "100", "Resolution scale"],
        "Resolution scale slider attributes",
      );
      assertEqual(
        scaleCtl.note?.textContent,
        "Stereo world render resolution relative to the headset's native display.",
        "Resolution scale note",
      );

      assertEqual(fovCtl.readout.textContent, "Low (default)", "default Foveated rendering readout");
      assertEqual(fovCtl.optionsGroup.getAttribute("role"), "radiogroup", "foveation radiogroup role");
      assertEqual(
        fovCtl.optionsGroup.getAttribute("aria-label"),
        "Foveated rendering",
        "foveation radiogroup aria-label",
      );
      assertEqual(
        fovCtl.options.map((o) => [o.label, o.input?.value, o.input?.checked]),
        [
          ["Off", "0", false],
          ["Low", "0.25", true],
          ["Medium", "0.5", false],
          ["High", "1", false],
        ],
        "Foveated rendering discrete options and Low default",
      );
      assertEqual(
        fovCtl.note?.textContent,
        "Lowers rendering resolution toward the edges of the view.",
        "Foveated rendering note",
      );
      assert(heightCtl.slider.getBoundingClientRect().height >= 44 - 1, "comfortable Player height tap target");
      assert(scaleCtl.slider.getBoundingClientRect().height >= 44 - 1, "comfortable Resolution scale tap target");
      for (const opt of fovCtl.options) {
        assert(opt.element.getBoundingClientRect().height >= 44 - 1, `comfortable foveation ${opt.label} tap target`);
      }

      // Fallback `XRWebGLLayer` sets `antialias: false` (matching flat `<canvas id="view">`):
      const sAa = await volya.xr.enter();
      assertEqual(state.lastLayer.options.antialias, false, "XRWebGLLayer sets antialias: false");
      await sAa.end();

      // Customizing Foveated rendering alone (with no disk user data and default sliders)
      // exposes "Delete saves and settings", and returning to Low (default) hides it again.
      assert(!findButton("Delete saves and settings"), "no Delete saves and settings at defaults");
      fovCtl.options[0].element.click(); // Off -> 0
      assertEqual(fovCtl.readout.textContent, "Off", "foveation readout Off");
      assertEqual(localStorage.getItem(VR_FOVEATION_KEY), "0", "persisted 0 in localStorage");
      assert(findButton("Delete saves and settings"), "Delete saves and settings shown when foveation is Off");
      fovCtl.options[1].element.click(); // Low -> 0.25
      assertEqual(fovCtl.readout.textContent, "Low (default)", "foveation readout returned to Low (default)");
      assert(!findButton("Delete saves and settings"), "Delete saves and settings hidden when back at Low");
      clearVrFoveation();

      // Corrupt/unrecognized stored foveation falls back cleanly to `0.25` (`Low (default)`).
      localStorage.setItem(VR_FOVEATION_KEY, "invalid");
      assertEqual(vrFoveation(), 0.25, "invalid stored foveation defaults to 0.25");
      await screens.showSettings();
      assertEqual(
        vrControls().byLabel("Foveated rendering")?.readout.textContent,
        "Low (default)",
        "invalid stored foveation renders Low (default)",
      );
      clearVrFoveation();

      // 3. Default `165 cm` yields `1.53 m` standing XR eye and default `0.25` `fixedFoveation`;
      //    adjusting settings updates readouts, persists to `localStorage`, and applies on session
      //    entry as well as live during an active XR session.
      await volya.call("debug_cursor_shown", { on: false });
      await volya.call("debug_xr_level", { on: true });
      const session = await volya.xr.enter();
      await volya.call("input_capture", { on: true });
      let t = 0;
      session.stepFrame((t += 16));
      assertEqual(state.lastLayer.fixedFoveation, 0.25, "default XR session starts with fixedFoveation 0.25");
      let lvlDefault = await volya.call("debug_xr_level", {});
      assert(
        Math.abs(lvlDefault.eye[1] - (lvlDefault.position[1] + 1.53)) < 1e-4,
        `default XR camera Y (1.53 m at 165 cm): ${JSON.stringify(lvlDefault)}`,
      );

      // Live `setVrFoveation` and `clearVrFoveation` while XR session is active update `layer.fixedFoveation` immediately.
      for (const [inputVal, expected] of [
        [0, 0],
        [0.5, 0.5],
        [1.0, 1.0],
        ["off", 0],
        ["medium", 0.5],
        ["high", 1.0],
        ["low", 0.25],
      ]) {
        assertEqual(setVrFoveation(inputVal), expected, `setVrFoveation(${JSON.stringify(inputVal)}) return`);
        assertEqual(
          state.lastLayer.fixedFoveation,
          expected,
          `live layer.fixedFoveation updated for ${JSON.stringify(inputVal)}`,
        );
      }
      setVrFoveation(1.0);
      assertEqual(state.lastLayer.fixedFoveation, 1.0, "live layer.fixedFoveation set to 1.0");
      clearVrFoveation();
      assertEqual(state.lastLayer.fixedFoveation, 0.25, "clearVrFoveation resets live layer.fixedFoveation to 0.25");

      await volya.call("input_capture", { on: false });
      await until(() => session.ended && !volya.xr.isActive(), "exited first XR session");
      await screens.showSettings();
      vr = vrControls();
      heightCtl = vr.byLabel("Player height");
      scaleCtl = vr.byLabel("Resolution scale");
      fovCtl = vr.byLabel("Foveated rendering");

      heightCtl.slider.value = "180";
      heightCtl.slider.dispatchEvent(new Event("input", { bubbles: true }));
      assertEqual(heightCtl.readout.textContent, "180 cm", "live readout updated to 180 cm");
      assertEqual(localStorage.getItem(VR_PLAYER_HEIGHT_KEY), "180", "persisted 180 in localStorage");

      scaleCtl.slider.value = "150";
      scaleCtl.slider.dispatchEvent(new Event("input", { bubbles: true }));
      assertEqual(scaleCtl.readout.textContent, "150%", "live readout updated to 150%");
      assertEqual(localStorage.getItem(VR_RENDER_SCALE_KEY), "1.50", "persisted 1.50 in localStorage");

      scaleCtl.slider.value = "75";
      scaleCtl.slider.dispatchEvent(new Event("input", { bubbles: true }));
      assertEqual(scaleCtl.readout.textContent, "75%", "live readout updated to 75%");
      assertEqual(localStorage.getItem(VR_RENDER_SCALE_KEY), "0.75", "persisted 0.75 in localStorage");

      scaleCtl.slider.value = "150";
      scaleCtl.slider.dispatchEvent(new Event("input", { bubbles: true }));

      fovCtl.options[2].element.click(); // Medium -> 0.5
      assertEqual(fovCtl.readout.textContent, "Medium", "foveation readout Medium");
      assertEqual(localStorage.getItem(VR_FOVEATION_KEY), "0.5", "persisted 0.5 in localStorage");

      // Keyboard / radio change event on High (`1.0`).
      fovCtl.options[3].input.checked = true;
      fovCtl.options[3].input.dispatchEvent(new Event("change", { bubbles: true }));
      assertEqual(fovCtl.readout.textContent, "High", "foveation readout High");
      assertEqual(localStorage.getItem(VR_FOVEATION_KEY), "1", "persisted 1 in localStorage");

      // Re-open Settings to verify persistence of all three controls from `localStorage`.
      await screens.showSettings();
      vr = vrControls();
      heightCtl = vr.byLabel("Player height");
      scaleCtl = vr.byLabel("Resolution scale");
      fovCtl = vr.byLabel("Foveated rendering");
      assertEqual(heightCtl.slider.value, "180", "persisted Player height slider value 180");
      assertEqual(heightCtl.readout.textContent, "180 cm", "persisted Player height readout 180 cm");
      assertEqual(scaleCtl.slider.value, "150", "persisted Resolution scale slider value 150");
      assertEqual(scaleCtl.readout.textContent, "150%", "persisted Resolution scale readout 150%");
      assertEqual(fovCtl.readout.textContent, "High", "persisted Foveated rendering readout High");
      assertEqual(
        fovCtl.options.map((o) => o.input.checked),
        [false, false, false, true],
        "persisted High radio checked",
      );

      // Verify pre-session foveation levels `0` (`Off`), `0.5` (`Medium`), and `1.0` (`High`) on `enterSession`.
      for (const [level, label] of [
        [0, "Off"],
        [0.5, "Medium"],
        [1.0, "High"],
      ]) {
        setVrFoveation(level);
        const s = await volya.xr.enter();
        assertEqual(state.lastLayer.fixedFoveation, level, `enterSession applied fixedFoveation ${level} (${label})`);
        await s.end();
      }

      // Desktop OpenXR tolerance: read-only (`TypeError` on write) and absent `fixedFoveation`
      // never throw on `enterSession` or live `setVrFoveation` / `clearVrFoveation`.
      for (const mode of ["readonly", "unsupported"]) {
        state.foveationMode = mode;
        setVrFoveation(1.0);
        const s = await volya.xr.enter();
        assertEqual(setVrFoveation(0), 0, `live setVrFoveation(0) tolerated when ${mode}`);
        assertEqual(setVrFoveation(0.5), 0.5, `live setVrFoveation(0.5) tolerated when ${mode}`);
        clearVrFoveation();
        setVrFoveation(1.0);
        await s.end();
      }
      state.foveationMode = "writable";

      // Enter XR again: `180 cm` raises standing eye by `+0.15 m` (`1.68 m`), `B` crouch clamps to `1.40 m`,
      // `High` (`1.0`) applies to `fixedFoveation`, and extreme slider endpoints (`150 cm -> 1.38 m`,
      // `210 cm -> 1.98 m`) apply cleanly live.
      const sessionTall = await volya.xr.enter();
      await volya.call("input_capture", { on: true });
      sessionTall.stepFrame((t += 16));
      assertEqual(state.lastLayer.fixedFoveation, 1.0, "High foveation 1.0 applied on session entry");
      const lvlTall = await volya.call("debug_xr_level", {});
      const tallEyeRel = lvlTall.eye[1] - lvlTall.position[1];
      const defaultEyeRel = lvlDefault.eye[1] - lvlDefault.position[1];
      assert(
        Math.abs((tallEyeRel - defaultEyeRel) - 0.15) < 1e-4 &&
          Math.abs(tallEyeRel - 1.68) < 1e-4,
        `XR standing camera raised by +0.15 m to 1.68 m: ${JSON.stringify(lvlTall)}`,
      );
      assert(Math.abs(lvlTall.oversample - 1.5) < 1e-5, `XR oversample synced to 1.5: ${lvlTall.oversample}`);

      setVrPlayerHeightCm(150);
      sessionTall.stepFrame((t += 16));
      const lvlShort = await volya.call("debug_xr_level", {});
      assert(
        Math.abs(lvlShort.eye[1] - (lvlShort.position[1] + 1.38)) < 1e-4,
        `150 cm player height gives un-clamped 1.38 m eye: ${JSON.stringify(lvlShort)}`,
      );

      setVrPlayerHeightCm(210);
      sessionTall.stepFrame((t += 16));
      const lvlMax = await volya.call("debug_xr_level", {});
      assert(
        Math.abs(lvlMax.eye[1] - (lvlMax.position[1] + 1.98)) < 1e-4,
        `210 cm player height gives 1.98 m eye: ${JSON.stringify(lvlMax)}`,
      );

      state.right.gamepad.buttons[5] = makeButton(true, 1.0);
      sessionTall.stepFrame((t += 16));
      state.right.gamepad.buttons[5] = makeButton(false, 0.0);
      sessionTall.stepFrame((t += 16));
      const lvlCrouch = await volya.call("debug_xr_level", {});
      assertEqual(lvlCrouch.posture, 1, "B engaged crouch");
      assert(
        Math.abs(lvlCrouch.eye[1] - (lvlCrouch.position[1] + 1.40)) < 1e-4,
        `crouched XR camera at 210 cm clamped to 1.40 m: ${JSON.stringify(lvlCrouch)}`,
      );
      state.right.gamepad.buttons[5] = makeButton(true, 1.0);
      sessionTall.stepFrame((t += 16));
      state.right.gamepad.buttons[5] = makeButton(false, 0.0);
      sessionTall.stepFrame((t += 16));

      await volya.call("input_capture", { on: false });
      await until(() => sessionTall.ended && !volya.xr.isActive(), "exited tall XR session");

      // 4. Delete saves and settings clears all VR `localStorage` keys and resets controls,
      //    readouts, and live XR state to `165 cm (default)` (`1.53 m`), `100% (default)` (`1.0`),
      //    and `Low (default)` (`0.25`).
      await screens.showSettings();
      const deleteBtn = findButton("Delete saves and settings");
      assert(deleteBtn, "Delete saves and settings offered when VR settings are customized");
      assertEqual(
        deleteBtn.closest(".danger-item").querySelector(".note").textContent,
        "Deletes the game's saves, settings, stored logs and VR settings from this app's storage. The game then starts with its default settings.",
        "Delete saves and settings note names the VR settings",
      );
      deleteBtn.click();
      findButton("Delete").click();
      await until(
        () => document.querySelector('#game [role="status"]')?.textContent === "Saves and settings deleted",
        "Saves and settings deleted",
      );
      assertEqual(localStorage.getItem(VR_PLAYER_HEIGHT_KEY), null, "VR player height removed from localStorage");
      assertEqual(localStorage.getItem(VR_RENDER_SCALE_KEY), null, "VR render scale removed from localStorage");
      assertEqual(localStorage.getItem(VR_FOVEATION_KEY), null, "VR foveation removed from localStorage");
      vr = vrControls();
      assertEqual(
        vr.byLabel("Player height")?.readout.textContent,
        "165 cm (default)",
        "Player height readout reset to 165 cm (default)",
      );
      assertEqual(vr.byLabel("Player height")?.slider.value, "165", "Player height slider reset to 165");
      assertEqual(
        vr.byLabel("Resolution scale")?.readout.textContent,
        "100% (default)",
        "Resolution scale readout reset to 100% (default)",
      );
      assertEqual(vr.byLabel("Resolution scale")?.slider.value, "100", "Resolution scale slider reset to 100");
      assertEqual(
        vr.byLabel("Foveated rendering")?.readout.textContent,
        "Low (default)",
        "Foveated rendering readout reset to Low (default)",
      );
      assertEqual(
        vr.byLabel("Foveated rendering")?.options.map((o) => o.input.checked),
        [false, true, false, false],
        "Foveated rendering radios reset to Low",
      );

      const sessionReset = await volya.xr.enter();
      await volya.call("input_capture", { on: true });
      sessionReset.stepFrame((t += 16));
      assertEqual(state.lastLayer.fixedFoveation, 0.25, "fixedFoveation reset back to 0.25");
      const lvlReset = await volya.call("debug_xr_level", {});
      assert(
        Math.abs(lvlReset.eye[1] - (lvlReset.position[1] + 1.53)) < 1e-4 &&
          Math.abs(lvlReset.oversample - 1.0) < 1e-5,
        `XR standing camera and oversample reset back to 1.53 m / 1.0: ${JSON.stringify(lvlReset)}`,
      );
      await volya.call("input_capture", { on: false });
      await until(() => sessionReset.ended && !volya.xr.isActive(), "exited reset XR session");

      // 5. UX audit board states `settings-vr` and `settings-vr-custom` stay deterministic
      //    regardless of `localStorage`.
      localStorage.setItem(VR_PLAYER_HEIGHT_KEY, "195");
      localStorage.setItem(VR_RENDER_SCALE_KEY, "0.80");
      localStorage.setItem(VR_FOVEATION_KEY, "0");
      const checkUxState = async (stateId, verify) => {
        const frame = Object.assign(document.createElement("iframe"), { width: 1280, height: 800 });
        frame.style.cssText = "position: fixed; left: -5000px; top: 0";
        frame.src = `${base}ux-audit/frame.html#desktop/${stateId}`;
        document.body.append(frame);
        try {
          await until(
            () => frame.contentDocument?.documentElement?.dataset.ready === "true",
            `ux-audit ${stateId} ready`,
          );
          verify(frame.contentDocument);
        } finally {
          frame.remove();
        }
      };
      const readUxVrSettings = (doc) =>
        [...doc.querySelectorAll("#game .vr-setting")].map((el) => [
          el.querySelector(".vr-setting-head strong")?.textContent,
          el.querySelector(".vr-setting-value")?.textContent,
          el.querySelector("input.vr-setting-slider")?.value ??
            el.querySelector('input[type="radio"]:checked')?.value,
        ]);
      await checkUxState("settings-vr", (doc) => {
        assertEqual(
          readUxVrSettings(doc),
          [
            ["Player height", "165 cm (default)", "165"],
            ["Resolution scale", "100% (default)", "100"],
            ["Foveated rendering", "Low (default)", "0.25"],
          ],
          "settings-vr defaults",
        );
      });
      await checkUxState("settings-vr-custom", (doc) => {
        assertEqual(
          readUxVrSettings(doc),
          [
            ["Player height", "180 cm", "180"],
            ["Resolution scale", "150%", "150"],
            ["Foveated rendering", "High", "1"],
          ],
          "settings-vr-custom customized values",
        );
      });
    } finally {
      clearVrSettings();
      delete globalThis.volyaVrSupported;
      delete globalThis.volyaVrPlayerHeight;
      delete globalThis.volyaVrRenderScale;
      delete globalThis.volyaVrFoveation;
      await volya.call("debug_xr_level", { on: false });
      await volya.call("input_capture", { on: false });
      await volya.xr.exit();
    }
  },

  "VR hybrid resolution scale (50%–200%): 75% scales XRWebGLLayer while 200% keeps native XRWebGLLayer and supersamples 4x offscreen stereo world": async () => {
    const { clearVrSettings, setVrRenderScale } = await import(`${base}xr.js`);
    clearVrSettings();
    try {
      const { state } = installMockWebXR({
        supported: true,
        nativeScaleFactor: 1.25,
        baseEyeWidth: 160,
        baseEyeHeight: 160,
      });
      await volya.call("debug_cursor_shown", { on: false });
      await volya.call("debug_xr_level", { on: true });

      let t = 0;
      const checkQuadrants = (layer, tag) => {
        const w = layer.framebufferWidth;
        const ew = layer.eyeWidth;
        const eh = layer.eyeHeight;
        const pixels = layer.readPixels();
        for (const [eyeName, ox] of [
          ["left", 0],
          ["right", ew],
        ]) {
          // Sample both outer corners and inner quadrant points in each eye:
          // catches any quarter-screen UV crop (`[0..0.5]` instead of `[0..1]`) or viewport shrink.
          for (const [fx, fy, expected, corner] of [
            [0.10, 0.90, [255, 0, 0, 255], "outer top-left red"],
            [0.30, 0.70, [255, 0, 0, 255], "inner top-left red"],
            [0.90, 0.90, [0, 255, 0, 255], "outer top-right green"],
            [0.75, 0.70, [0, 255, 0, 255], "inner top-right green"],
            [0.10, 0.10, [0, 0, 255, 255], "outer bottom-left blue"],
            [0.30, 0.30, [0, 0, 255, 255], "inner bottom-left blue"],
            [0.90, 0.10, [255, 255, 0, 255], "outer bottom-right yellow"],
            [0.75, 0.30, [255, 255, 0, 255], "inner bottom-right yellow"],
          ]) {
            const px = ox + Math.floor(ew * fx);
            const py = Math.floor(eh * fy);
            assertEqual(pixelAt(pixels, w, px, py), expected, `${tag} ${eyeName} ${corner}`);
          }
        }
      };

      const diagSinceUs = Math.floor((performance.timeOrigin + performance.now()) * 1000);

      // 1. Baseline at `100%` (`1.0`): `XRWebGLLayer` receives `1.25` (`200 × 200` per eye,
      //    with `antialias: false, depth: true`), and `Renderer::render_stereo_world` renders
      //    directly into `XRWebGLLayer.framebuffer` (`post.used === false`, bypassing offscreen
      //    `PostProcess::prepare_eye`).
      setVrRenderScale(1.0);
      let session = await volya.xr.enter();
      await volya.call("debug_draw_stereo_world");
      session.stepFrame((t += 16));
      assertEqual(state.lastLayer.options.framebufferScaleFactor, 1.25, "100% layer scale factor");
      assert(state.lastLayer.depthRenderbuffer !== null, "100% layer attached depth renderbuffer");
      assertEqual([state.lastLayer.eyeWidth, state.lastLayer.eyeHeight], [200, 200], "100% eye viewport");
      const stats1x = await volya.call("level_stats");
      const lvl1x = await volya.call("debug_xr_level", {});
      assert(
        stats1x.presentation_target === null || stats1x.presentation_target[1] === false,
        `100% direct path bypasses presentation_target: ${JSON.stringify(stats1x.presentation_target)}`,
      );
      assertEqual(lvl1x.target_size, [200, 200], "100% level target_size");
      const total1x = stats1x.gpu_owners.targets.texture_bytes;
      checkQuadrants(state.lastLayer, "100%");

      // 2. Sub-native `75%` (`0.75`): `XRWebGLLayer` receives `0.75 * 1.25 = 0.9375` (`150 × 150` per eye),
      //    while `xr_oversample` stays `1.0` so `render_stereo_world` stays on the direct fast path
      //    with zero offscreen eye target allocation.
      setVrRenderScale(0.75);
      session = await volya.xr.enter();
      session.stepFrame((t += 16));
      assert(
        Math.abs(state.lastLayer.options.framebufferScaleFactor - 0.9375) < 1e-6,
        `75% layer scale factor 0.9375, got ${state.lastLayer.options.framebufferScaleFactor}`,
      );
      assertEqual([state.lastLayer.eyeWidth, state.lastLayer.eyeHeight], [150, 150], "75% eye viewport");
      const stats75 = await volya.call("level_stats");
      const lvl75 = await volya.call("debug_xr_level", {});
      assertEqual(lvl75.oversample, 1.0, "75% engine oversample stays 1.0");
      assertEqual(lvl75.target_size, [150, 150], "75% level target_size");
      assert(
        stats75.presentation_target === null || stats75.presentation_target[1] === false,
        `75% direct path bypasses presentation_target: ${JSON.stringify(stats75.presentation_target)}`,
      );
      const total75 = stats75.gpu_owners.targets.texture_bytes;
      assertEqual(total75, total1x, "75% and 100% direct paths allocate zero stereo eye target bytes");
      checkQuadrants(state.lastLayer, "75%");

      // 3. Supersampled `200%` (`2.0`): `XRWebGLLayer` stays at `1.0 * 1.25 = 1.25` (`200 × 200` per eye,
      //    avoiding Chromium's `xr_webgl_layer.cc` clamp), while `Renderer::render_stereo_world` allocates a
      //    `400 × 400` (`Rgba8` 4B + `Rg8` 2B + `Depth32Float` 4B = 10 B/texel) offscreen eye target and
      //    downsamples cleanly across 100% of both eye viewports.
      setVrRenderScale(2.0);
      session = await volya.xr.enter();
      session.stepFrame((t += 16));
      assertEqual(state.lastLayer.options.framebufferScaleFactor, 1.25, "200% keeps native 1.25 layer scale");
      assertEqual([state.lastLayer.eyeWidth, state.lastLayer.eyeHeight], [200, 200], "200% eye viewport stays 200x200");
      const stats2x = await volya.call("level_stats");
      const lvl2x = await volya.call("debug_xr_level", {});
      assertEqual(lvl2x.oversample, 2.0, "200% engine oversample is 2.0");
      assertEqual(lvl2x.target_size, [200, 200], "200% level target_size stays at 1.0x 200x200");
      assertEqual(stats2x.presentation_target, [[400, 400], true], "200% presentation target is 400x400");
      const supportsMv = volya.xr.supportsMultiview();
      const bytesPerTexel = supportsMv ? 20 : 10;
      const total2x = stats2x.gpu_owners.targets.texture_bytes;
      const eye2x = 400 * 400 * bytesPerTexel;
      checkQuadrants(state.lastLayer, "200%");

      // Stepping a 25 ms `xr_frame` (< 50 ms, > 10 ms) does NOT emit a complete `X` span
      // or duplicate `"xr video mode"`, while a 60 ms `xr_frame` (>= 50 ms) emits whole with
      // `engine` and its `engine.*` level sub-spans inside it (#1318).
      await volya.call("debug_frame_cost", { ms: 25 });
      session.stepFrame((t += 16));
      await volya.call("debug_frame_cost", { ms: 60 });
      session.stepFrame((t += 16));
      await volya.call("debug_frame_cost", { ms: 0 });
      await volya.xr.exit();

      const { text: diagText } = await volya.call("diagnostic_log");
      const diagEvents = JSON.parse(diagText).traceEvents.filter((e) => e.ts >= diagSinceUs);
      const xrModes = diagEvents.filter((e) => e.ph === "i" && e.name === "xr video mode").map((e) => e.args);
      assertEqual(
        xrModes,
        [
          {
            layer_width: 400,
            layer_height: 200,
            eye_width: 200,
            eye_height: 200,
            oversample: 1,
            multiview: "none",
          },
          {
            layer_width: 300,
            layer_height: 150,
            eye_width: 150,
            eye_height: 150,
            oversample: 1,
            multiview: "none",
          },
          {
            layer_width: 400,
            layer_height: 200,
            eye_width: 200,
            eye_height: 200,
            oversample: 2,
            multiview: supportsMv ? "ovr" : "none",
          },
        ],
        "xr video mode logged on XR layer/viewport/oversample changes without duplicates",
      );
      const xrComplete = diagEvents.filter((e) => e.ph === "X" && e.name === "xr_frame");
      assertEqual(xrComplete.length, 1, "only >= 50 ms xr_frame emitted as complete X event");
      assert(xrComplete[0].dur >= 50000, `long xr_frame dur ${xrComplete[0].dur}`);
      for (const childName of ["engine", "engine.physics", "engine.poses", "engine.particles", "engine.visibility"]) {
        assert(
          diagEvents.some(
            (e) =>
              e.ph === "X" &&
              e.name === childName &&
              e.ts >= xrComplete[0].ts - 1 &&
              e.ts <= xrComplete[0].ts + xrComplete[0].dur + 1,
          ),
          `long xr_frame includes child span ${childName}`,
        );
      }
      const timeCounters = diagEvents.filter((e) => e.ph === "C" && e.name === "time ms");
      for (const spanKey of ["xr_frame n", "engine.physics n", "engine.simulation n", "engine.poses n", "engine.particles n", "engine.visibility n"]) {
        assert(
          timeCounters.some((e) => (e.args?.[spanKey] ?? 0) > 0),
          `time ms counter includes ${spanKey}`,
        );
      }

      // 4. Live switching `150%` (`300 × 300` offscreen) -> `200%` (`400 × 400` offscreen) ->
      //    `100%` within an active XR session scales `Owner::Targets` by `eye2x - eye150` and
      //    returns cleanly to the direct `XRWebGLLayer` path (`post.used === false`).
      setVrRenderScale(1.5);
      session = await volya.xr.enter();
      session.stepFrame((t += 16));
      const stats150 = await volya.call("level_stats");
      const eye150 = 300 * 300 * bytesPerTexel;
      assertEqual(stats150.presentation_target, [[300, 300], true], "150% presentation target is 300x300");
      setVrRenderScale(2.0);
      session.stepFrame((t += 16));
      const stats200 = await volya.call("level_stats");
      assertEqual(stats200.presentation_target, [[400, 400], true], "200% live presentation target is 400x400");
      assertEqual(
        stats200.gpu_owners.targets.texture_bytes - stats150.gpu_owners.targets.texture_bytes,
        eye2x - eye150,
        "150% vs 200% offscreen eye target byte delta",
      );
      setVrRenderScale(1.0);
      session.stepFrame((t += 16));
      const statsBack1x = await volya.call("level_stats");
      assertEqual(
        statsBack1x.presentation_target,
        [[400, 400], false],
        "returning to 100% switches back to direct path (post.used = false)",
      );
      checkQuadrants(state.lastLayer, "100% restored");
      await volya.xr.exit();

      // 5. Fallback when `getNativeFramebufferScaleFactor` is absent: `75%` passes `0.75`,
      //    while `100%` and `200%` omit `framebufferScaleFactor`.
      delete globalThis.XRWebGLLayer.getNativeFramebufferScaleFactor;
      state.layerInits.length = 0;
      setVrRenderScale(0.75);
      await volya.xr.enter();
      await volya.xr.exit();
      setVrRenderScale(2.0);
      await volya.xr.enter();
      await volya.xr.exit();
      assertEqual(
        state.layerInits,
        [
          { antialias: false, depth: true, stencil: false, framebufferScaleFactor: 0.75 },
          { antialias: false, depth: true, stencil: false },
        ],
        "fallback layerInit when getNativeFramebufferScaleFactor is absent",
      );
      return `direct 75%/100% + supersampled 150%=${eye150}B 200%=${eye2x}B`;
    } finally {
      clearVrSettings();
      await volya.call("debug_frame_cost", { ms: 0 });
      await volya.call("debug_xr_level", { on: false });
      await volya.call("debug_draw", {});
      await volya.xr.exit();
    }
  },

  "WebXR XRProjectionLayer (texture-array) multiview lifecycle, native scaleFactor, live rescaling, fixedFoveation sync, and XRWebGLLayer fallback": async () => {
    const { clearVrSettings, createXr, setVrFoveation, setVrRenderScale } =
      await import(`${base}xr.js`);
    clearVrSettings();
    try {
      // 1. Live engine integration with `XRWebGLBinding` present:
      //    - When `volya.xr.supportsMultiview()` holds, `volya.xr.enter()` selects `XRProjectionLayer`
      //      (`texture-array`) at `nativeScale * 1.0 = 1.25` (`200 × 200`), renders both eyes' quadrants
      //      into layers 0 and 1, logs `multiview` in `"xr video mode"`, and falls back to
      //      `XRWebGLLayer` when `debug_render { multiview: false }`.
      //    - When `volya.xr.supportsMultiview()` is false (e.g. ANGLE Metal without `OVR_multiview2`),
      //      `volya.xr.enter()` skips `createProjectionLayer` and falls back cleanly to `XRWebGLLayer`.
      const { state: liveState } = installMockWebXR({
        supported: true,
        layers: true,
        nativeScaleFactor: 1.25,
        baseEyeWidth: 160,
        baseEyeHeight: 160,
      });
      await volya.call("debug_cursor_shown", { on: false });
      await volya.call("debug_xr_level", { on: true });
      await volya.call("debug_draw_stereo_world");

      const liveMv = volya.xr.supportsMultiview();
      const diagSinceUs = Math.floor((performance.timeOrigin + performance.now()) * 1000);
      let liveSession = await volya.xr.enter();
      liveSession.stepFrame(16);

      if (liveMv) {
        assertEqual(volya.xr.isProjectionLayer(), true, "live multiview uses XRProjectionLayer");
        assertEqual(liveState.projLayerInits.length, 1, "created one XRProjectionLayer");
        assertEqual(liveState.projLayerInits[0].scaleFactor, 1.25, "100% multiplies nativeScale 1.25");
        assertEqual(liveState.lastProjLayer.eyeWidth, 200, "native 1.25x projection layer width 200");
        const px = liveState.lastProjLayer.readPixels();
        assertEqual(pixelAt(px, 400, 20, 180), [255, 0, 0, 255], "layer 0 top-left red");
        assertEqual(pixelAt(px, 400, 200 + 180, 20), [255, 255, 0, 255], "layer 1 bottom-right yellow");
        await volya.xr.exit();

        await volya.call("debug_render", { multiview: false });
        assertEqual(volya.xr.supportsMultiview(), false, "debug_render disabled multiview");
        liveSession = await volya.xr.enter();
        liveSession.stepFrame(32);
        assertEqual(volya.xr.isProjectionLayer(), false, "disabled multiview falls back to XRWebGLLayer");
        await volya.xr.exit();
        await volya.call("debug_render", { multiview: true });
      } else {
        assertEqual(volya.xr.isProjectionLayer(), false, "without OVR_multiview2 falls back to XRWebGLLayer");
        assertEqual(liveState.projLayerInits.length, 0, "did not create XRProjectionLayer without multiview");
        assert(liveState.lastLayer !== null, "created fallback XRWebGLLayer");
        const px = liveState.lastLayer.readPixels();
        assertEqual(pixelAt(px, 400, 20, 180), [255, 0, 0, 255], "fallback left top-left red");
        assertEqual(pixelAt(px, 400, 200 + 180, 20), [255, 255, 0, 255], "fallback right bottom-right yellow");
        await volya.xr.exit();
      }

      const { text: diagText } = await volya.call("diagnostic_log");
      const xrModes = JSON.parse(diagText)
        .traceEvents.filter((e) => e.ts >= diagSinceUs && e.ph === "i" && e.name === "xr video mode")
        .map((e) => e.args);
      assert(xrModes.length >= 1, "logged xr video mode");
      const liveStats = await volya.call("level_stats");
      assertEqual(
        xrModes[0].multiview,
        liveMv ? liveStats.multiview : "none",
        "xr video mode reports live multiview mode",
      );
      assert(!("msaa" in xrModes[0]), "xr video mode omits msaa (#1348)");

      // 2. Full `XRWebGLBinding` + `createProjectionLayer({ textureType: "texture-array" })`
      //    coordinator lifecycle across `0.75`, `1.0`, `1.5`, live `syncRenderScale`, runtime
      //    `> nativeScale` fallback, `fixedFoveation` sync, `imageIndex`
      //    view ordering, `makeXRCompatible()` retry, and fallback paths:
      const { state } = installMockWebXR({
        supported: true,
        layers: true,
        nativeScaleFactor: 1.25,
        baseEyeWidth: 160,
        baseEyeHeight: 160,
      });
      let mvSupported = true;
      let compatCalls = 0;
      const mvFrames = [];
      const sbsFrames = [];
      const renderScales = [];
      const mockGl = {
        RGBA8: 0x8058,
        async makeXRCompatible() {
          compatCalls += 1;
        },
      };
      const mockEngine = {
        webgl_context: () => mockGl,
        xr_supports_multiview: () => mvSupported,
        xr_set_eye_height: () => {},
        xr_set_render_scale: (s) => renderScales.push(s),
        xr_set_active: () => {},
        xr_reanchor: () => {},
        xr_anchor_if_needed: () => {},
        input_capture: () => false,
        cursor_shown: () => false,
        level_controls: () => 0,
        xr_frame_multiview: (time, colorTexture, ew, eh, head, views, ray) => {
          mvFrames.push({
            time,
            colorTexture,
            ew,
            eh,
            head: Array.from(head),
            views: Array.from(views),
            rayLen: ray.length,
          });
        },
        xr_frame: (time, fb, lw, lh, head, views, ray) => {
          sbsFrames.push({ time, fb, lw, lh, viewsLen: views.length, rayLen: ray.length });
        },
      };
      const coordinator = createXr({
        getEngine: () => mockEngine,
        send: () => {},
        setXrInputActive: () => {},
        releaseFlatInput: () => {},
        afterFrame: () => {},
        onVisibilityChange: () => {},
        onSessionEnded: () => {},
        onFrameError: (err) => {
          throw err;
        },
      });

      // 2a. `100%` render scale multiplies `nativeScale * 1.0 = 1.25` (`200×200`) with `engineOversample = 1.0`,
      //     retries `XRWebGLBinding` after `gl.makeXRCompatible()`, syncs `fixedFoveation`,
      //     and orders views via `subImage.imageIndex`:
      setVrRenderScale(1.0);
      setVrFoveation(0.25);
      state.failFirstBindingCompat = true;
      state.reverseViewsOrder = true;
      let s = await coordinator.enter();
      assertEqual(compatCalls, 1, "retried XRWebGLBinding after gl.makeXRCompatible()");
      assertEqual(coordinator.isProjectionLayer(), true, "active XRProjectionLayer");
      assertEqual(
        state.requests.at(-1).options,
        { optionalFeatures: ["layers"] },
        "requested optional layers feature",
      );
      assert(
        state.nativeScaleQueries.length === 1 && state.nativeScaleQueries[0] === s,
        "XRProjectionLayer queries XRWebGLLayer.getNativeFramebufferScaleFactor(session)",
      );
      assertEqual(
        state.projLayerInits,
        [{ textureType: "texture-array", colorFormat: 0x8058, depthFormat: false, scaleFactor: 1.25 }],
        "100% createProjectionLayer passes scaleFactor = nativeScale * 1.0 (1.25)",
      );
      assertEqual(
        [state.lastProjLayer.eyeWidth, state.lastProjLayer.eyeHeight],
        [200, 200],
        "100% projection layer allocates 200x200 native panel-matched eye size",
      );
      assertEqual(state.lastSession.renderState.layers, [state.lastProjLayer], "session layers updated");
      assertEqual(state.lastProjLayer.fixedFoveation, 0.25, "projLayer initial fixedFoveation 0.25");
      assertEqual(renderScales.at(-1), 1.0, "100% engine oversample is 1.0");

      setVrFoveation(1.0);
      coordinator.syncFoveation();
      assertEqual(state.lastProjLayer.fixedFoveation, 1.0, "syncFoveation updates projLayer.fixedFoveation live");

      s.stepFrame(100);
      assertEqual(mvFrames.length, 1, "stepped xr_frame_multiview");
      assertEqual(sbsFrames.length, 0, "did not call xr_frame");
      assertEqual([mvFrames[0].ew, mvFrames[0].eh], [200, 200], "passed 200x200 native eye size");
      assertEqual(mvFrames[0].colorTexture, state.lastProjLayer.colorTexture, "passed subImage.colorTexture");
      assert(
        mvFrames[0].views[0] < 0 && mvFrames[0].views[27] > 0,
        `subImage.imageIndex routed left eye (${mvFrames[0].views[0]}) to slot 0 and right eye (${mvFrames[0].views[27]}) to slot 1`,
      );
      state.reverseViewsOrder = false;

      // 2b. Live `syncRenderScale()` mid-session across `0.75` (`0.9375` -> `150×150`), `1.5`
      //     (`1.875` -> `300×300`), and `0.8` (`1.0` -> omits `scaleFactor`, `160×160`) recreates
      //     `projLayer`, calls `session.updateRenderState({ layers: [nextLayer] })`, and keeps
      //     `engineOversample === 1.0`:
      const firstProjLayer = state.lastProjLayer;
      setVrRenderScale(0.75);
      coordinator.syncRenderScale();
      assert(state.lastProjLayer !== firstProjLayer, "live 75% recreated XRProjectionLayer");
      assert(
        Math.abs(state.projLayerInits.at(-1).scaleFactor - 0.9375) < 1e-6,
        `75% scaleFactor 0.9375, got ${state.projLayerInits.at(-1).scaleFactor}`,
      );
      assertEqual(state.lastSession.renderState.layers, [state.lastProjLayer], "live 75% updated session layers");
      assertEqual(state.lastProjLayer.fixedFoveation, 1.0, "live recreated projLayer preserved fixedFoveation");
      assertEqual(renderScales.at(-1), 1.0, "75% keeps engine oversample at 1.0");
      s.stepFrame(116);
      assertEqual([mvFrames.at(-1).ew, mvFrames.at(-1).eh], [150, 150], "75% dispatches 150x150 eye size");

      const secondProjLayer = state.lastProjLayer;
      setVrRenderScale(1.5);
      coordinator.syncRenderScale();
      assert(state.lastProjLayer !== secondProjLayer, "live 150% recreated XRProjectionLayer");
      assert(
        Math.abs(state.projLayerInits.at(-1).scaleFactor - 1.875) < 1e-6,
        `150% scaleFactor 1.875, got ${state.projLayerInits.at(-1).scaleFactor}`,
      );
      assertEqual(state.lastSession.renderState.layers, [state.lastProjLayer], "live 150% updated session layers");
      assertEqual(renderScales.at(-1), 1.0, "150% native XRProjectionLayer keeps engine oversample at 1.0");
      s.stepFrame(132);
      assertEqual([mvFrames.at(-1).ew, mvFrames.at(-1).eh], [300, 300], "150% dispatches 300x300 eye size");

      setVrRenderScale(0.8);
      coordinator.syncRenderScale();
      assertEqual(
        state.projLayerInits.at(-1),
        { textureType: "texture-array", colorFormat: 0x8058, depthFormat: false },
        "80% * 1.25 === 1.0 omits scaleFactor",
      );
      assertEqual(renderScales.at(-1), 1.0, "80% keeps engine oversample at 1.0");
      s.stepFrame(148);
      assertEqual([mvFrames.at(-1).ew, mvFrames.at(-1).eh], [160, 160], "80% dispatches 160x160 eye size");

      await coordinator.exit();
      assertEqual(coordinator.isProjectionLayer(), false, "exit clears projLayer");

      // 2c. Pre-session `0.75` and `1.5`, plus fallback when a runtime rejects `scaleFactor > nativeScale`:
      setVrRenderScale(0.75);
      s = await coordinator.enter();
      assert(Math.abs(state.projLayerInits.at(-1).scaleFactor - 0.9375) < 1e-6, "enterSession 75% scaleFactor 0.9375");
      assertEqual(renderScales.at(-1), 1.0, "enterSession 75% engine oversample 1.0");
      await coordinator.exit();

      setVrRenderScale(1.5);
      s = await coordinator.enter();
      assert(Math.abs(state.projLayerInits.at(-1).scaleFactor - 1.875) < 1e-6, "enterSession 150% scaleFactor 1.875");
      assertEqual(renderScales.at(-1), 1.0, "enterSession 150% engine oversample 1.0");
      await coordinator.exit();

      state.maxProjScaleFactor = 1.25;
      state.projLayerInits.length = 0;
      setVrRenderScale(1.5);
      s = await coordinator.enter();
      assertEqual(state.projLayerInits.length, 2, "retried createProjectionLayer at nativeScale when > nativeScale rejected");
      assert(Math.abs(state.projLayerInits[0].scaleFactor - 1.875) < 1e-6, "first tried 1.875");
      assertEqual(state.projLayerInits[1].scaleFactor, 1.25, "fell back to nativeScale 1.25");
      assertEqual(renderScales.at(-1), 1.5, "fallback forwards engineOversample = 1.5");
      await coordinator.exit();
      state.maxProjScaleFactor = null;

      // 2d. Graceful fallback to `XRWebGLLayer` when `createProjectionLayer` throws,
      //     when `"layers"` is absent from `session.enabledFeatures`, or when `xr_supports_multiview()` is false:
      setVrRenderScale(1.0);
      state.throwCreateProjectionLayer = true;
      s = await coordinator.enter();
      assertEqual(coordinator.isProjectionLayer(), false, "throw in createProjectionLayer falls back to XRWebGLLayer");
      assertEqual(state.lastLayer.options.framebufferScaleFactor, 1.25, "fallback XRWebGLLayer uses nativeScaleFactor 1.25");
      s.stepFrame(164);
      assertEqual(sbsFrames.length, 1, "fallback dispatches xr_frame");
      await coordinator.exit();
      state.throwCreateProjectionLayer = false;

      state.enabledFeatures = ["local"];
      s = await coordinator.enter();
      assertEqual(coordinator.isProjectionLayer(), false, "missing layers in enabledFeatures falls back to XRWebGLLayer");
      await coordinator.exit();
      state.enabledFeatures = ["layers"];

      mvSupported = false;
      const beforeProjCount = state.projLayerInits.length;
      s = await coordinator.enter();
      assertEqual(coordinator.isProjectionLayer(), false, "xr_supports_multiview() === false falls back to XRWebGLLayer");
      assertEqual(state.projLayerInits.length, beforeProjCount, "did not call createProjectionLayer when multiview unsupported");
      await coordinator.exit();

      return `liveMv=${liveMv} projLayer+fallback verified`;
    } finally {
      clearVrSettings();
      await volya.call("debug_render", { multiview: true });
      await volya.call("debug_xr_level", { on: false });
      await volya.call("debug_draw", {});
      await volya.xr.exit();
    }
  },

  "Live XR eye resolution propagates to App::xr_video_mode across xr_frame, xr_frame_multiview, live render-scale updates, pre-active launch, and XR exit": async () => {
    const { clearVrSettings, setVrRenderScale } = await import(`${base}xr.js`);
    clearVrSettings();
    const LOCKED = ["check_fullscreen", "list_resolution", "track_ssample", "check_vsync", "check_60hz"];
    const ctrlOf = (snap, name) => snap.options.controls.find((c) => c.name === name);
    try {
      // 1. Flat baseline (`App` opened before XR): `xr_video_mode === null`, `supersample === 2`,
      //    all flat display controls enabled (`1024x768`, `r__supersample = 2`).
      let snap = await volya.call("debug_xr_options", { on: true });
      assertEqual(snap.xr_video_mode, null, "flat xr_video_mode is null");
      assertEqual(snap.scene_supersample, 2, "flat scene_supersample is 2");
      for (const name of LOCKED) {
        assertEqual(ctrlOf(snap, name)?.enabled, true, `flat ${name} enabled`);
      }
      assertEqual(ctrlOf(snap, "list_resolution")?.value, "1024x768", "flat list_resolution");
      assertEqual(ctrlOf(snap, "track_ssample")?.value, "2", "flat track_ssample");

      // 2. Entering `XRWebGLLayer` (`xr_frame`, `160 * 1.25 = 200×200` per eye) locks all five
      //    flat video controls, shows `"200x200"` and `"1"`, and forces `scene_supersample === 1`;
      //    exiting XR restores flat values and `scene_supersample === 2`.
      installMockWebXR({
        supported: true,
        layers: false,
        nativeScaleFactor: 1.25,
        baseEyeWidth: 160,
        baseEyeHeight: 176,
      });
      let session = await volya.xr.enter();
      session.stepFrame(16);
      snap = await volya.call("debug_xr_options", {});
      assertEqual(snap.xr_video_mode, [200, 220], "xr_frame propagated 200x220 to App::xr_video_mode");
      assertEqual(snap.scene_supersample, 1, "VR forces scene_supersample to 1");
      for (const name of LOCKED) {
        assertEqual(ctrlOf(snap, name)?.enabled, false, `VR ${name} disabled`);
      }
      assertEqual(ctrlOf(snap, "list_resolution")?.value, "200x220", "VR list_resolution shows 200x220");
      assertEqual(ctrlOf(snap, "track_ssample")?.value, "1", "VR track_ssample shows 1");

      await volya.xr.exit();
      snap = await volya.call("debug_xr_options", {});
      assertEqual(snap.xr_video_mode, null, "exit cleared App::xr_video_mode to null");
      assertEqual(snap.scene_supersample, 2, "exit restored flat scene_supersample 2");
      for (const name of LOCKED) {
        assertEqual(ctrlOf(snap, name)?.enabled, true, `restored ${name} enabled after XR exit`);
      }
      assertEqual(ctrlOf(snap, "list_resolution")?.value, "1024x768", "restored flat list_resolution");
      assertEqual(ctrlOf(snap, "track_ssample")?.value, "2", "restored flat track_ssample");

      // 3. Launching `App` while XR is already active (after `xr_frame` ran during splash) applies
      //    `XR_EYE_RESOLUTION` on `App` startup, and `xr_frame_multiview` / live rescaling updates
      //    `App::xr_video_mode` in place.
      await volya.call("debug_xr_options", { on: false });
      installMockWebXR({
        supported: true,
        layers: true,
        nativeScaleFactor: 1.25,
        baseEyeWidth: 160,
        baseEyeHeight: 160,
      });
      setVrRenderScale(1.5);
      session = await volya.xr.enter();
      session.stepFrame(32);
      snap = await volya.call("debug_xr_options", { on: true });
      const expectedPre = volya.xr.isProjectionLayer() ? [300, 300] : [200, 200];
      assertEqual(snap.xr_video_mode, expectedPre, "newly launched App inherited active XR eye resolution");
      assertEqual(
        ctrlOf(snap, "list_resolution")?.value,
        `${expectedPre[0]}x${expectedPre[1]}`,
        "newly launched App Options shows active XR eye resolution",
      );
      assertEqual(ctrlOf(snap, "list_resolution")?.enabled, false, "newly launched App Options locked in VR");

      if (volya.xr.isProjectionLayer()) {
        setVrRenderScale(0.75);
        session.stepFrame(48);
        snap = await volya.call("debug_xr_options", {});
        assertEqual(snap.xr_video_mode, [150, 150], "live XRProjectionLayer rescale updated App::xr_video_mode");
        assertEqual(ctrlOf(snap, "list_resolution")?.value, "150x150", "Options updated to 150x150");
      }

      // Direct `wasm.xr_frame_multiview` call (`2064 × 2208` per eye) updates `App::xr_video_mode`
      // on every platform (including macOS ANGLE Metal where `OVR_multiview2` is absent):
      const wasm = await import(`${base}pkg/volya_engine_web.js`);
      const gl = wasm.webgl_context();
      const mvTex = gl.createTexture();
      try {
        const head = new Float32Array([0, 0, 0, 0, 0, 0, 1]);
        const proj = glFrustum(-1.0, 1.0, -1.0, 1.0);
        const views = new Float32Array(54);
        views[0] = -0.032;
        views[6] = 1;
        views.set(proj, 7);
        views[25] = 2064;
        views[26] = 2208;
        views[27] = 0.032;
        views[33] = 1;
        views.set(proj, 34);
        views[52] = 2064;
        views[53] = 2208;
        wasm.xr_frame_multiview(64, mvTex, 2064, 2208, head, views, new Float32Array(0));
        snap = await volya.call("debug_xr_options", {});
        assertEqual(snap.xr_video_mode, [2064, 2208], "xr_frame_multiview propagated 2064x2208 to App::xr_video_mode");
        assertEqual(ctrlOf(snap, "list_resolution")?.value, "2064x2208", "Options updated to 2064x2208");
      } finally {
        gl.deleteTexture(mvTex);
      }

      await volya.xr.exit();
      snap = await volya.call("debug_xr_options", {});
      assertEqual(snap.xr_video_mode, null, "second XR exit cleared App::xr_video_mode");
      assertEqual(ctrlOf(snap, "list_resolution")?.value, "1024x768", "second XR exit restored 1024x768");
      return "App::xr_video_mode verified across xr_frame, xr_frame_multiview, pre-active launch, and exit";
    } finally {
      clearVrSettings();
      await volya.call("debug_xr_options", { on: false });
      await volya.xr.exit();
    }
  },

  "XRWebGLBinding.nativeProjectionScaleFactor precedence on XRProjectionLayer, fallbacks to getNativeFramebufferScaleFactor and 1.0, and XR projection layer telemetry":
    async () => {
      const { clearVrSettings, createXr, readProjectionNativeScale, setVrRenderScale } =
        await import(`${base}xr.js`);
      clearVrSettings();
      await volya.diagnostics.restart(volya.call);
      try {
        // 1. Quest 3 (`OculusBrowser/157.0`): `XRWebGLLayer.getNativeFramebufferScaleFactor(session)`
        //    returns `1.0` (`1680 × 1797` baseline), while `binding.nativeProjectionScaleFactor` is
        //    `1.2286` (`2064 × 2208` physical panel resolution at `100%` render scale).
        const { state } = installMockWebXR({
          supported: true,
          layers: true,
          nativeScaleFactor: 1.0,
          nativeProjectionScaleFactor: 1.2286,
          baseEyeWidth: 1680,
          baseEyeHeight: 1797,
        });
        const mvFrames = [];
        const renderScales = [];
        const mockGl = { RGBA8: 0x8058 };
        const mockEngine = {
          webgl_context: () => mockGl,
          xr_supports_multiview: () => true,
          xr_set_eye_height: () => {},
          xr_set_render_scale: (s) => renderScales.push(s),
          xr_set_active: () => {},
          xr_reanchor: () => {},
          xr_anchor_if_needed: () => {},
          input_capture: () => false,
          cursor_shown: () => false,
          level_controls: () => 0,
          xr_frame_multiview: (_time, _tex, ew, eh) => {
            mvFrames.push([ew, eh]);
          },
          xr_frame: () => {},
        };
        const coordinator = createXr({
          getEngine: () => mockEngine,
          send: () => {},
          setXrInputActive: () => {},
          releaseFlatInput: () => {},
          afterFrame: () => {},
          onVisibilityChange: () => {},
          onSessionEnded: () => {},
          onFrameError: (err) => {
            throw err;
          },
        });

        const diagSinceUs = Math.floor((performance.timeOrigin + performance.now()) * 1000);

        setVrRenderScale(1.0);
        let s = await coordinator.enter();
        assertEqual(coordinator.isProjectionLayer(), true, "Quest 3 mock uses XRProjectionLayer");
        assertEqual(
          readProjectionNativeScale({ nativeProjectionScaleFactor: 1.2286 }, s),
          1.2286,
          "readProjectionNativeScale prefers binding.nativeProjectionScaleFactor over 1.0 framebuffer scale",
        );
        assertEqual(
          state.projNativeScaleQueries,
          [s],
          "queried binding.nativeProjectionScaleFactor on session binding",
        );
        assertEqual(
          state.projLayerInits,
          [{ textureType: "texture-array", colorFormat: 0x8058, depthFormat: false, scaleFactor: 1.2286 }],
          "100% passes scaleFactor = binding.nativeProjectionScaleFactor (1.2286)",
        );
        assertEqual(
          [state.lastProjLayer.eyeWidth, state.lastProjLayer.eyeHeight],
          [2064, 2208],
          "100% allocates Quest 3 panel-matched 2064x2208 instead of 1680x1797 baseline",
        );
        assertEqual(renderScales.at(-1), 1.0, "100% keeps engineOversample = 1.0");
        s.stepFrame(16);
        assertEqual(mvFrames.at(-1), [2064, 2208], "xr_frame_multiview receives 2064x2208 per eye");

        // Live `75%` (`0.75 * 1.2286 = 0.92145` -> `1548 × 1656`) and `150%` (`1.5 * 1.2286 = 1.8429`
        // -> `3096 × 3312`) scale relative to `binding.nativeProjectionScaleFactor`:
        setVrRenderScale(0.75);
        coordinator.syncRenderScale();
        assert(
          Math.abs(state.projLayerInits.at(-1).scaleFactor - 0.75 * 1.2286) < 1e-6,
          `75% scales nativeProjectionScaleFactor: got ${state.projLayerInits.at(-1).scaleFactor}`,
        );
        s.stepFrame(32);
        assertEqual(mvFrames.at(-1), [1548, 1656], "75% dispatches 1548x1656 per eye");

        setVrRenderScale(1.5);
        coordinator.syncRenderScale();
        assert(
          Math.abs(state.projLayerInits.at(-1).scaleFactor - 1.5 * 1.2286) < 1e-6,
          `150% scales nativeProjectionScaleFactor: got ${state.projLayerInits.at(-1).scaleFactor}`,
        );
        s.stepFrame(48);
        assertEqual(mvFrames.at(-1), [3096, 3312], "150% dispatches 3096x3312 per eye");
        await coordinator.exit();

        // Fallback `XRWebGLLayer` continues using `XRWebGLLayer.getNativeFramebufferScaleFactor(session)`
        // (`1.0` -> omits `framebufferScaleFactor`), ignoring `binding.nativeProjectionScaleFactor`:
        setVrRenderScale(1.0);
        state.throwCreateProjectionLayer = true;
        state.layerInits.length = 0;
        await coordinator.enter();
        assertEqual(coordinator.isProjectionLayer(), false, "fell back to XRWebGLLayer");
        assertEqual(
          state.layerInits,
          [{ antialias: false, depth: true, stencil: false }],
          "XRWebGLLayer fallback uses getNativeFramebufferScaleFactor (1.0), not nativeProjectionScaleFactor",
        );
        await coordinator.exit();
        state.throwCreateProjectionLayer = false;

        // 2. Absent or invalid `binding.nativeProjectionScaleFactor` falls back to
        //    `XRWebGLLayer.getNativeFramebufferScaleFactor(session)` (`1.25`):
        state.baseEyeWidth = 400;
        state.baseEyeHeight = 400;
        state.nativeScaleFactor = 1.25;
        for (const [label, invalidProjScale] of [
          ["undefined", undefined],
          ["zero", 0],
          ["negative", -0.5],
          ["NaN", Number.NaN],
          ["Infinity", Number.POSITIVE_INFINITY],
          [
            "throwing",
            () => {
              throw new DOMException("Binding invalidated", "InvalidStateError");
            },
          ],
        ]) {
          state.nativeProjectionScaleFactor = invalidProjScale;
          state.projLayerInits.length = 0;
          s = await coordinator.enter();
          assertEqual(
            state.projLayerInits,
            [{ textureType: "texture-array", colorFormat: 0x8058, depthFormat: false, scaleFactor: 1.25 }],
            `fallback to getNativeFramebufferScaleFactor (1.25) when nativeProjectionScaleFactor is ${label}`,
          );
          assertEqual(
            [state.lastProjLayer.eyeWidth, state.lastProjLayer.eyeHeight],
            [500, 500],
            `fallback 500x500 eye size (${label})`,
          );
          await coordinator.exit();
        }

        // 3. When BOTH `binding.nativeProjectionScaleFactor` and `XRWebGLLayer.getNativeFramebufferScaleFactor`
        //    are absent or invalid, `buildProjectionLayer` falls back to `1.0` (omitting `scaleFactor` at
        //    `100%` and passing `0.75` at `75%`):
        state.nativeProjectionScaleFactor = undefined;
        delete globalThis.XRWebGLLayer.getNativeFramebufferScaleFactor;
        state.projLayerInits.length = 0;
        setVrRenderScale(1.0);
        await coordinator.enter();
        assertEqual(
          readProjectionNativeScale({}, {}),
          1.0,
          "readProjectionNativeScale falls back to 1.0 when both sources are absent",
        );
        await coordinator.exit();
        setVrRenderScale(0.75);
        await coordinator.enter();
        await coordinator.exit();
        assertEqual(
          state.projLayerInits,
          [
            { textureType: "texture-array", colorFormat: 0x8058, depthFormat: false },
            { textureType: "texture-array", colorFormat: 0x8058, depthFormat: false, scaleFactor: 0.75 },
          ],
          "1.0 fallback when both nativeProjectionScaleFactor and getNativeFramebufferScaleFactor are absent",
        );

        // 4. Verify `"XR projection layer"` diagnostic telemetry across all three scale regimes:
        const { text: diagText } = await volya.call("diagnostic_log");
        const projEvents = JSON.parse(diagText)
          .traceEvents.filter((e) => e.ts >= diagSinceUs && e.ph === "i" && e.name === "XR projection layer")
          .map((e) => e.args);
        assertEqual(
          projEvents.length,
          3 + 6 + 2,
          "logged XR projection layer only for applied XRProjectionLayer instances (never on XRWebGLLayer fallback)",
        );
        assertEqual(
          projEvents[0],
          {
            applied_scale_factor: 1.229,
            native_framebuffer_scale: 1,
            native_projection_scale: 1.229,
            render_scale: 1,
          },
          "Quest 3 100% XR projection layer telemetry (3-decimal trace formatting)",
        );
        assert(
          Math.abs(projEvents[1].applied_scale_factor - 0.75 * 1.2286) < 1e-3 &&
            projEvents[1].render_scale === 0.75 &&
            Math.abs(projEvents[1].native_projection_scale - 1.2286) < 1e-3 &&
            projEvents[1].native_framebuffer_scale === 1,
          `Quest 3 75% telemetry: ${JSON.stringify(projEvents[1])}`,
        );
        assert(
          Math.abs(projEvents[2].applied_scale_factor - 1.5 * 1.2286) < 1e-3 &&
            projEvents[2].render_scale === 1.5 &&
            Math.abs(projEvents[2].native_projection_scale - 1.2286) < 1e-3 &&
            projEvents[2].native_framebuffer_scale === 1,
          `Quest 3 150% telemetry: ${JSON.stringify(projEvents[2])}`,
        );
        assertEqual(
          projEvents[3],
          {
            applied_scale_factor: 1.25,
            native_framebuffer_scale: 1.25,
            render_scale: 1,
          },
          "fallback to native_framebuffer_scale omits absent native_projection_scale",
        );
        assertEqual(
          projEvents.slice(-2),
          [
            { applied_scale_factor: 1, render_scale: 1 },
            { applied_scale_factor: 0.75, render_scale: 0.75 },
          ],
          "1.0 fallback telemetry omits both absent native scales",
        );

        // 5. `relogProjectionLayer()` re-records the active projection layer's telemetry when a
        //    fresh gameplay diagnostic session begins after `enterSession` (`game-ui.js` VR Play flow):
        setVrRenderScale(1.0);
        installMockWebXR({
          supported: true,
          layers: true,
          nativeScaleFactor: 1.0,
          nativeProjectionScaleFactor: 1.2286,
          baseEyeWidth: 1680,
          baseEyeHeight: 1797,
        });
        await coordinator.enter();
        await volya.diagnostics.restart(volya.call);
        coordinator.relogProjectionLayer();
        const freshEvents = JSON.parse((await volya.call("diagnostic_log")).text).traceEvents.filter(
          (e) => e.ph === "i" && e.name === "XR projection layer",
        );
        assertEqual(
          freshEvents.map((e) => e.args),
          [
            {
              applied_scale_factor: 1.229,
              native_framebuffer_scale: 1,
              native_projection_scale: 1.229,
              render_scale: 1,
            },
          ],
          "relogProjectionLayer preserves XR projection layer telemetry into fresh diagnostic session",
        );
        await coordinator.exit();
        return "nativeProjectionScaleFactor 2064x2208 + fallbacks + telemetry verified";
      } finally {
        clearVrSettings();
      }
    },
};
