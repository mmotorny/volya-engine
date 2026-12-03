// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

// WebXR (`immersive-vr`) session lifecycle, stereo world + world-space UI loop
// and `xr-standard` Touch / OpenXR controller input (docs/architecture/vr.md).

import * as diagnostics from "./diagnostics.js";

const AXIS_EPSILON = 0.02;
const GRIP_PRESS = 0.8;
const GRIP_RELEASE = 0.6;
const TRIGGER_PRESS = 0.6;
const TRIGGER_RELEASE = 0.4;
const SNAP_TURN_PRESS = 0.65;
const SNAP_TURN_RELEASE = 0.35;
const SNAP_TURN_RAD = Math.PI / 6;
const FLOATS_PER_VIEW = 27;

export const VR_PLAYER_HEIGHT_KEY = "volya-engine.vr-player-height";
export const DEFAULT_VR_PLAYER_HEIGHT_CM = 165;
export const MIN_VR_PLAYER_HEIGHT_CM = 150;
export const MAX_VR_PLAYER_HEIGHT_CM = 210;
export const CROWN_TO_EYE_CM = 12;

export const VR_RENDER_SCALE_KEY = "volya-engine.vr-render-scale";
export const DEFAULT_VR_RENDER_SCALE = 1.0;
export const MIN_VR_RENDER_SCALE = 0.5;
export const MAX_VR_RENDER_SCALE = 2.0;

export const VR_FOVEATION_KEY = "volya-engine.vr-foveation";
export const DEFAULT_VR_FOVEATION = 0.25;
export const VR_FOVEATION_LEVELS = Object.freeze([0, 0.25, 0.5, 1.0]);

const NAMED_VR_FOVEATION = {
  off: 0,
  low: 0.25,
  medium: 0.5,
  high: 1.0,
};

function clampPlayerHeightCm(raw) {
  const n = typeof raw === "number" ? raw : Number.parseFloat(String(raw ?? ""));
  if (!Number.isFinite(n)) return DEFAULT_VR_PLAYER_HEIGHT_CM;
  const clamped = Math.min(MAX_VR_PLAYER_HEIGHT_CM, Math.max(MIN_VR_PLAYER_HEIGHT_CM, n));
  return Math.round(clamped);
}

/**
 * Player-configured standing VR height in centimetres (`[150, 210]`, integer,
 * defaulting to `165 cm` -> `1.53 m` eye height).
 */
export function vrPlayerHeightCm() {
  if (globalThis.volyaVrPlayerHeight !== undefined) {
    return clampPlayerHeightCm(globalThis.volyaVrPlayerHeight);
  }
  try {
    const stored = localStorage.getItem(VR_PLAYER_HEIGHT_KEY);
    if (stored !== null) return clampPlayerHeightCm(stored);
  } catch {
    // Storage refused.
  }
  return DEFAULT_VR_PLAYER_HEIGHT_CM;
}

/**
 * Standing VR eye height in metres (`(cm - 12) / 100` in `[1.38, 1.98]`,
 * e.g. `165 cm -> 1.53 m`, `180 cm -> 1.68 m`).
 */
export function vrEyeHeightMeters(cm = vrPlayerHeightCm()) {
  return (clampPlayerHeightCm(cm) - CROWN_TO_EYE_CM) / 100;
}

/**
 * Persists the standing VR player height (`[150, 210]` integer cm) and syncs
 * the derived eye height in metres to the live engine.
 */
export function setVrPlayerHeightCm(cm) {
  const heightCm = clampPlayerHeightCm(cm);
  if (globalThis.volyaVrPlayerHeight !== undefined) {
    globalThis.volyaVrPlayerHeight = heightCm;
  }
  try {
    localStorage.setItem(VR_PLAYER_HEIGHT_KEY, String(heightCm));
  } catch {
    // Storage refused.
  }
  globalThis.volya?.xr?.syncEyeHeight?.();
  return heightCm;
}

/**
 * Clears any stored VR player height (`Delete saves and settings`) and resets
 * the live engine back to `165 cm` (`1.53 m` eye height).
 */
export function clearVrPlayerHeight() {
  if (globalThis.volyaVrPlayerHeight !== undefined) {
    delete globalThis.volyaVrPlayerHeight;
  }
  try {
    localStorage.removeItem(VR_PLAYER_HEIGHT_KEY);
    localStorage.removeItem("volya-engine.vr-eye-height");
  } catch {
    // Storage refused.
  }
  globalThis.volya?.xr?.syncEyeHeight?.();
}

