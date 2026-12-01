// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

// Input forwarding (#31): pointer (mouse and touch) and keyboard events
// synthesized in the page reach the engine's input state. Gamepads cannot be
// synthesized; their mapping is unit-tested in volya-engine-core.

import { assert, assertEqual } from "./harness.js";

const state = () => volya.call("input_state");
const view = () => document.getElementById("view");
const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

/** Actions recorded after `before` (an `input_state` result). */
async function since(before) {
  const after = await state();
  return { after, actions: after.recent.filter((a) => a.seq > before.count) };
}

/** The page position of canvas position (x, y), CSS pixels. */
function client(x, y) {
  const rect = view().getBoundingClientRect();
  // Turned 90° clockwise on upright phones (style.css).
  if (rotated()) return [rect.right - y, rect.top + x];
  return [rect.left + x, rect.top + y];
}

function rotated() {
  const rect = view().getBoundingClientRect();
  return rect.width < rect.height !== view().clientWidth < view().clientHeight;
}

/** Dispatches a pointer event at canvas position (x, y); false if its default was prevented. */
function pointer(type, x, y, init = {}) {
  const [clientX, clientY] = client(x, y);
  const event = new PointerEvent(type, {
    clientX,
    clientY,
    pointerId: 1,
    pointerType: "mouse",
    isPrimary: true,
    button: -1,
    buttons: 0,
    bubbles: true,
    cancelable: true,
    ...init,
  });
  return document.body.dispatchEvent(event);
}

/** Dispatches a key event; false if its default was prevented. */
function key(type, code, init = {}) {
  return document.body.dispatchEvent(new KeyboardEvent(type, { code, bubbles: true, cancelable: true, ...init }));
}

function assertNear(actual, expected, message) {
  const close = actual.length === expected.length && actual.every((v, i) => Math.abs(v - expected[i]) < 1e-3);
  assert(close, `${message}: expected ${JSON.stringify(expected)}, got ${JSON.stringify(actual)}`);
}

const summary = (actions) =>
  actions.map((a) => (a.action === "cursor" ? "cursor" : `${a.action} ${a.control}${a.double ? " double" : ""}`));

