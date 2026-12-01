// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

// Page input for the engine: pointer events (mouse, pen, and touch), keyboard
// and gamepads (polled), forwarded to the engine while it owns the screen.
// Otherwise the page's DOM UI keeps all input. Positions are CSS pixels
// relative to `<canvas id="view">`.
//
// Touch and pen pointer events go synchronously to `onTouchPointer`
// (`volya-engine::touch_controls` on `<canvas id="view">`), which owns the
// HUD stick, buttons, and console key strip, falls back to direct touch
// contacts where neither the level's nor the cursor's controls apply, and
// returns immediate user-gesture activations (`FocusText`, `FocusConsole`,
// `PasteClipboard`) inside the DOM handler (`touchend` for iOS console focus).
//
// While the player's controls are live in a level, a mouse click takes pointer
// lock (mouse look needs relative motion), and leaving the level releases it.

import { timeInput } from "./diagnostics.js";

// KeyboardEvent.code → engine key name (layout-independent positions): the
// W3C UI Events code values (a public standard) paired with the game's key
// names by the Windows scan code both stand for (the code tables of the
// standard; Microsoft's DirectInput documentation for the key names). See the
// key list in crates/volya-engine-core/src/input.rs.
export const KEYS = {
  Escape: "escape",
  Digit1: "1",
  Digit2: "2",
  Digit3: "3",
  Digit4: "4",
  Digit5: "5",
  Digit6: "6",
  Digit7: "7",
  Digit8: "8",
  Digit9: "9",
  Digit0: "0",
  Minus: "minus",
  Equal: "equals",
  Backspace: "backspace",
  Tab: "tab",
  KeyQ: "q",
  KeyW: "w",
  KeyE: "e",
  KeyR: "r",
  KeyT: "t",
  KeyY: "y",
  KeyU: "u",
  KeyI: "i",
  KeyO: "o",
  KeyP: "p",
  BracketLeft: "left_bracket",
  BracketRight: "right_bracket",
  Enter: "enter",
  NumpadEnter: "numpad_enter",
  ControlLeft: "left_control",
  KeyA: "a",
  KeyS: "s",
  KeyD: "d",
  KeyF: "f",
  KeyG: "g",
  KeyH: "h",
  KeyJ: "j",
  KeyK: "k",
  KeyL: "l",
  Semicolon: "semicolon",
  Quote: "apostrophe",
  Backquote: "grave",
  ShiftLeft: "left_shift",
  Backslash: "backslash",
  KeyZ: "z",
  KeyX: "x",
  KeyC: "c",
  KeyV: "v",
  KeyB: "b",
  KeyN: "n",
  KeyM: "m",
  Comma: "comma",
  Period: "period",
  Slash: "slash",
  ShiftRight: "right_shift",
  NumpadMultiply: "numpad_multiply",
  AltLeft: "left_alt",
  Space: "space",
  CapsLock: "caps_lock",
  F1: "f1",
  F2: "f2",
  F3: "f3",
  F4: "f4",
  F5: "f5",
  F6: "f6",
  F7: "f7",
  F8: "f8",
  F9: "f9",
  F10: "f10",
  NumLock: "num_lock",
  ScrollLock: "scroll_lock",
  Numpad7: "numpad7",
  Numpad8: "numpad8",
  Numpad9: "numpad9",
  NumpadSubtract: "numpad_subtract",
  Numpad4: "numpad4",
  Numpad5: "numpad5",
  Numpad6: "numpad6",
  NumpadAdd: "numpad_add",
  Numpad1: "numpad1",
  Numpad2: "numpad2",
  Numpad3: "numpad3",
  Numpad0: "numpad0",
  NumpadDecimal: "numpad_decimal",
  F11: "f11",
  F12: "f12",
  F13: "f13",
  F14: "f14",
  F15: "f15",
  KanaMode: "kana",
  Convert: "convert",
  NonConvert: "no_convert",
  IntlYen: "yen",
  NumpadEqual: "numpad_equals",
  ControlRight: "right_control",
  NumpadComma: "numpad_comma",
  NumpadDivide: "numpad_divide",
  PrintScreen: "print_screen",
  AltRight: "right_alt",
  Pause: "pause",
  Home: "home",
  ArrowUp: "up",
  PageUp: "page_up",
  ArrowLeft: "left",
  ArrowRight: "right",
  End: "end",
  ArrowDown: "down",
  PageDown: "page_down",
  Insert: "insert",
  Delete: "delete",
  MetaLeft: "left_win",
  MetaRight: "right_win",
  ContextMenu: "apps",
};
// Keys whose browser action (developer tools) is left alone.
const BROWSER_KEYS = new Set(["F12"]);