function clampRenderScale(raw) {
  const n = typeof raw === "number" ? raw : Number.parseFloat(String(raw ?? ""));
  if (!Number.isFinite(n)) return DEFAULT_VR_RENDER_SCALE;
  const clamped = Math.min(MAX_VR_RENDER_SCALE, Math.max(MIN_VR_RENDER_SCALE, n));
  return Math.round(clamped * 20) / 20;
}

/**
 * Player-configured VR stereo world resolution scale (`[0.50, 2.00]` in `0.05`
 * steps, defaulting to `1.0`).
 */
export function vrRenderScale() {
  if (globalThis.volyaVrRenderScale !== undefined) {
    return clampRenderScale(globalThis.volyaVrRenderScale);
  }
  try {
    const stored = localStorage.getItem(VR_RENDER_SCALE_KEY);
    if (stored !== null) return clampRenderScale(stored);
  } catch {
    // Storage refused.
  }
  return DEFAULT_VR_RENDER_SCALE;
}

/**
 * Persists the VR stereo world resolution scale (`[0.50, 2.00]` snapped to
 * `0.05`) and syncs its `>= 1.0` offscreen oversample factor to the live engine.
 */
export function setVrRenderScale(scale) {
  const snapped = clampRenderScale(scale);
  if (globalThis.volyaVrRenderScale !== undefined) {
    globalThis.volyaVrRenderScale = snapped;
  }
  try {
    localStorage.setItem(VR_RENDER_SCALE_KEY, snapped.toFixed(2));
  } catch {
    // Storage refused.
  }
  globalThis.volya?.xr?.syncRenderScale?.();
  return snapped;
}

/**
 * Clears any stored VR resolution scale and resets the live engine's oversample
 * factor back to `1.0`.
 */
export function clearVrRenderScale() {
  if (globalThis.volyaVrRenderScale !== undefined) {
    delete globalThis.volyaVrRenderScale;
  }
  try {
    localStorage.removeItem(VR_RENDER_SCALE_KEY);
  } catch {
    // Storage refused.
  }
  globalThis.volya?.xr?.syncRenderScale?.();
}

function normalizeVrFoveation(raw) {
  if (typeof raw === "string") {
    const key = raw.trim().toLowerCase();
    if (Object.hasOwn(NAMED_VR_FOVEATION, key)) return NAMED_VR_FOVEATION[key];
  }
  const n = typeof raw === "number" ? raw : Number.parseFloat(String(raw ?? ""));
  if (!Number.isFinite(n)) return DEFAULT_VR_FOVEATION;
  const clamped = Math.min(1.0, Math.max(0, n));
  let best = DEFAULT_VR_FOVEATION;
  let bestDist = Infinity;
  for (const candidate of VR_FOVEATION_LEVELS) {
    const dist = Math.abs(clamped - candidate);
    if (dist < bestDist) {
      bestDist = dist;
      best = candidate;
    }
  }
  return best;
}

/**
 * Player-configured VR fixed foveated rendering level (`0`, `0.25`, `0.5`, or
 * `1.0`, defaulting to `0.25` / Low).
 */
export function vrFoveation() {
  if (globalThis.volyaVrFoveation !== undefined) {
    return normalizeVrFoveation(globalThis.volyaVrFoveation);
  }
  try {
    const stored = localStorage.getItem(VR_FOVEATION_KEY);
    if (stored !== null) return normalizeVrFoveation(stored);
  } catch {
    // Storage refused.
  }
  return DEFAULT_VR_FOVEATION;
}

/**
 * Persists the VR fixed foveated rendering level (`0`, `0.25`, `0.5`, or
 * `1.0`) and applies it to the active `XRWebGLLayer` if one is live.
 */
export function setVrFoveation(level) {
  const snapped = normalizeVrFoveation(level);
  if (globalThis.volyaVrFoveation !== undefined) {
    globalThis.volyaVrFoveation = snapped;
  }
  try {
    localStorage.setItem(VR_FOVEATION_KEY, String(snapped));
  } catch {
    // Storage refused.
  }
  globalThis.volya?.xr?.syncFoveation?.();
  return snapped;
}

/**
 * Clears any stored VR foveated rendering setting and resets the active
 * `XRWebGLLayer` (if live) back to `0.25` (Low).
 */
export function clearVrFoveation() {
  if (globalThis.volyaVrFoveation !== undefined) {
    delete globalThis.volyaVrFoveation;
  }
  try {
    localStorage.removeItem(VR_FOVEATION_KEY);
  } catch {
    // Storage refused.
  }
  globalThis.volya?.xr?.syncFoveation?.();
}

/**
 * Clears all stored VR settings (`Delete saves and settings`) and syncs
 * defaults (`1.53 m` eye height, `1.0` render scale, `0.25` foveation) to the
 * live engine and XR layer.
 */
