// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

// Keep screen on while playing (#1437, #1442): an opt-in Settings option,
// off by default, that holds the Screen Wake Lock while the game runs (the
// engine has the screen and its input) and releases it when the player
// leaves to the app's own interface.
//
// The browser releases the lock whenever the page is hidden and on every
// navigation or reload (documented: MDN, Screen Wake Lock API; measured on an
// iPhone, web-platform.md, Tethered iPhone), and Safari grants it only within
// a user gesture (measured, #1388, #1390). So while the option is on and the
// game runs, the lock is asked for when the game starts, whenever the page
// becomes visible (Chrome grants it then) and, until it is held, at every
// user activation: a tap's end, a click or a key. Turning the option off, or
// leaving the game, releases it.

export const KEEP_AWAKE_KEY = "volya-engine.keep-awake";

let lock = null;
let pending = false;
let started = false;
let playing = false;

/** Whether this browser has the Screen Wake Lock API (the option shows only then). */
export function wakeLockSupported() {
  if (globalThis.volyaWakeLockSupported !== undefined) return Boolean(globalThis.volyaWakeLockSupported);
  return Boolean(navigator.wakeLock);
}

/** Whether Keep screen on while playing is on (off by default). */
export function keepAwakeEnabled() {
  if (globalThis.volyaKeepAwake !== undefined) return Boolean(globalThis.volyaKeepAwake);
  try {
    return localStorage.getItem(KEEP_AWAKE_KEY) === "1";
  } catch {
    return false;
  }
}

/** Whether the lock is held now. */
export const wakeLockHeld = () => Boolean(lock && !lock.released);

/** Stores the option; on, asks for the lock while the game runs, off, releases it. */
export function setKeepAwake(on) {
  const enabled = Boolean(on);
  if (globalThis.volyaKeepAwake !== undefined) globalThis.volyaKeepAwake = enabled;
  try {
    localStorage.setItem(KEEP_AWAKE_KEY, enabled ? "1" : "0");
  } catch {
    // Storage refused.
  }
  if (enabled) acquire();
  else release();
}

/** Whether the game runs (main.js, from the engine's input capture): asks for the lock, or releases it. */
export function setPlaying(on) {
  playing = Boolean(on);
  if (playing) acquire();
  else release();
}

function acquire() {
  if (!playing || !keepAwakeEnabled() || wakeLockHeld() || pending || !navigator.wakeLock) return;
  if (document.visibilityState !== "visible") return;
  pending = true;
  navigator.wakeLock.request("screen").then(
    (sentinel) => {
      pending = false;
      // Turned off, or the game left, while asking.
      if (!playing || !keepAwakeEnabled()) {
        sentinel.release().catch(() => {});
        return;
      }
      lock = sentinel;
    },
    () => {
      // No gesture (Safari), hidden, or refused: the next activation asks again.
      pending = false;
    },
  );
}

function release() {
  const held = lock;
  lock = null;
  held?.release().catch(() => {});
}

/** Starts listening for the activations that ask for the lock; once, from main.js. */
export function startWakeLock() {
  if (started || !wakeLockSupported()) return;
  started = true;
  // Capture phase: before the game's input handlers, which may stop them.
  for (const type of ["touchend", "pointerup", "click", "keydown"]) addEventListener(type, acquire, { capture: true, passive: true });
  document.addEventListener("visibilitychange", acquire);
  acquire();
}