// Mouse `button` → engine button name. UI Events numbers the back and
// forward buttons 3 and 4 (documented), the game's fourth and fifth
// (`mouse4`, `mouse5`); browsers report no further buttons.
const BUTTONS = ["left", "middle", "right", "mouse4", "mouse5"];
// Mouse `button` → its bit in `buttons`.
const BUTTON_BITS = [1, 4, 2, 8, 16];

// Standard Gamepad mapping (W3C) indices → engine names.
const PAD_BUTTONS = {
  0: "south",
  1: "east",
  2: "west",
  3: "north",
  4: "left_shoulder",
  5: "right_shoulder",
  8: "view",
  9: "menu",
  10: "left_stick",
  11: "right_stick",
  12: "dpad_up",
  13: "dpad_down",
  14: "dpad_left",
  15: "dpad_right",
};
const PAD_AXES = { 0: "left_x", 1: "left_y", 2: "right_x", 3: "right_y" };
// Analog triggers are buttons with a value in the standard mapping.
const PAD_TRIGGERS = { 6: "left_trigger", 7: "right_trigger" };
const PAD_BUTTON_ENTRIES = Object.entries(PAD_BUTTONS).map(([index, name]) => [Number(index), name]);
const PAD_AXIS_ENTRIES = Object.entries(PAD_AXES).map(([index, name]) => [Number(index), `a${index}`, name]);
const PAD_TRIGGER_ENTRIES = Object.entries(PAD_TRIGGERS).map(([index, name]) => [Number(index), `t${index}`, name]);
// CSS pixels of wheel scrolling per wheel step.
const WHEEL_PIXELS = 50;
// Axis changes smaller than this are not sent.
const AXIS_EPSILON = 0.02;

/**
 * Starts listening; `view()` is `<canvas id="view">`, `send(event)` posts one
 * message to the engine.
 */