export const tests = {
  "input goes to the page by default": async () => {
    const before = await state();
    assertEqual(before.capture, false, "capture");
    pointer("pointermove", 10, 10);
    key("keydown", "ArrowDown");
    key("keyup", "ArrowDown");
    const { actions } = await since(before);
    assertEqual(actions.length, 0, "actions");
    assert(!document.documentElement.hasAttribute("data-engine-input"), "page gestures are the page's");
  },

  "input_capture hands input to the engine": async () => {
    await volya.call("input_capture", { on: true });
    assertEqual((await state()).capture, true, "capture");
    assert(document.documentElement.hasAttribute("data-engine-input"), "data-engine-input");
    assertEqual(getComputedStyle(document.documentElement).touchAction, "none", "touch-action");
  },

  "screen size is the canvas's CSS size": async () => {
    assertEqual((await state()).screen, [view().clientWidth, view().clientHeight]);
  },

  "the game is drawn in landscape; upright phones turn it": async () => {
    assert(view().clientWidth >= view().clientHeight, `canvas ${view().clientWidth}×${view().clientHeight}`);
    const portrait = innerHeight > innerWidth;
    const coarse = matchMedia("(pointer: coarse)").matches;
    assertEqual(rotated(), portrait && coarse, "turned");
    // Keyboards (and gamepads, which share the path) reach the game in any
    // orientation; touches are covered by the tests below, which run turned
    // on the upright simulator.
    const before = await state();
    key("keydown", "ArrowDown");
    key("keyup", "ArrowDown");
    assertEqual(summary((await since(before)).actions), ["press down", "release down"], "keys");
  },

  "mouse moves the cursor": async () => {
    const { clientWidth: w, clientHeight: h } = view();
    pointer("pointermove", w / 4, h / 4);
    const s = await state();
    assertNear(s.cursor, [-0.5, -0.5], "normalized");
    assertNear(s.ui, [256, 192], "ui");
    const [cx, cy] = client(w + 50, -50);
    let canvasRectReads = 0;
    const canvas = view();
    const origGetRect = canvas.getBoundingClientRect.bind(canvas);
    canvas.getBoundingClientRect = () => {
      canvasRectReads++;
      return origGetRect();
    };
    try {
      document.body.dispatchEvent(
        new PointerEvent("pointermove", { clientX: cx, clientY: cy, pointerId: 1, pointerType: "mouse", isPrimary: true, button: -1, buttons: 0, bubbles: true, cancelable: true }),
      );
      assertEqual(canvasRectReads, 0, "canvas geometry cached during pointermove");
    } finally {
      canvas.getBoundingClientRect = origGetRect;
    }
    assertNear((await state()).cursor, [1, -1], "clamped to the corner");
  },

  "mouse click presses the left button; a quick second click is a double click": async () => {
    const { clientWidth: w, clientHeight: h } = view();
    const before = await state();
    let prevented = false;
    for (let i = 0; i < 2; i++) {
      prevented = !pointer("pointerdown", w / 2, h / 2, { button: 0, buttons: 1 }) || prevented;
      pointer("pointerup", w / 2, h / 2, { button: 0, buttons: 0 });
    }
    const { after, actions } = await since(before);
    assert(prevented, "default prevented");
    assertEqual(summary(actions), [
      "cursor",
      "press mouse_left",
      "release mouse_left",
      "press mouse_left double",
      "release mouse_left",
    ]);
    assertNear(after.cursor, [0, 0], "cursor");
  },

  "a right button pressed while the left is held": async () => {
    await sleep(300); // Not a double click with the clicks above.
    const before = await state();
    pointer("pointerdown", 0, 0, { button: 0, buttons: 1 });
    pointer("pointermove", 0, 0, { button: 2, buttons: 3 });
    const held = (await state()).held;
    pointer("pointermove", 0, 0, { button: 2, buttons: 1 });
    pointer("pointerup", 0, 0, { button: 0, buttons: 0 });
    const { actions } = await since(before);
    assertEqual(held, ["mouse_left", "mouse_right"], "held");
    assertEqual(summary(actions), [
      "cursor",
      "press mouse_left",
      "press mouse_right",
      "release mouse_right",
      "release mouse_left",
    ]);
  },

  "the back and forward buttons press mouse4 and mouse5": async () => {
    const before = await state();
    pointer("pointerdown", 0, 0, { button: 3, buttons: 8 });
    pointer("pointermove", 0, 0, { button: 4, buttons: 24 });
    const held = (await state()).held;
    pointer("pointermove", 0, 0, { button: 4, buttons: 8 });
    pointer("pointerup", 0, 0, { button: 3, buttons: 0 });
    const { actions } = await since(before);
    assertEqual(held, ["mouse4", "mouse5"], "held");
    assertEqual(summary(actions), ["press mouse4", "press mouse5", "release mouse5", "release mouse4"]);
  },

  "touch controls (#856, #1328, #1359): with the game's cursor the canvas is a trackpad (slides move it, taps click, two-finger taps right-click, pinches magnify the picture) and Menu is back; in the level they are not": async () => {
    const touchState = () => volya.call("touch_controls_state");
    const debugTouch = (args) => volya.call("debug_touch_state", args);
    const centre = ([x, y, w, h]) => [x + w / 2, y + h / 2];
    const button = (tc, name) => tc.buttons.find((b) => b.name === name);
    const touch = (type, [x, y], id = 7) =>
      pointer(type, x, y, {
        pointerId: id,
        pointerType: "touch",
        isPrimary: id === 7 || id === 11,
        button: type === "pointermove" ? -1 : 0,
        buttons: type === "pointerup" ? 0 : 1,
      });
    const canvas = view();
    const { clientWidth: w, clientHeight: h } = canvas;
    try {
      await sleep(300);
      let tc = await debugTouch({ reset: true });
      assertEqual(tc.view, "hidden", "hidden without the cursor");
      tc = await debugTouch({ cursor_shown: true, touched: true });
      await new Promise((r) => requestAnimationFrame(r));
      assertEqual(tc.view, "cursor", "the cursor's controls");
      assert(tc.move_area === null && tc.look_area === null && tc.stick === null, "no stick, no look half");
      assertEqual(tc.trackpad_area, [0, 0, w, h], "the whole canvas a trackpad");
      assertEqual(tc.buttons.map((b) => b.name), ["menu"], "Menu alone");
      // Trackpad emulation (#1359): a one-finger slide moves the cursor
      // relatively, without a click.
      const spot = [w / 2, h / 2];
      const origin = [100, h - 100];
      const beforeSlide = await state();
      touch("pointerdown", spot);
      touch("pointermove", [spot[0] + 40, spot[1]]);
      touch("pointerup", [spot[0] + 40, spot[1]]);
      const slid = (await since(beforeSlide)).actions;
      assert(summary(slid).length > 0 && summary(slid).every((a) => a === "cursor"), `the slide: ${summary(slid)}`);
      // A tap is the left button (focusing the save field's text entry in
      // its lift: game-screens); a two-finger tap is the right button; Menu
      // is back.
      tc = await touchState();
      const before = await state();
      touch("pointerdown", spot);
      touch("pointerup", spot);
      // Past the tap's wait for a drag (TAP_DRAG_MS), so its release goes.
      await sleep(300);
      await touchState();
      touch("pointerdown", spot, 7);
      touch("pointerdown", [spot[0] + 60, spot[1]], 8);
      touch("pointerup", spot, 7);
      touch("pointerup", [spot[0] + 60, spot[1]], 8);
      touch("pointerdown", centre(button(tc, "menu").rect));
      touch("pointerup", centre(button(tc, "menu").rect));
      assertEqual(
        summary((await since(before)).actions).filter((a) => a !== "cursor"),
        [
          "press mouse_left",
          "release mouse_left",
          "press mouse_right",
          "release mouse_right",
          "press escape",
          "release escape",
        ],
        "the taps and Menu",
      );
      // A pinch (#1360) magnifies the picture by the ratio of the fingers'
      // distances, up to 4 times, and sends the game nothing.
      await sleep(300);
      const beforePinch = await state();
      touch("pointerdown", [spot[0] - 30, spot[1]], 7);
      touch("pointerdown", [spot[0] + 30, spot[1]], 8);
      for (let i = 1; i <= 5; i++) {
        touch("pointermove", [spot[0] - 30 - 6 * i, spot[1]], 7);
        touch("pointermove", [spot[0] + 30 + 6 * i, spot[1]], 8);
      }
      touch("pointerup", [spot[0] - 60, spot[1]], 7);
      touch("pointerup", [spot[0] + 60, spot[1]], 8);
      tc = await touchState();
      assert(Math.abs(tc.zoom - 2) < 1e-3, `the pinch's magnification: ${tc.zoom}`);
      assertEqual(summary((await since(beforePinch)).actions), [], "the pinch reaches no game");
      // Tap, then touch again and hold: the left button held; as the screen
      // goes, released as it was pressed.
      await sleep(300);
      const beforeLevel = await state();
      touch("pointerdown", spot, 7);
      touch("pointerup", spot, 7);
      touch("pointerdown", spot, 8);
      assertEqual((await state()).held, ["mouse_left"], "the left button held");
      tc = await debugTouch({ cursor_shown: false, level: true });
      assertEqual(tc.view, "level", "the level's controls");
      assertEqual(tc.zoom, 1, "the magnification ends with the cursor's screens");
      assertEqual((await state()).held, [], "the left button let go");
      assertEqual(summary((await since(beforeLevel)).actions), ["press mouse_left", "release mouse_left"], "let go");
      touch("pointerup", spot, 8);
      // Two-thumb `pointermove` (#1291): cached canvas geometry (zero `getBoundingClientRect`).
      const movePts = [0, 14, 28, 56].map((dx) => [origin[0] + dx, origin[1]]);
      const lookPts = [0, 20, 40].map((dx) => [w - 140 + dx, origin[1]]);
      touch("pointerdown", movePts[0], 11);
      assert((await touchState()).stick.held, "stick held synchronously on pointerdown");
      let rectReads = 0;
      const origGetRect = canvas.getBoundingClientRect.bind(canvas);
      canvas.getBoundingClientRect = () => {
        rectReads++;
        return origGetRect();
      };
      try {
        const dispatchRaw = (type, [cx, cy], id) =>
          document.body.dispatchEvent(
            new PointerEvent(type, {
              clientX: cx,
              clientY: cy,
              pointerId: id,
              pointerType: "touch",
              isPrimary: id === 11,
              button: type === "pointermove" ? -1 : 0,
              buttons: type === "pointerup" ? 0 : 1,
              bubbles: true,
              cancelable: true,
            }),
          );
        const moveClient = movePts.map(([x, y]) => {
          const r = origGetRect();
          const rot = r.width < r.height !== w < h;
          return rot ? [r.right - y, r.top + x] : [r.left + x, r.top + y];
        });
        const lookClient = lookPts.map(([x, y]) => {
          const r = origGetRect();
          const rot = r.width < r.height !== w < h;
          return rot ? [r.right - y, r.top + x] : [r.left + x, r.top + y];
        });
        dispatchRaw("pointerdown", lookClient[0], 12);
        dispatchRaw("pointermove", moveClient[1], 11);
        dispatchRaw("pointermove", lookClient[1], 12);
        dispatchRaw("pointermove", moveClient[2], 11);
        dispatchRaw("pointermove", lookClient[2], 12);
        assertEqual(rectReads, 0, "cached geometry during two-thumb pointermove");
        canvas.getBoundingClientRect = origGetRect;
        assertNear((await touchState()).stick.knob, [28, 0], "knob at 28 px");
        dispatchRaw("pointermove", moveClient[3], 11);
        dispatchRaw("pointerup", moveClient[3], 11);
        dispatchRaw("pointerup", lookClient[2], 12);
        assertNear((await touchState()).stick.knob, [0, 0], "knob reset immediately on pointerup");
      } finally {
        canvas.getBoundingClientRect = origGetRect;
      }
      // The PDA open over the level: the cursor's controls and PDA.
      tc = await debugTouch({ level: false, pda: true, cursor_shown: true });
      assertEqual(tc.view, "cursor", "over the PDA");
      assertEqual(tc.buttons.map((b) => b.name).sort(), ["menu", "pda"], "Menu and PDA");
      // The console open: none of them.
      tc = await debugTouch({ pda: false, console_open: true, cursor_shown: true });
      assertEqual(tc.view, "hidden", "hidden under the console");
      tc = await debugTouch({ console_open: false });
      assertEqual(tc.view, "cursor", "back");
    } finally {
      await debugTouch({ reset: true, touched: matchMedia("(pointer: coarse)").matches });
    }
  },

  "touch moves the cursor there and presses": async () => {
    await sleep(300);
    const { clientWidth: w, clientHeight: h } = view();
    const before = await state();
    const touch = { pointerType: "touch", button: 0, buttons: 1 };
    const prevented = !pointer("pointerdown", (3 * w) / 4, h / 2, touch);
    const held = (await state()).held;
    pointer("pointermove", (3 * w) / 4, (3 * h) / 4, { ...touch, button: -1 });
    // Further fingers do not move the cursor (they reach the free camera).
    pointer("pointerdown", 0, 0, { ...touch, pointerId: 2, isPrimary: false });
    pointer("pointerup", (3 * w) / 4, (3 * h) / 4, { ...touch, buttons: 0 });
    const { after, actions } = await since(before);
    assert(prevented, "default prevented");
    assertEqual(held, ["mouse_left"], "held while touching");
    assertEqual(summary(actions), ["cursor", "press mouse_left", "cursor", "release mouse_left"]);
    assertNear(after.cursor, [0.5, 0.5], "cursor");
  },

  "a cancelled touch releases": async () => {
    await sleep(300);
    const before = await state();
    const touch = { pointerType: "touch", button: 0, buttons: 1 };
    pointer("pointerdown", 0, 0, touch);
    pointer("pointercancel", 0, 0, { ...touch, buttons: 0 });
    const { after, actions } = await since(before);
    assertEqual(summary(actions), ["cursor", "press mouse_left", "release mouse_left"]);
    assertEqual(after.held, [], "held");
  },

  "keys press and release; auto-repeat is not a press": async () => {
    const before = await state();
    const prevented = !key("keydown", "ArrowDown");
    key("keydown", "ArrowDown", { repeat: true });
    const held = (await state()).held;
    key("keyup", "ArrowDown");
    for (const code of ["ArrowUp", "Enter", "Escape", "KeyQ"]) {
      key("keydown", code);
      key("keyup", code);
    }
    const { actions } = await since(before);
    assert(prevented, "arrow keys do not scroll the page");
    assertEqual(held, ["down"], "held");
    assertEqual(summary(actions), [
      "press down",
      "release down",
      ...["up", "enter", "escape", "q"].flatMap((k) => [`press ${k}`, `release ${k}`]),
    ]);
  },

  "keys outside the game's key list and browser shortcuts are not forwarded": async () => {
    const before = await state();
    // IntlBackslash (the key left of Z on ISO keyboards) has no name in the
    // game's key list (options-screens.md section 11.2).
    key("keydown", "IntlBackslash");
    key("keyup", "IntlBackslash");
    key("keydown", "KeyQ", { metaKey: true });
    const { actions } = await since(before);
    assertEqual(actions.length, 0, "actions");
    // A key of the list is forwarded, so it can be bound.
    key("keydown", "KeyZ");
    key("keyup", "KeyZ");
    const after = await since(before);
    assertEqual(summary(after.actions.filter((a) => a.action !== "cursor")), ["press z", "release z"], "KeyZ");
  },

  "Control with a key is the browser's outside a level": async () => {
    const before = await state();
    key("keydown", "KeyQ", { ctrlKey: true });
    key("keyup", "KeyQ", { ctrlKey: true });
    const { actions } = await since(before);
    // The release arrives, but nothing was pressed.
    assertEqual(summary(actions.filter((a) => a.action !== "cursor")), [], "actions");
  },

  "blur and pointer-lock loss release everything held": async () => {
    for (const event of [() => dispatchEvent(new Event("blur")), () => document.dispatchEvent(new Event("pointerlockchange"))]) {
      key("keydown", "ArrowUp");
      pointer("pointerdown", 5, 5, { button: 0, buttons: 1 });
      const held = (await state()).held;
      assert(held.includes("up") && held.includes("mouse_left"), `held ${held}`);
      event();
      assertEqual((await state()).held, [], "released");
    }
  },

  "standard gamepad View, Menu, L3 and R3 buttons reach the engine": async () => {
    const pad = { index: 0, mapping: "standard", axes: [0, 0, 0, 0], buttons: Array.from({ length: 17 }, () => ({ pressed: false, value: 0 })) };
    const getGamepads = navigator.getGamepads;
    navigator.getGamepads = () => [pad];
    try {
      for (const [index, expected] of [
        [8, "view"],
        [9, "escape"],
        [10, "left_stick"],
        [11, "right_stick"],
      ]) {
        const before = await state();
        pad.buttons[index].pressed = true;
        for (let i = 0; i < 50 && !(await state()).held.includes(expected); i++) await sleep(20);
        assert((await state()).held.includes(expected), `button ${index} held as ${expected}`);
        pad.buttons[index].pressed = false;
        for (let i = 0; i < 50 && (await state()).held.includes(expected); i++) await sleep(20);
        assertEqual(summary((await since(before)).actions), [`press ${expected}`, `release ${expected}`], `button ${index}`);
      }
    } finally {
      navigator.getGamepads = getGamepads;
    }
  },

  "a gamepad button held through blur or pointer-lock loss is not pressed again": async () => {
    const pad = { index: 0, mapping: "standard", axes: [0, 0, 0, 0], buttons: Array.from({ length: 17 }, () => ({ pressed: false, value: 0 })) };
    const getGamepads = navigator.getGamepads;
    navigator.getGamepads = () => [pad];
    try {
      pad.buttons[0].pressed = true;
      for (let i = 0; i < 50 && !(await state()).held.includes("enter"); i++) await new Promise((r) => setTimeout(r, 20));
      assert((await state()).held.includes("enter"), "south held as Enter");
      for (const event of [() => dispatchEvent(new Event("blur")), () => document.dispatchEvent(new Event("pointerlockchange"))]) {
        event();
        const before = await state();
        assertEqual(before.held, [], "released");
        // Several polls with the button still down.
        await new Promise((r) => setTimeout(r, 200));
        const { after, actions } = await since(before);
        assertEqual(summary(actions), [], "no new press");
        assertEqual(after.held, [], "still released");
      }
    } finally {
      pad.buttons[0].pressed = false;
      await new Promise((r) => setTimeout(r, 100));
      navigator.getGamepads = getGamepads;
    }
  },

  "losing capture releases held input and returns input to the page": async () => {
    key("keydown", "ArrowUp");
    assertEqual((await state()).held, ["up"], "held");
    await volya.call("input_capture", { on: false });
    const before = await state();
    assertEqual(before.held, [], "released");
    assertEqual(summary(before.recent.slice(-1)), ["release up"], "release recorded");
    assert(!document.documentElement.hasAttribute("data-engine-input"), "data-engine-input");
    pointer("pointermove", 5, 5);
    key("keydown", "ArrowDown");
    const { actions } = await since(before);
    assertEqual(actions.length, 0, "actions");
  },
};