export function clearVrSettings() {
  clearVrPlayerHeight();
  clearVrRenderScale();
  clearVrFoveation();
  try {
    localStorage.removeItem("volya-engine.vr-antialiasing");
  } catch {
    // Storage refused.
  }
}

let cachedXrObject = undefined;
let cachedSupport = null;

/**
 * Checks `navigator.xr?.isSessionSupported("immersive-vr")` once per
 * `navigator.xr` instance, catching any sync error or rejection as `false`.
 */
export function isVrSupported() {
  if (typeof globalThis.volyaVrSupported === "boolean") {
    return Promise.resolve(globalThis.volyaVrSupported);
  }
  const xr = globalThis.navigator?.xr ?? null;
  if (xr !== cachedXrObject || !cachedSupport) {
    cachedXrObject = xr;
    let check;
    try {
      check = xr?.isSessionSupported?.("immersive-vr") ?? false;
    } catch {
      check = false;
    }
    cachedSupport = Promise.resolve(check).then(Boolean, () => false);
  }
  return cachedSupport;
}

/**
 * Requests an `immersive-vr` session synchronously inside a user-activation
 * handler (WebXR Device API §5.2), opting into WebXR Layers (`XRProjectionLayer`
 * `texture-array` multiview) when the runtime supports it.
 */
export function requestVrSession() {
  const xr = globalThis.navigator?.xr;
  if (!xr?.requestSession) {
    return Promise.reject(new Error("WebXR is not available in this browser"));
  }
  return xr.requestSession("immersive-vr", { optionalFeatures: ["layers"] });
}

function gripValue(button) {
  if (typeof button?.value === "number") return button.value;
  return button?.pressed ? 1 : 0;
}

function triggerPressed(button, wasHeld) {
  if (button?.pressed) return true;
  const v = typeof button?.value === "number" ? button.value : 0;
  return wasHeld ? v >= TRIGGER_RELEASE : v >= TRIGGER_PRESS;
}

function poseMoved(prev, next) {
  if (!prev) return true;
  const dx = next[0] - prev[0];
  const dy = next[1] - prev[1];
  const dz = next[2] - prev[2];
  if (dx * dx + dy * dy + dz * dz > 0.002 * 0.002) return true;
  const dot = Math.abs(
    prev[3] * next[3] + prev[4] * next[4] + prev[5] * next[5] + prev[6] * next[6],
  );
  return 1 - dot > 0.0005;
}

function readRawFramebufferNativeScale(targetSession) {
  let s;
  try {
    s = globalThis.XRWebGLLayer?.getNativeFramebufferScaleFactor?.(targetSession);
  } catch {
    // Fall back when unsupported or invalid.
  }
  return typeof s === "number" && Number.isFinite(s) && s > 0 ? s : null;
}

function readNativeScale(targetSession) {
  return readRawFramebufferNativeScale(targetSession) ?? 1.0;
}

function readRawProjectionNativeScale(binding) {
  let s;
  try {
    s = binding?.nativeProjectionScaleFactor;
  } catch {
    // Fall back when unsupported or invalid.
  }
  return typeof s === "number" && Number.isFinite(s) && s > 0 ? s : null;
}

/**
 * Native eye scale factor for an `XRProjectionLayer` (W3C WebXR Layers Level 1
 * `XRWebGLBinding.nativeProjectionScaleFactor`), falling back to
 * `XRWebGLLayer.getNativeFramebufferScaleFactor(session)` and `1.0`.
 */
export function readProjectionNativeScale(binding, targetSession) {
  return readRawProjectionNativeScale(binding) ?? readNativeScale(targetSession);
}

/**
 * Creates the page's WebXR controller and frame loop coordinator.
 */
