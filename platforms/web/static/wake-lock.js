// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

// Keep screen awake (#1437): an opt-in Settings option, off by default, that
// holds the Screen Wake Lock while the app is open.
//
// The browser releases the lock whenever the page is hidden and on every
// navigation or reload (documented: MDN, Screen Wake Lock API; measured on an
// iPhone, web-platform.md, Tethered iPhone), and Safari grants it only within
// a user gesture (measured, #1388, #1390). So while the option is on, the
// lock is asked for at start and whenever the page becomes visible (Chrome
// grants it then) and, until it is held, at every user activation: a tap's
// end, a click or a key. Turning the option off releases it.

export const KEEP_AWAKE_KEY = "volya-engine.keep-awake";

let lock = null;
let pending = false;
let started = false;

/** Whether this browser has the Screen Wake Lock API (the option shows only then). */
export function wakeLockSupported() {
  if (globalThis.volyaWakeLockSupported !== undefined) return Boolean(globalThis.volyaWakeLockSupported);
  return Boolean(navigator.wakeLock);
}

/** Whether Keep screen awake is on (off by default). */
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

/** Stores the option; on, asks for the lock (the toggle's tap is a gesture), off, releases it. */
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

function acquire() {
  if (!keepAwakeEnabled() || wakeLockHeld() || pending || !navigator.wakeLock) return;
  if (document.visibilityState !== "visible") return;
  pending = true;
  navigator.wakeLock.request("screen").then(
    (sentinel) => {
      pending = false;
      // Turned off while asking.
      if (!keepAwakeEnabled()) {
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

/** Starts asking for the lock while the option is on; once, from main.js. */
export function startWakeLock() {
  if (started || !wakeLockSupported()) return;
  started = true;
  // Capture phase: before the game's input handlers, which may stop them.
  for (const type of ["touchend", "pointerup", "click", "keydown"]) addEventListener(type, acquire, { capture: true, passive: true });
  document.addEventListener("visibilitychange", acquire);
  acquire();
}