export function startInput(
  view,
  send,
  {
    pollExternally = false,
    onTouchPointer = () => 0,
    onTouchEnd = () => false,
    onFocusText = () => {},
    onFocusConsole = () => {},
    onViewportChange = null,
  } = {},
) {
  let capture = false;
  // The page's unseen text entries, for the save screen's name field
  // (text-entry.js) and the console (console-entry.js): characters typed
  // into them arrive from them.
  const entry = (event) => event.target?.closest?.("#text-entry, #console-entry");
  const inOffer = (event) => Boolean(event.target?.closest?.(".fullscreen-offer"));
  let level = false;
  // The character takes keys: the level's controls are live, or a screen
  // over the running level passes the keys it doesn't use on (#110).
  let keys = false;
  // The page itself is leaving pointer lock (the level's controls stopped):
  // no release is swallowed then, so nothing is released and no unlock is
  // told (#110: held keys walk on under the inventory screen).
  let leaving = false;
  let cursor = false;
  let consoleOpen = false;
  let consoleFocused = false;
  // The page's root takes the lock: the canvas lets pointer events through
  // (style.css), and locked events then target the root and reach `pointer`.
  const root = document.documentElement;
  const locked = () => document.pointerLockElement === root;

  // Cached geometry of `view()` and safe-area / visualViewport bounds, so
  // `pointermove` never forces style/layout recalculation by reading
  // `getBoundingClientRect` or `clientWidth` (#1291).
  let observedCanvas = null;
  let box = null;
  const readInsets = () => {
    const screen = document.getElementById("screen");
    if (!screen) return { top: 0, right: 0, bottom: 0, left: 0 };
    const cs = getComputedStyle(screen);
    return {
      top: parseFloat(cs.paddingTop) || 0,
      right: parseFloat(cs.paddingRight) || 0,
      bottom: parseFloat(cs.paddingBottom) || 0,
      left: parseFloat(cs.paddingLeft) || 0,
    };
  };
  const readVisualViewport = () => {
    const vv = globalThis.visualViewport;
    if (!vv) return null;
    return {
      left: vv.offsetLeft,
      top: vv.offsetTop,
      width: vv.width,
      height: vv.height,
    };
  };
  function measureBox(canvas) {
    if (canvas !== observedCanvas) {
      if (observedCanvas) canvasSizes.unobserve(observedCanvas);
      observedCanvas = canvas;
      if (canvas) canvasSizes.observe(canvas);
    }
    if (!canvas) return null;
    const rect = canvas.getBoundingClientRect();
    const w = canvas.clientWidth;
    const h = canvas.clientHeight;
    // Turned 90° clockwise on upright phones (style.css): the on-screen box
    // is then portrait while the canvas's own size is landscape.
    const turned = rect.width < rect.height !== w < h;
    const across = turned ? rect.height : rect.width;
    const down = turned ? rect.width : rect.height;
    const sx = across > 0 ? w / across : 1;
    const sy = down > 0 ? h / down : 1;
    const insets = readInsets();
    const vv = readVisualViewport();
    box = {
      canvas,
      left: rect.left,
      right: rect.right,
      top: rect.top,
      width: w,
      height: h,
      dpr: devicePixelRatio || 1,
      turned,
      sx,
      sy,
      insets,
      vv,
    };
    onViewportChange?.(box);
    return box;
  }
  const syncViewport = () => {
    box = null;
    const canvas = view();
    if (canvas?.isConnected) return measureBox(canvas);
    return null;
  };
  const canvasSizes = new ResizeObserver(() => {
    if (!observedCanvas?.isConnected) {
      box = null;
      return;
    }
    measureBox(observedCanvas);
  });
  const initialCanvas = view();
  if (initialCanvas) {
    observedCanvas = initialCanvas;
    canvasSizes.observe(initialCanvas);
  }
  addEventListener("resize", syncViewport);
  addEventListener("scroll", syncViewport, { passive: true });
  globalThis.visualViewport?.addEventListener("resize", syncViewport);
  globalThis.visualViewport?.addEventListener("scroll", syncViewport);
  new MutationObserver(() => {
    box = null;
  }).observe(root, {
    attributes: true,
    attributeFilter: ["style"],
  });
  const ensureBox = () => {
    const canvas = view();
    if (box && box.canvas === canvas && box.width > 0 && box.height > 0) return box;
    return measureBox(canvas);
  };

  const at = (event) => toCanvas(event.clientX, event.clientY);
  // Page position → the canvas's own CSS pixels.
  const toCanvas = (x, y) => {
    const b = ensureBox();
    if (!b) return [x, y];
    if (b.turned) return [(y - b.top) * b.sx, (b.right - x) * b.sy];
    return [(x - b.left) * b.sx, (y - b.top) * b.sy];
  };

  const activePointers = new Set();
  const pointer = (event) => {
    if (!capture) return;
    if (event.type === "pointerdown") {
      if (activePointers.size === 0) box = null;
      activePointers.add(event.pointerId);
    } else if (event.type === "pointerup" || event.type === "pointercancel") {
      activePointers.delete(event.pointerId);
    }
    if (event.pointerType === "touch" || event.pointerType === "pen") {
      const [x, y] = at(event);
      const kind = event.pointerType === "touch" ? 0 : 1;
      const phase = { pointerdown: 0, pointermove: 1, pointerup: 2 }[event.type] ?? 3;
      const outcome = onTouchPointer(event.pointerId, kind, phase, x, y, event.timeStamp, event.isPrimary);
      if (outcome > 0) {
        if (event.cancelable) event.preventDefault();
        if (outcome === 2) onFocusText();
        else if (outcome === 3) onFocusConsole();
        else if (outcome === 4) paste(true);
        return;
      }
    }
    // Mouse and unconsumed pen. A button pressed or released while another is
    // held arrives as pointermove with `button` set.
    if (event.type === "pointercancel") return;
    // Mouse look needs pointer lock, which browsers grant on a click. It
    // asks for unaccelerated movement, as the original reads raw counts
    // (docs/architecture/input.md); where that is unsupported, a plain lock.
    if (level && event.type === "pointerdown" && event.pointerType === "mouse" && !locked()) {
      root.requestPointerLock?.({ unadjustedMovement: true })?.catch?.((error) => {
        if (error?.name === "NotSupportedError") root.requestPointerLock()?.catch?.(() => {});
      });
    }
    if (event.button >= 0 && BUTTONS[event.button]) {
      const pressed = event.type === "pointermove" ? (event.buttons & BUTTON_BITS[event.button]) !== 0 : event.type === "pointerdown";
      send(["button", ...at(event), BUTTONS[event.button], pressed, event.timeStamp]);
      if (event.type !== "pointermove" && event.cancelable) event.preventDefault();
    } else if (locked()) {
      send(["motion", event.movementX, event.movementY]);
    } else {
      send(["move", ...at(event)]);
    }
  };
  const onInput = (handler) => (event) => {
    if (capture) timeInput(() => handler(event));
  };
  for (const type of ["pointermove", "pointerdown", "pointerup", "pointercancel"]) {
    addEventListener(type, onInput(pointer), { passive: false });
  }
  addEventListener("contextmenu", (event) => capture && event.preventDefault());
  // The back and forward buttons navigate on their mouseup, which Chrome
  // lets the page cancel (believed, not measured).
  addEventListener("mouseup", (event) => capture && event.button >= 3 && event.preventDefault());
  // Prevent touches and synthetic mouse events on the canvas from blurring a
  // focused `#console-entry` or `#text-entry`, and raise `#console-entry` on
  // `touchend` when `TouchControls` requests it (iOS raises the software
  // keyboard on focus inside `touchend`).
  addEventListener(
    "touchstart",
    (event) => {
      if (capture && consoleFocused && !inOffer(event) && event.cancelable) event.preventDefault();
    },
    { passive: false },
  );
  addEventListener(
    "mousedown",
    (event) => {
      if (capture && consoleFocused && !inOffer(event) && event.cancelable) event.preventDefault();
    },
    { passive: false },
  );
  addEventListener(
    "touchend",
    (event) => {
      if (!capture || inOffer(event)) return;
      timeInput(() => {
        if (onTouchEnd()) {
          if (event.cancelable) event.preventDefault();
          onFocusConsole();
        } else if ((cursor || consoleFocused) && event.cancelable) {
          event.preventDefault();
        }
      });
    },
    { passive: false },
  );
  // Wheel steps (our choice): one per line or page, one per WHEEL_PIXELS of
  // pixel scrolling (trackpads send many small deltas); negative is up.
  let wheel = 0;
  addEventListener(
    "wheel",
    onInput((event) => {
      event.preventDefault();
      if (event.deltaMode !== 0) {
        send(["wheel", Math.sign(event.deltaY)]);
        return;
      }
      wheel += event.deltaY;
      const steps = Math.trunc(wheel / WHEEL_PIXELS);
      if (steps !== 0) {
        wheel -= steps * WHEEL_PIXELS;
        send(["wheel", steps]);
      }
    }),
    { passive: false },
  );

  const key = (event) => {
    const name = KEYS[event.code];
    if (!capture || !name) return;
    // A character into the text entry is its text, not a key.
    if (entry(event) && event.key?.length === 1 && !event.ctrlKey && !event.metaKey) return;
    if (!BROWSER_KEYS.has(event.code)) event.preventDefault();
    const pressed = event.type === "keydown";
    // Physical presses only; shortcuts with modifiers belong to the
    // browser. While the character takes keys Control is a game key
    // (crouch), so keys pressed with it are the game's there; the engine
    // decides which reach the character.
    if (pressed && (event.repeat || event.metaKey || event.altKey || (event.ctrlKey && !keys))) return;
    press(name, pressed);
  };
  const press = (name, pressed) => {
    if (pressed && name === "insert" && consoleOpen) {
      paste();
      return;
    }
    keySend(["key", name, pressed]);
  };
  // Insert (and the canvas key strip's Paste) in the open console reads the
  // clipboard (#639): the press goes with what was read, and keys after it
  // wait for it, keeping their order.
  let reads = 0;
  let queue = Promise.resolve();
  const keySend = (message) => {
    if (reads === 0) send(message);
    else queue = queue.then(() => send(message));
  };
  // Pasted into `#console-entry` (the device keyboard's own paste): what
  // Insert does with that text.
  const pasted = (text) => {
    keySend(["key", "insert", true, ...(text === "" ? ["none"] : ["text", text])]);
    keySend(["key", "insert", false]);
  };
  const paste = (release = false) => {
    reads += 1;
    // Read within the user gesture handler; no clipboard API is a failed read.
    const read = new Promise((resolve) => resolve(navigator.clipboard.readText())).then(
      (text) => (text === "" ? ["none"] : ["text", text]),
      () => ["unavailable"],
    );
    queue = queue
      .then(() => read)
      .then((clipboard) => {
        reads -= 1;
        send(["key", "insert", true, ...clipboard]);
        if (release) send(["key", "insert", false]);
      });
  };
  addEventListener("keydown", onInput(key));
  addEventListener("keyup", onInput(key));
  // Gamepads have no events for buttons and axes: poll each frame.
  const pads = new Map(); // index → { buttons, axes } last sent
  // The engine releases everything. Our choice: a button still held counts
  // as released until pressed again, like a key (sending it again would be
  // a fresh press: a toggle, a jump, an Escape); stick and trigger values are
  // sent again by the next poll.
  const releaseAll = () => {
    activePointers.clear();
    send(["blur"]);
    for (const last of pads.values()) last.axes = {};
  };
  addEventListener("blur", () => capture && releaseAll());
  // Nor do releases reach a hidden page (our design, #93).
  document.addEventListener("visibilitychange", () => capture && document.visibilityState === "hidden" && releaseAll());
  // Losing pointer lock (Escape, or the browser taking it back) may swallow
  // releases: nothing stays held. The browser takes Escape to leave pointer
  // lock (documented: the Pointer Lock specification's exit gesture; believed
  // for Chrome), so the engine is told: in a level it opens the menu, as
  // Escape would have.
  document.addEventListener("pointerlockchange", () => {
    if (locked()) return;
    if (leaving) {
      leaving = false;
      return;
    }
    if (!capture) return;
    releaseAll();
    send(["unlock"]);
  });
  let polling = false;
  let xrActive = false;
  const poll = () => {
    if (!capture || xrActive) return;
    const list = navigator.getGamepads?.();
    if (!list) return;
    let hasStandard = false;
    for (let i = 0; i < list.length; i++) {
      if (list[i]?.mapping === "standard") {
        hasStandard = true;
        break;
      }
    }
    if (!hasStandard) return;
    timeInput(() => {
      for (const pad of list) {
        if (!pad || pad.mapping !== "standard") continue;
        const last = pads.get(pad.index) ?? { buttons: {}, axes: {} };
        pads.set(pad.index, last);
        for (const [index, name] of PAD_BUTTON_ENTRIES) {
          const pressed = pad.buttons[index]?.pressed ?? false;
          if (pressed !== (last.buttons[index] ?? false)) {
            last.buttons[index] = pressed;
            send(["pad", name, pressed]);
          }
        }
        for (const [index, key, name] of PAD_AXIS_ENTRIES) {
          const value = pad.axes[index] ?? 0;
          if (Math.abs(value - (last.axes[key] ?? 0)) >= AXIS_EPSILON) {
            last.axes[key] = value;
            send(["axis", name, value]);
          }
        }
        for (const [index, key, name] of PAD_TRIGGER_ENTRIES) {
          const value = pad.buttons[index]?.value ?? 0;
          if (Math.abs(value - (last.axes[key] ?? 0)) >= AXIS_EPSILON) {
            last.axes[key] = value;
            send(["axis", name, value]);
          }
        }
      }
    });
  };
  const pollFrame = () => {
    if (!capture || xrActive) {
      polling = false;
      return;
    }
    poll();
    requestAnimationFrame(pollFrame);
  };

  const setCursor = (shown) => {
    cursor = shown;
  };

  const setLevel = (on, takesKeys = on) => {
    level = on;
    keys = takesKeys;
    if (!on && locked()) {
      leaving = true;
      document.exitPointerLock();
    }
  };

  const setCapture = (on) => {
    if (on === capture) return;
    capture = on;
    activePointers.clear();
    box = null;
    // The engine takes touch gestures (no scrolling or zooming).
    document.documentElement.toggleAttribute("data-engine-input", on);
    pads.clear();
    if (!pollExternally && on && !xrActive && !polling) {
      polling = true;
      requestAnimationFrame(pollFrame);
    }
  };
  const setXrActive = (on) => {
    if (on === xrActive) return;
    xrActive = on;
    pads.clear();
    if (!pollExternally && !on && capture && !polling) {
      polling = true;
      requestAnimationFrame(pollFrame);
    }
  };
  const setConsole = (open) => {
    consoleOpen = open;
  };
  const setConsoleFocused = (focused) => {
    consoleFocused = Boolean(focused);
    requestAnimationFrame(syncViewport);
    setTimeout(syncViewport, 350);
  };
  // `#console-entry` forwarding, in order with the keyboard's keys.
  const consoleKeys = {
    press: (name, pressed) => capture && press(name, pressed),
    type: (text) => capture && keySend(["typed", text]),
    paste: (text) => capture && consoleOpen && pasted(text),
    pasteClipboard: () => capture && consoleOpen && paste(true),
  };
  return {
    setCapture,
    setLevel,
    setCursor,
    setConsole,
    setConsoleFocused,
    setXrActive,
    syncViewport,
    releaseAll,
    poll,
    consoleKeys,
  };
}