export function createXr({
  getEngine,
  send,
  setXrInputActive,
  releaseFlatInput,
  afterFrame,
  onVisibilityChange,
  onSessionEnded,
  onFrameError,
}) {
  let session = null;
  let layer = null;
  let glBinding = null;
  let projLayer = null;
  let activeProjDiag = null;
  let referenceSpace = null;
  let sessionHidden = false;
  let rafHandle = 0;

  let viewsBuf = new Float32Array(2 * FLOATS_PER_VIEW);
  const headBuf = new Float32Array(7);
  const rayBuf = new Float32Array(7);
  const emptyRay = new Float32Array(0);

  // Controller input state.
  let activeHand = "right";
  let leftGripHeld = false;
  let leftGripChorded = false;
  let rightGripHeld = false;
  let snapTurnArmed = true;
  let rayMouseDown = false;
  let cursorMovedOnce = false;
  let lastCursor = [512, 384];
  const trigHeld = { left: false, right: false };
  const lastRayPose = { left: null, right: null };
  const lastButtons = {
    left_stick: false,
    west: false,
    north: false,
    right_stick: false,
    south: false,
    east: false,
  };
  const lastAxes = {
    left_x: 0,
    left_y: 0,
  };

  function resetControllerState(releaseInEngine = false) {
    leftGripHeld = false;
    leftGripChorded = false;
    rightGripHeld = false;
    snapTurnArmed = true;
    rayMouseDown = false;
    cursorMovedOnce = false;
    trigHeld.left = false;
    trigHeld.right = false;
    lastRayPose.left = null;
    lastRayPose.right = null;
    for (const k of Object.keys(lastButtons)) lastButtons[k] = false;
    for (const k of Object.keys(lastAxes)) lastAxes[k] = 0;
    if (releaseInEngine) send(["blur"]);
  }

  function scheduleXrFrame() {
    if (!session || rafHandle !== 0) return;
    rafHandle = session.requestAnimationFrame(onXrFrame);
  }

  function sendAxis(name, raw) {
    const value = Number.isFinite(raw) ? raw : 0;
    const prev = lastAxes[name] ?? 0;
    if (Math.abs(value - prev) >= AXIS_EPSILON || (value === 0 && prev !== 0)) {
      lastAxes[name] = value;
      send(["axis", name, value]);
    }
  }

  function sendPadButton(name, pressed) {
    if (pressed !== lastButtons[name]) {
      lastButtons[name] = pressed;
      send(["pad", name, pressed]);
    }
  }

  /**
   * Polls `session.inputSources` for `xr-standard` sticks, buttons, grip
   * hysteresis/chords, and `targetRaySpace` theatre-quad cursor picking.
   * Returns the active controller's 7-float ray pose (or `emptyRay`).
   */
  function pollControllers(time, xrFrame, engine) {
    const capturing = engine.input_capture();
    const cursorShown = engine.cursor_shown();
    const sources = { left: null, right: null, other: null };
    const rays = { left: null, right: null, other: null };
    const moved = { left: false, right: false };
    const nextTrig = { left: false, right: false };

    for (const src of session?.inputSources ?? []) {
      const hand = src.handedness === "left" || src.handedness === "right" ? src.handedness : "other";
      sources[hand] ??= src;
      if (src.targetRaySpace && !rays[hand]) {
        const rp = xrFrame.getPose(src.targetRaySpace, referenceSpace);
        if (rp) {
          const p = rp.transform.position;
          const o = rp.transform.orientation;
          const arr = [p.x, p.y, p.z, o.x, o.y, o.z, o.w];
          rays[hand] = arr;
          if (hand === "left" || hand === "right") {
            moved[hand] = poseMoved(lastRayPose[hand], arr);
            lastRayPose[hand] = arr;
          }
        }
      }
      if (hand === "left" || hand === "right") {
        nextTrig[hand] = triggerPressed(src.gamepad?.buttons?.[0], trigHeld[hand]);
      }
    }

    // Active ray hand selection: defaults to `"right"`, switching to whichever
    // hand pulls trigger or moves while the active hand isn't holding trigger.
    if (!rays[activeHand]) {
      const alt = activeHand === "right" ? "left" : "right";
      if (rays[alt]) activeHand = alt;
    } else if (!trigHeld[activeHand]) {
      const alt = activeHand === "right" ? "left" : "right";
      if (rays[alt] && (nextTrig[alt] || (moved[alt] && !moved[activeHand] && !nextTrig[activeHand]))) {
        activeHand = alt;
      }
    }

    if (capturing) {
      // Process Left Touch BEFORE Right Touch so a simultaneous `Left Grip + R3`
      // marks `leftGripChorded = true` on the same frame without opening PDA.
      const leftPad = sources.left?.gamepad;
      if (leftPad && (!leftPad.mapping || leftPad.mapping === "xr-standard")) {
        const axes = leftPad.axes ?? [];
        const [lx, ly] = axes.length >= 4 ? [axes[2] ?? 0, axes[3] ?? 0] : [axes[0] ?? 0, axes[1] ?? 0];
        sendAxis("left_x", lx);
        sendAxis("left_y", ly);

        const nextLeftGrip = leftGripHeld
          ? gripValue(leftPad.buttons?.[1]) >= GRIP_RELEASE
          : gripValue(leftPad.buttons?.[1]) >= GRIP_PRESS;
        if (nextLeftGrip && !leftGripHeld) {
          leftGripHeld = true;
          leftGripChorded = false;
          send(["pad", "left_shoulder", true]);
        } else if (!nextLeftGrip && leftGripHeld) {
          leftGripHeld = false;
          send(["pad", "left_shoulder", false]);
          if (!leftGripChorded) {
            send(["pad", "view", true]);
            send(["pad", "view", false]);
          }
          leftGripChorded = false;
        }

        sendPadButton("left_stick", Boolean(leftPad.buttons?.[3]?.pressed));
        sendPadButton("west", Boolean(leftPad.buttons?.[4]?.pressed));
        sendPadButton("north", Boolean(leftPad.buttons?.[5]?.pressed));
      }

      const rightPad = sources.right?.gamepad;
      if (rightPad && (!rightPad.mapping || rightPad.mapping === "xr-standard")) {
        const axes = rightPad.axes ?? [];
        const rxRaw = axes.length >= 4 ? (axes[2] ?? 0) : (axes[0] ?? 0);
        const rx = Number.isFinite(rxRaw) ? rxRaw : 0;
        const levelLive = (engine.level_controls() & 1) !== 0 && !cursorShown;
        // Right-stick vertical is never sent in VR so pitch remains locked to
        // physical 6DoF head orientation; horizontal drives 30° snap turns.
        if (Math.abs(rx) < SNAP_TURN_RELEASE) {
          snapTurnArmed = true;
        } else if (levelLive && snapTurnArmed) {
          if (rx >= SNAP_TURN_PRESS) {
            snapTurnArmed = false;
            engine.xr_snap_turn(SNAP_TURN_RAD);
          } else if (rx <= -SNAP_TURN_PRESS) {
            snapTurnArmed = false;
            engine.xr_snap_turn(-SNAP_TURN_RAD);
          }
        }

        const r3 = Boolean(rightPad.buttons?.[3]?.pressed);
        if (r3 !== lastButtons.right_stick) {
          if (r3 && leftGripHeld) leftGripChorded = true;
          lastButtons.right_stick = r3;
          send(["pad", "right_stick", r3]);
        }

        sendPadButton("south", Boolean(rightPad.buttons?.[4]?.pressed));
        sendPadButton("east", Boolean(rightPad.buttons?.[5]?.pressed));

        const nextRightGrip = rightGripHeld
          ? gripValue(rightPad.buttons?.[1]) >= GRIP_RELEASE
          : gripValue(rightPad.buttons?.[1]) >= GRIP_PRESS;
        if (nextRightGrip !== rightGripHeld) {
          rightGripHeld = nextRightGrip;
          send(["pad", "menu", nextRightGrip]);
        }
      }
    }

    const activeRay = rays[activeHand] ?? rays.other;
    const activePressed =
      activeHand === "left" || activeHand === "right"
        ? nextTrig[activeHand]
        : triggerPressed(sources.other?.gamepad?.buttons?.[0], false);

    if (!cursorShown) {
      if (rayMouseDown && capturing) {
        send(["button", lastCursor[0], lastCursor[1], "left", false, time]);
      }
      rayMouseDown = false;
    } else if (activeRay) {
      const hit = engine.xr_ray_hit(
        activeRay[0],
        activeRay[1],
        activeRay[2],
        activeRay[3],
        activeRay[4],
        activeRay[5],
        activeRay[6],
      );
      const inside = hit && hit[0] === 1;
      if (inside) {
        const [cx, cy] = [hit[3], hit[4]];
        if (
          !cursorMovedOnce ||
          Math.abs(cx - lastCursor[0]) > 0.05 ||
          Math.abs(cy - lastCursor[1]) > 0.05
        ) {
          lastCursor = [cx, cy];
          cursorMovedOnce = true;
          if (capturing) send(["move", cx, cy]);
        }
      }
      if (capturing) {
        if (activePressed && !trigHeld[activeHand] && inside) {
          rayMouseDown = true;
          send(["button", lastCursor[0], lastCursor[1], "left", true, time]);
        } else if (!activePressed && rayMouseDown) {
          rayMouseDown = false;
          const releaseAt = hit ? [hit[3], hit[4]] : lastCursor;
          send(["button", releaseAt[0], releaseAt[1], "left", false, time]);
        }
      }
    }

    trigHeld.left = nextTrig.left;
    trigHeld.right = nextTrig.right;

    if (!activeRay) return emptyRay;
    rayBuf.set(activeRay);
    return rayBuf;
  }

  function onXrFrame(time, xrFrame) {
    rafHandle = 0;
    if (!session || xrFrame.session !== session) return;
    scheduleXrFrame();

    const engine = getEngine();
    if (!engine || sessionHidden || document.visibilityState === "hidden") return;

    const pose = xrFrame.getViewerPose(referenceSpace);
    if (!pose) return;

    const vpPos = pose.transform.position;
    const vpRot = pose.transform.orientation;
    headBuf[0] = vpPos.x;
    headBuf[1] = vpPos.y;
    headBuf[2] = vpPos.z;
    headBuf[3] = vpRot.x;
    headBuf[4] = vpRot.y;
    headBuf[5] = vpRot.z;
    headBuf[6] = vpRot.w;
    engine.xr_anchor_if_needed(
      headBuf[0],
      headBuf[1],
      headBuf[2],
      headBuf[3],
      headBuf[4],
      headBuf[5],
      headBuf[6],
    );

    const raySlice = pollControllers(time, xrFrame, engine);

    const viewCount = pose.views.length;
    if (viewsBuf.length < viewCount * FLOATS_PER_VIEW) {
      viewsBuf = new Float32Array(viewCount * FLOATS_PER_VIEW);
    }

    if (projLayer && glBinding) {
      let written = 0;
      let colorTexture = null;
      let eyeWidth = 0;
      let eyeHeight = 0;
      for (const view of pose.views) {
        const subImage = glBinding.getViewSubImage(projLayer, view);
        const vp = subImage?.viewport;
        if (!vp || !subImage.colorTexture) continue;
        colorTexture ??= subImage.colorTexture;
        eyeWidth = vp.width;
        eyeHeight = vp.height;
        const slot =
          viewCount === 2 && (subImage.imageIndex === 0 || subImage.imageIndex === 1)
            ? subImage.imageIndex
            : written;
        const base = slot * FLOATS_PER_VIEW;
        const p = view.transform.position;
        const o = view.transform.orientation;
        viewsBuf[base] = p.x;
        viewsBuf[base + 1] = p.y;
        viewsBuf[base + 2] = p.z;
        viewsBuf[base + 3] = o.x;
        viewsBuf[base + 4] = o.y;
        viewsBuf[base + 5] = o.z;
        viewsBuf[base + 6] = o.w;
        viewsBuf.set(view.projectionMatrix, base + 7);
        viewsBuf[base + 23] = vp.x;
        viewsBuf[base + 24] = vp.y;
        viewsBuf[base + 25] = vp.width;
        viewsBuf[base + 26] = vp.height;
        written += 1;
      }
      if (!colorTexture || written === 0) return;
      try {
        engine.xr_frame_multiview(
          time,
          colorTexture,
          eyeWidth,
          eyeHeight,
          headBuf,
          viewsBuf.subarray(0, written * FLOATS_PER_VIEW),
          raySlice,
        );
        afterFrame();
      } catch (error) {
        onFrameError(error);
      }
      return;
    }

    let written = 0;
    for (const view of pose.views) {
      const vp = layer.getViewport(view);
      if (!vp) continue;
      const base = written * FLOATS_PER_VIEW;
      const p = view.transform.position;
      const o = view.transform.orientation;
      viewsBuf[base] = p.x;
      viewsBuf[base + 1] = p.y;
      viewsBuf[base + 2] = p.z;
      viewsBuf[base + 3] = o.x;
      viewsBuf[base + 4] = o.y;
      viewsBuf[base + 5] = o.z;
      viewsBuf[base + 6] = o.w;
      viewsBuf.set(view.projectionMatrix, base + 7);
      viewsBuf[base + 23] = vp.x;
      viewsBuf[base + 24] = vp.y;
      viewsBuf[base + 25] = vp.width;
      viewsBuf[base + 26] = vp.height;
      written += 1;
    }

    try {
      engine.xr_frame(
        time,
        layer.framebuffer,
        layer.framebufferWidth,
        layer.framebufferHeight,
        headBuf,
        viewsBuf.subarray(0, written * FLOATS_PER_VIEW),
        raySlice,
      );
      afterFrame();
    } catch (error) {
      onFrameError(error);
    }
  }

  function buildProjectionLayer(binding, targetSession, gl, scale) {
    // W3C WebXR Layers Level 1 (`XRWebGLBinding.nativeProjectionScaleFactor` and
    // `XRProjectionLayerInit.scaleFactor`): `1.0` is the runtime's default recommended
    // eye texture size (`1680 × 1760` on Quest 3), whereas native panel-matched scale
    // comes from `binding.nativeProjectionScaleFactor` (falling back to
    // `XRWebGLLayer.getNativeFramebufferScaleFactor(session)` and `1.0`).
    const projNative = readRawProjectionNativeScale(binding);
    const fbNative = readRawFramebufferNativeScale(targetSession);
    const nativeScale = projNative ?? fbNative ?? 1.0;
    const colorFormat = gl.RGBA8 ?? 0x8058;
    const effectiveScale = (sf) => (Math.abs(sf - 1.0) >= 1e-6 ? sf : 1.0);
    const makeInit = (sf) => {
      const init = {
        textureType: "texture-array",
        colorFormat,
        depthFormat: false,
      };
      if (Math.abs(sf - 1.0) >= 1e-6) {
        init.scaleFactor = sf;
      }
      return init;
    };
    const desiredScale = nativeScale * scale;
    let appliedScaleFactor = effectiveScale(desiredScale);
    let nextLayer = null;
    let engineOversample = 1.0;
    try {
      nextLayer = binding.createProjectionLayer(makeInit(desiredScale));
      if (!nextLayer) {
        throw new Error("createProjectionLayer returned null");
      }
    } catch (error) {
      if (desiredScale > nativeScale) {
        const fallbackScale = nativeScale * Math.min(scale, 1.0);
        nextLayer = binding.createProjectionLayer(makeInit(fallbackScale));
        if (!nextLayer) {
          throw new Error("createProjectionLayer returned null");
        }
        appliedScaleFactor = effectiveScale(fallbackScale);
        engineOversample = Math.max(scale, 1.0);
      } else {
        throw error;
      }
    }
    try {
      if ("fixedFoveation" in nextLayer) nextLayer.fixedFoveation = vrFoveation();
    } catch {
      // Read-only or unsupported on desktop OpenXR runtimes.
    }
    const diag = {
      render_scale: scale,
      applied_scale_factor: appliedScaleFactor,
    };
    if (projNative !== null) diag.native_projection_scale = projNative;
    if (fbNative !== null) diag.native_framebuffer_scale = fbNative;
    return { layer: nextLayer, engineOversample, diag };
  }

  async function enterSession(newSession) {
    if (session && session !== newSession) {
      await session.end().catch(() => {});
    }
    const engine = getEngine();
    const gl = engine?.webgl_context();
    if (!gl) {
      await newSession.end().catch(() => {});
      throw new Error("WebGL 2 is unavailable");
    }
    const renderScale = vrRenderScale();
    const layerMultiplier = Math.min(renderScale, 1.0);
    const oversample = Math.max(renderScale, 1.0);

    let nextBinding = null;
    let nextProj = null;
    const WebGLBinding = globalThis.XRWebGLBinding;
    const enabledFeatures = newSession.enabledFeatures;
    const layersEnabled =
      enabledFeatures == null ||
      (typeof enabledFeatures.includes === "function"
        ? enabledFeatures.includes("layers")
        : typeof enabledFeatures.contains === "function"
          ? enabledFeatures.contains("layers")
          : typeof enabledFeatures.has === "function"
            ? enabledFeatures.has("layers")
            : true);

    if (
      engine.xr_supports_multiview?.() &&
      layersEnabled &&
      typeof WebGLBinding === "function" &&
      typeof newSession.updateRenderState === "function"
    ) {
      try {
        try {
          nextBinding = new WebGLBinding(newSession, gl);
        } catch (error) {
          if (error?.name === "InvalidStateError" && typeof gl.makeXRCompatible === "function") {
            await gl.makeXRCompatible();
            nextBinding = new WebGLBinding(newSession, gl);
          } else {
            throw error;
          }
        }
        nextProj = buildProjectionLayer(nextBinding, newSession, gl, renderScale);
        newSession.updateRenderState({ layers: [nextProj.layer] });
      } catch {
        nextBinding = null;
        nextProj = null;
      }
    }

    let baseLayer = null;
    if (!nextProj) {
      const WebGLLayer = globalThis.XRWebGLLayer;
      if (typeof WebGLLayer !== "function") {
        await newSession.end().catch(() => {});
        throw new Error("XRWebGLLayer is unavailable");
      }
      const layerInit = {
        antialias: false,
        depth: true,
        stencil: false,
      };
      const nativeScale = readNativeScale(newSession);
      const fbScale = nativeScale * layerMultiplier;
      if (Math.abs(fbScale - 1.0) >= 1e-6) {
        layerInit.framebufferScaleFactor = fbScale;
      }
      try {
        try {
          baseLayer = new WebGLLayer(newSession, gl, layerInit);
        } catch (error) {
          if (error?.name === "InvalidStateError" && typeof gl.makeXRCompatible === "function") {
            await gl.makeXRCompatible();
            baseLayer = new WebGLLayer(newSession, gl, layerInit);
          } else {
            throw error;
          }
        }
      } catch (error) {
        await newSession.end().catch(() => {});
        throw error;
      }
      try {
        if (baseLayer && "fixedFoveation" in baseLayer) baseLayer.fixedFoveation = vrFoveation();
      } catch {
        // Read-only or unsupported on desktop OpenXR runtimes.
      }
      newSession.updateRenderState({ baseLayer });
    }

    let refSpace;
    try {
      refSpace = await newSession.requestReferenceSpace("local");
    } catch (error) {
      await newSession.end().catch(() => {});
      throw error;
    }
    refSpace?.addEventListener?.("reset", () => {
      getEngine()?.xr_reanchor();
    });

    session = newSession;
    layer = baseLayer;
    glBinding = nextBinding;
    projLayer = nextProj?.layer ?? null;
    activeProjDiag = nextProj?.diag ?? null;
    if (activeProjDiag) diagnostics.event("XR projection layer", activeProjDiag);
    referenceSpace = refSpace;
    rafHandle = 0;
    sessionHidden = Boolean(
      newSession.visibilityState && newSession.visibilityState !== "visible",
    );

    releaseFlatInput();
    resetControllerState(false);
    setXrInputActive(true);
    engine.xr_set_eye_height?.(vrEyeHeightMeters());
    engine.xr_set_render_scale?.(nextProj ? nextProj.engineOversample : oversample);
    engine.xr_set_active(true);

    const handleVisibility = () => {
      if (session !== newSession) return;
      const nowHidden = newSession.visibilityState !== "visible";
      if (nowHidden === sessionHidden) return;
      sessionHidden = nowHidden;
      if (nowHidden) resetControllerState(true);
      onVisibilityChange(nowHidden);
      if (!nowHidden) scheduleXrFrame();
    };

    const handleEnd = () => {
      newSession.removeEventListener?.("visibilitychange", handleVisibility);
      newSession.removeEventListener?.("end", handleEnd);
      if (session !== newSession) return;
      const wasHidden = sessionHidden;
      session = null;
      layer = null;
      glBinding = null;
      projLayer = null;
      activeProjDiag = null;
      referenceSpace = null;
      sessionHidden = false;
      rafHandle = 0;
      resetControllerState(true);
      setXrInputActive(false);
      getEngine()?.xr_set_active(false);
      onSessionEnded({ wasHidden });
    };

    newSession.addEventListener("visibilitychange", handleVisibility);
    newSession.addEventListener("end", handleEnd);
    if (sessionHidden) onVisibilityChange(true);
    scheduleXrFrame();
    return newSession;
  }

  function syncEyeHeight() {
    getEngine()?.xr_set_eye_height?.(vrEyeHeightMeters());
  }

  function syncRenderScale() {
    const engine = getEngine();
    const scale = vrRenderScale();
    if (session && projLayer && glBinding) {
      const gl = engine?.webgl_context?.();
      if (gl) {
        try {
          const next = buildProjectionLayer(glBinding, session, gl, scale);
          session.updateRenderState({ layers: [next.layer] });
          projLayer = next.layer;
          activeProjDiag = next.diag;
          diagnostics.event("XR projection layer", activeProjDiag);
          engine?.xr_set_render_scale?.(next.engineOversample);
          return;
        } catch {
          // Keep active layer if runtime refuses live projection-layer swap.
        }
      }
      engine?.xr_set_render_scale?.(Math.max(scale, 1.0));
      return;
    }
    engine?.xr_set_render_scale?.(Math.max(scale, 1.0));
  }

  function relogProjectionLayer() {
    if (session && projLayer && activeProjDiag) {
      diagnostics.event("XR projection layer", activeProjDiag);
    }
  }
  function syncFoveation() {
    const level = vrFoveation();
    try {
      if (projLayer && "fixedFoveation" in projLayer) projLayer.fixedFoveation = level;
    } catch {
      // Read-only or unsupported on desktop OpenXR runtimes.
    }
    try {
      if (layer && "fixedFoveation" in layer) layer.fixedFoveation = level;
    } catch {
      // Read-only or unsupported on desktop OpenXR runtimes.
    }
  }

  return {
    isSupported: isVrSupported,
    requestSession: requestVrSession,
    enterSession,
    syncEyeHeight,
    syncRenderScale,
    syncFoveation,
    relogProjectionLayer,
    supportsMultiview: () => Boolean(getEngine()?.xr_supports_multiview?.()),
    isProjectionLayer: () => projLayer !== null,
    /** Synchronously requests `immersive-vr` and enters it. */
    enter() {
      const pending = requestVrSession();
      return pending.then((s) => enterSession(s));
    },
    isActive: () => session !== null,
    isHidden: () => session !== null && sessionHidden,
    get session() {
      return session;
    },
    exit() {
      if (!session) return Promise.resolve();
      return session.end().catch(() => {});
    },
  };
}
