// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

// Playing a level from the kept import, with every input path: the desktop's
// full screen offer and Keyboard Lock, the keyboard (walk, jump, torch, the
// console and its clipboard), the touch controls and zoom guard, the
// inventory screen (pointer lock, mouse, touch), the PDA window (its keys,
// mouse, the touch PDA button, trackpad emulation's slides and taps), the
// touch controls (the stick and its sprint lock, the look curve, Jump,
// Crouch and Menu), and a gamepad.

import { assert, assertEqual, skip } from "./harness.js";
import {
  centreOf,
  centreOfRow,
  clickAt,
  client,
  coarse,
  cursorButton,
  cursorControls,
  doorSound,
  enterLevel,
  gpu,
  inGame,
  keptSetup,
  keptTeardown,
  key,
  needsGame,
  nextTouch,
  pinch,
  pointer,
  quitToTitle,
  rectCentre,
  render,
  sleep,
  state,
  slideTo,
  twoFingerSlide,
  tapClick,
  touchCanvas,
  touchControlsState,
  turned,
  until,
  view,
} from "./game.js";

const tcButton = (tc, name) => tc.buttons.find((b) => b.name === name);

async function untilTouch(test, what, ms = 5000) {
  const deadline = performance.now() + ms;
  let tc;
  while (performance.now() < deadline) {
    tc = await touchControlsState();
    if (test(tc)) return tc;
    await sleep(20);
  }
  throw new Error(`timed out waiting for ${what}; touch_controls_state ${JSON.stringify(tc).slice(0, 400)}`);
}

export const tests = {
  ...keptSetup({ level: true }),

  "desktop: full screen with Keyboard Lock is offered in the level; accepting locks the keys, then asks for full screen": async () => {
    needsGame();
    await until((s) => s.phase === "level" && !s.menu && !s.intro, "the level's controls");
    const offer = document.getElementById("fullscreen-offer");
    if (coarse()) {
      assert(offer.hidden, "no offer on a touch device");
      skip("desktop only: a touch device gets no offer");
    }
    const request = Element.prototype.requestFullscreen;
    const native = Boolean(navigator.keyboard?.lock);
    // Headless Chrome can't enter full screen without a real gesture: the
    // APIs are stubbed, recording their calls.
    const calls = [];
    const keyboard = { lock: async (codes) => calls.push(["lock", codes]), unlock: () => calls.push(["unlock"]) };
    Object.defineProperty(navigator, "keyboard", { value: keyboard, configurable: true });
    Element.prototype.requestFullscreen = async function () {
      calls.push(["fullscreen", this === document.documentElement]);
      Object.defineProperty(document, "fullscreenElement", { value: document.documentElement, configurable: true });
      document.dispatchEvent(new Event("fullscreenchange"));
    };
    // Not offered on macOS (our choice): the platform reads as Windows here.
    Object.defineProperty(navigator, "userAgentData", { value: { platform: "Windows" }, configurable: true });
    const exit = document.exitFullscreen;
    document.exitFullscreen = async () => {
      calls.push(["exit"]);
      delete document.fullscreenElement;
      document.dispatchEvent(new Event("fullscreenchange"));
    };
    const render = () => document.dispatchEvent(new Event("fullscreenchange"));
    // The engine stops owning the screen (as when the player quits), then
    // owns it again: to the offer, the game ended and a new one began.
    const newGame = async () => {
      await volya.call("input_capture", { on: false });
      await volya.call("input_capture", { on: true });
    };
    const shown = async (want) => {
      for (let i = 0; i < 50 && offer.hidden === want; i++) await sleep(20);
      return !offer.hidden;
    };
    try {
      // Shown now that the APIs are there (it shows again on any change).
      render();
      assert(await shown(true), "the offer shows");
      const button = offer.querySelector("button:not(.close)");
      const close = offer.querySelector("button.close");
      assertEqual([button.textContent, offer.querySelector("p").textContent], ["Full screen", "Keeps shortcuts such as Ctrl+W in the game. Hold Esc to leave full screen."], "text");
      assertEqual(close.getAttribute("aria-label"), "Close", "the close control");
      // Closed, it stays away in this game, through the menu too.
      close.click();
      assert(offer.hidden, "closed");
      render();
      key("Escape");
      await until((s) => inGame(s), "the in-game menu");
      key("Escape");
      await until((s) => s.phase === "level" && !s.menu, "back in the game");
      assert(!(await shown(true)), "not shown again after the menu");
      // The next game offers it again.
      await newGame();
      render();
      assert(await shown(true), "offered in the next game");
      calls.length = 0;
      // A press on it is the page's, not the game's.
      const before = await volya.call("input_state");
      const at = button.getBoundingClientRect();
      button.dispatchEvent(new PointerEvent("pointerdown", { bubbles: true, clientX: at.x + 5, clientY: at.y + 5, pointerType: "mouse", button: 0, buttons: 1 }));
      const after = await volya.call("input_state");
      assert(!after.recent.some((a) => a.seq > before.count && a.action === "press"), "no press reached the game");
      button.click();
      await until(() => calls.some(([c]) => c === "fullscreen"), "full screen asked for");
      assertEqual(calls[0][0], "lock", "the keyboard locked first");
      for (const code of ["KeyW", "KeyT", "KeyN", "Escape", "ControlLeft", "KeyA", "Space"]) {
        assert(calls[0][1].includes(code), `${code} locked: ${calls[0][1]}`);
      }
      // The system's ways out stay its own, bound or not.
      for (const code of ["Tab", "F4", "MetaLeft", "MetaRight"]) {
        assert(!calls[0][1].includes(code), `${code} not locked`);
      }
      assertEqual(calls[1], ["fullscreen", true], "the page's root in full screen");
      assert(offer.hidden, "no offer in full screen");
      // Escape (a short press under the lock) still opens the menu.
      key("Escape");
      await until((s) => inGame(s), "the in-game menu");
      key("Escape");
      await until((s) => s.phase === "level" && !s.menu, "back in the game");
      // The game ends: the page leaves full screen, then the lock ends.
      await volya.call("input_capture", { on: false });
      await until(() => calls.some(([c]) => c === "exit"), "full screen left on quitting");
      await until(() => calls.some(([c]) => c === "unlock"), "unlocked");
      await volya.call("input_capture", { on: true });
      return `navigator.keyboard.lock ${native ? "present" : "absent"} in headless Chrome; locked ${calls[0][1].length} keys`;
    } finally {
      delete navigator.keyboard;
      delete navigator.userAgentData;
      Element.prototype.requestFullscreen = request;
      document.exitFullscreen = exit;
      delete document.fullscreenElement;
      document.dispatchEvent(new Event("fullscreenchange"));
    }
  },

  "keyboard: W walks forward and Space jumps, leaving and regaining the ground": async () => {
    needsGame();
    const player = async () => (await state()).level.player;
    const down = (code) => document.body.dispatchEvent(new KeyboardEvent("keydown", { code, bubbles: true, cancelable: true }));
    const up = (code) => document.body.dispatchEvent(new KeyboardEvent("keyup", { code, bubbles: true, cancelable: true }));
    // Collision stops a run along the start view after about 0.8 m
    // (measured natively): turn half round with the arrow keys (π rad/s)
    // first, where the way is clear for more than a metre.
    let s = await state();
    const yaw = s.level.yaw;
    down("ArrowRight");
    await until((s) => s.level.yaw > yaw + 2.9, "the right arrow to turn round", 3000);
    up("ArrowRight");
    // Space held a moment where the player stands (a ceiling measured
    // 3.2 m above the start): up (0.92 m at most) and back down.
    const ground = await player();
    assert(!ground.airborne, "on the ground at the start");
    down("Space");
    s = await until((s) => s.level.player.airborne, "Space to jump", 2000);
    await sleep(80);
    up("Space");
    let top = s.level.player.position[1];
    s = await until((s) => {
      top = Math.max(top, s.level.player.position[1]);
      return !s.level.player.airborne;
    }, "the jump to land", 3000);
    const height = top - ground.position[1];
    assert(height > 0.5 && height < 1.0, `jump height ${height.toFixed(2)} m`);
    await sleep(400);
    const start = await player();
    down("KeyW");
    s = await until((s) => s.level.player.running && s.level.player.moving, "W to run");
    await sleep(250);
    up("KeyW");
    s = await until((s) => !s.level.player.moving, "the player to stop");
    const p = s.level.player;
    const moved = Math.hypot(p.position[0] - start.position[0], p.position[2] - start.position[2]);
    assert(moved > 0.5, `moved ${moved.toFixed(2)} m`);
    assert(Math.abs(p.position[1] - start.position[1]) < 0.05, `height ${p.position[1] - start.position[1]}`);
    assert(!p.airborne, "still on the ground");
    // The level's controls are live, and with no touch in the level yet
    // desktop Chrome shows no touch controls; a touch device shows them from
    // the start.
    const tc = await untilTouch((tc) => tc.live, "the level's controls are live");
    assertEqual(tc.view, coarse() ? "level" : "hidden", "touch controls hidden until a touch, on desktop");
    // The torch (docs/behavior/torch.md 12): off at the start; L switches
    // it on, its main light and glow with it, and off again.
    assert(s.level.torch && !s.level.torch.on && s.level.torch.attached, "the torch attached and off");
    const active = s.level.lights.active;
    key("KeyL");
    s = await until((s) => s.level.torch.on, "L to switch the torch on");
    assert(s.level.torch.main_active && s.level.torch.glow_on && !s.level.torch.second_active, "its main light and glow");
    assertEqual(s.level.lights.active, active + 1, "one more active light record");
    key("KeyL");
    await until((s) => !s.level.torch.on && s.level.lights.active === active, "L to switch it off");
    return `ran ${moved.toFixed(2)} m, jumped ${height.toFixed(2)} m`;
  },

  "keyboard: the console key opens the console over the level, keys type into it, Insert pastes the clipboard in order, Escape closes it": async () => {
    needsGame();
    if (coarse()) skip("desktop keyboard only: the touch screen's way has its own test");
    await until((s) => s.phase === "level" && !s.menu && !s.intro, "the level's controls");
    const live = (want) => untilTouch((tc) => tc.live === want, `the level's controls live: ${want}`);
    key("Backquote");
    await until((s) => s.console.open, "the console key to open the console");
    await live(false);
    // The clipboard API is stubbed (headless Chrome asks no one): text,
    // then a refused read.
    const clipboard = Object.getOwnPropertyDescriptor(Navigator.prototype, "clipboard");
    let read = async () => "Cfg_Load\tA";
    Object.defineProperty(navigator, "clipboard", { value: { readText: () => read() }, configurable: true });
    try {
      key("KeyQ");
      // Insert, then a key at once: it waits for the read.
      key("Insert");
      key("KeyW");
      await until((s) => s.console.line === "cfg_load aw", "the pasted text, then w");
      read = async () => {
        throw new DOMException("refused", "NotAllowedError");
      };
      key("Insert");
      key("KeyX");
      await until((s) => s.console.line === "cfg_load awx", "a refused read to leave the line");
    } finally {
      delete navigator.clipboard;
      if (clipboard) Object.defineProperty(Navigator.prototype, "clipboard", clipboard);
    }
    key("Escape");
    const s = await until((s) => !s.console.open, "Escape to close the console");
    assert(!s.menu, "Escape closed the console only");
    await live(true);
    return "opened, typed, pasted, closed";
  },

  "touch: Console opens the console and focuses the device keyboard's input; typed characters, Backspace, Return, the key strip (held Up, Paste) and the keyboard's paste type; hidden, a tap on the console raises it; Esc closes; over the menu too": async () => {
    needsGame();
    await until((s) => s.phase === "level" && !s.menu && !s.intro, "the level's controls");
    const entry = document.getElementById("console-entry");
    // A touch anywhere shows the controls (a touch device).
    const t = { pointerType: "touch", isPrimary: true, button: 0, bubbles: true, cancelable: true };
    pointer("pointerdown", client(512, 100), { ...t, pointerId: 70, buttons: 1 });
    pointer("pointerup", client(512, 100), { ...t, pointerId: 70, buttons: 0 });
    let tc = await untilTouch((tc) => tc.live && tc.view === "level", "the touch controls in the level");
    // A touch's tap: its pointer events, then its touchend (as WebKit
    // orders them, believed).
    const release = () => document.body.dispatchEvent(new Event("touchend", { bubbles: true, cancelable: true }));
    const tapRect = (rect, id, { end = true } = {}) => {
      const at = rectCentre(rect);
      touchCanvas("pointerdown", id, at, { isPrimary: true });
      touchCanvas("pointerup", id, at, { isPrimary: true });
      if (end) release();
    };
    // Console, right of Menu in the top row.
    const menu = tcButton(tc, "menu").rect;
    const own = tcButton(tc, "console").rect;
    assert(own[0] > menu[0] + menu[2] && Math.abs(own[1] - menu[1]) < 1, `Console right of Menu: ${JSON.stringify([menu, own])}`);
    // The input is focused in the tap's touchend, where iOS raises the
    // keyboard for a focus.
    tapRect(own, 71, { end: false });
    assert(document.activeElement !== entry, "no focus before the touchend");
    release();
    assertEqual(document.activeElement, entry, "the input focused in the tap's touchend");
    await until((s) => s.console.open, "Console to open the console");
    tc = await untilTouch((tc) => tc.console_strip.shown, "the key strip");
    assertEqual(tc.console_strip.keys.map((k) => k.label), ["Esc", "Tab", "↑", "↓", "PgUp", "PgDn", "Paste"], "the strip's keys");
    // Typed characters as the keys that type them (Cyrillic types nothing).
    const input = (inputType, data) => {
      entry.value = data ?? "";
      entry.dispatchEvent(new InputEvent("input", { inputType, data, bubbles: true }));
    };
    input("insertText", "Zz_Q ~1!ж");
    await until((s) => s.console.line === "zz_q ~1!", "the typed line");
    assertEqual(entry.value, "", "the input emptied");
    const press = (key) => entry.dispatchEvent(new KeyboardEvent("keydown", { key, code: "", bubbles: true, cancelable: true }));
    press("Backspace");
    input("deleteContentBackward");
    await until((s) => s.console.line === "zz_q ~", "Backspace twice");
    press("Enter");
    let s = await until((s) => s.console.line === "" && s.console.log?.includes("zz_q"), "Return to execute the line");
    // Up held on the strip (once any iOS keyboard slide has settled): the history's newest entry.
    const stripKeyRect = async (name) => {
      let prev = null;
      for (let i = 0; i < 30; i++) {
        const cur = (await touchControlsState()).console_strip.keys.find((k) => k.key === name)?.rect;
        if (cur && prev && Math.hypot(cur[0] - prev[0], cur[1] - prev[1]) < 0.5) return cur;
        prev = cur;
        await sleep(25);
      }
      return prev;
    };
    const upAt = rectCentre(await stripKeyRect("up"));
    touchCanvas("pointerdown", 72, upAt, { isPrimary: true });
    assert((await touchControlsState()).console_strip.keys.find((k) => k.key === "up").down, "Up shown held");
    await until((s) => s.console.line === "zz_q ~", "Up to recall the line");
    touchCanvas("pointerup", 72, upAt, { isPrimary: true });
    release();
    // Paste reads the clipboard in its tap (stubbed: headless Chrome asks
    // no one) and replaces the line, as Insert; so does the keyboard's own
    // paste.
    const clipboard = Object.getOwnPropertyDescriptor(Navigator.prototype, "clipboard");
    Object.defineProperty(navigator, "clipboard", { value: { readText: async () => "Hud_Weapon" }, configurable: true });
    try {
      tapRect(await stripKeyRect("insert"), 73);
      await until((s) => s.console.line === "hud_weapon", "Paste");
    } finally {
      delete navigator.clipboard;
      if (clipboard) Object.defineProperty(Navigator.prototype, "clipboard", clipboard);
    }
    input("insertFromPaste", "Stat_Memory");
    await until((s) => s.console.line === "stat_memory", "the keyboard's paste");
    assertEqual(document.activeElement, entry, "strip taps keep the input focused");
    // The keyboard hidden: the console stays open, the strip goes, a tap
    // on the console's area raises the keyboard again.
    entry.blur();
    tc = await untilTouch((tc) => !tc.console_strip.shown && tc.console_area !== null, "the strip with the keyboard hidden");
    assert((await state()).console.open, "the console open with the keyboard hidden");
    tapRect(tc.console_area, 74);
    assertEqual(document.activeElement, entry, "a tap on the console raises the keyboard");
    tc = await untilTouch((tc) => tc.console_strip.shown, "the strip again");
    // Esc closes the console and the keyboard; the controls come back.
    tapRect(await stripKeyRect("escape"), 75);
    s = await until((s) => !s.console.open, "Esc to close the console");
    assert(!s.menu, "Esc closed the console only");
    for (let i = 0; i < 50 && document.activeElement === entry; i++) await sleep(20);
    assert(document.activeElement !== entry, "the keyboard closed");
    await untilTouch((tc) => !tc.console_strip.shown && tc.live, "the strip closed");
    // Over the main menu: Console at the top left, opening the console
    // there; Esc closes it, the menu stays.
    key("Escape");
    await until((s) => inGame(s), "the in-game menu");
    tc = await untilTouch((tc) => Boolean(tcButton(tc, "console")), "Console over the menu");
    const overMenu = tcButton(tc, "console").rect;
    assert(overMenu[0] < 100 && overMenu[1] < 100, `at the top left: ${JSON.stringify(overMenu)}`);
    tapRect(overMenu, 76);
    await until((s) => s.console.open, "Console to open the console over the menu");
    tc = await untilTouch((tc) => !tcButton(tc, "console") && tc.console_strip.shown, "Console hidden while the console is open");
    tapRect(await stripKeyRect("escape"), 77);
    s = await until((s) => !s.console.open, "Esc to close the console over the menu");
    assert(inGame(s), "the menu stays");
    key("Escape");
    await until((s) => s.phase === "level" && !s.menu, "back in the level");
    await untilTouch((tc) => tc.live && tc.view === "level", "back in the level's controls");
    return "opened, typed, recalled, pasted, closed, over the menu too";
  },

  "touch: the controls are drawn from the game's textures": async () => {
    needsGame();
    const tc = await untilTouch((tc) => tc.art === "game" && tc.view === "level", "the controls' game art");
    assertEqual(tc.art_missing, [], "pictures the engine couldn't give");
    const [r, g, b] = tc.art_palette.teal;
    assert(g > r + 60 && b > r + 60, `the posture icon is teal: ${tc.art_palette.teal}`);
    assertEqual(tc.art_palette.grey.length, 3, `the HUD grey: ${tc.art_palette.grey}`);
    if (gpu.state !== "ready") return "art loaded (no GPU capture)";
    const plain = await volya.call("debug_capture", { width: 640, height: 360, overlay: false });
    const withOverlay = await volya.call("debug_capture", { width: 640, height: 360, overlay: true });
    let diff = 0;
    for (let i = 0; i < plain.rgba.length; i += 4) {
      if (
        Math.abs(plain.rgba[i] - withOverlay.rgba[i]) +
          Math.abs(plain.rgba[i + 1] - withOverlay.rgba[i + 1]) +
          Math.abs(plain.rgba[i + 2] - withOverlay.rgba[i + 2]) >
        12
      ) {
        diff++;
      }
    }
    assert(diff > 200, `canvas overlay pixels drawn (${diff})`);
    return `${diff} overlay pixels drawn on 640×360 capture`;
  },

  "zoom: in the level the engine's canvas takes every touch, pinches are cancelled, the page is at scale 1": async () => {
    needsGame();
    const root = document.documentElement;
    const canvas = view();
    assert(root.hasAttribute("data-engine-input"), "the engine doesn't own the screen");
    for (const el of [root, document.body, canvas]) {
      assertEqual(getComputedStyle(el).touchAction, "none", `touch-action of ${el.id || el.tagName.toLowerCase()}`);
    }
    // The guard cancels pinches on the canvas too (zoom.js).
    for (const type of ["gesturestart", "gesturechange", "gestureend"]) {
      const event = new Event(type, { bubbles: true, cancelable: true });
      canvas.dispatchEvent(event);
      assert(event.defaultPrevented, `${type} not cancelled`);
    }
    assertEqual(visualViewport.scale, 1, "visualViewport.scale");
  },

  "the inventory: I opens it over the running level (a held W walks on, Control crouches under it), the outfit dragged to the backpack, bread eaten, the touch button opens it, trackpad slides and taps select, a two-finger tap opens the menu, tap and slide drags, Escape and the exit button close it": async () => {
    needsGame();
    const centreOf4 = ([x, y, w, h], within) => {
      // Within the list (the outfit's cell item is wider than it).
      const [lx, ly, lw, lh] = within ?? [x, y, w, h];
      return [Math.min(x + w / 2, lx + lw / 2), Math.min(y + h / 2, ly + lh / 2)];
    };
    const items = (s) => s.level.character.items;
    const item = (s, section) => items(s).find((i) => i.section === section);
    const live = (on) => untilTouch((tc) => tc.live === on, "the level's controls live");
    // The key bound to `inventory` (I, docs/behavior/inventory-screen.md
    // 1.1) opens it; the game runs on behind it.
    let s = await state();
    const clock = s.level.game_time;
    // A click in the level takes pointer lock where the browser grants it;
    // opening the screen leaves it without releasing held keys: W held
    // before I walks on (inventory-screen.md 1.3).
    const down = (code, init = {}) => document.body.dispatchEvent(new KeyboardEvent("keydown", { code, bubbles: true, cancelable: true, ...init }));
    const up = (code, init = {}) => document.body.dispatchEvent(new KeyboardEvent("keyup", { code, bubbles: true, cancelable: true, ...init }));
    // The walk goes back the way the keyboard test came, the one way known
    // clear: ahead the turn's overshoot (a frame's turn: a quarter radian
    // at the iOS Simulator's 80 ms frames) can leave a wall 0.2 m away
    // (measured there), which stops the player under the screen.
    const yaw = s.level.yaw;
    const turnedBy = (s) => (((s.level.yaw - yaw) % (2 * Math.PI)) + 2 * Math.PI) % (2 * Math.PI);
    down("ArrowRight");
    await until((s) => turnedBy(s) > 2.9, "the right arrow to turn round", 3000);
    up("ArrowRight");
    // The page asks for unadjusted movement (input.md, The level's
    // controls); each request's options are recorded.
    const root = document.documentElement;
    const requests = [];
    const real = root.requestPointerLock;
    if (real) {
      root.requestPointerLock = function (options) {
        requests.push(options);
        return real.call(this, options);
      };
    }
    // Headless Chrome grants no pointer lock: then it is stubbed (the
    // lock element, its request and exit, each exit's change event), so the
    // page's exit path runs. The stub rejects unadjusted movement as
    // unsupported, so the fallback to a plain lock is what locks.
    let stubbed = null;
    const stub = () => {
      stubbed = null;
      requests.length = 0;
      const change = () => document.dispatchEvent(new Event("pointerlockchange"));
      Object.defineProperty(document, "pointerLockElement", { get: () => stubbed, configurable: true });
      root.requestPointerLock = (options) => {
        requests.push(options);
        if (options?.unadjustedMovement) return Promise.reject(new DOMException("unsupported", "NotSupportedError"));
        stubbed = root;
        change();
        return Promise.resolve();
      };
      document.exitPointerLock = () => {
        stubbed = null;
        change();
      };
    };
    const unstub = () => {
      delete document.pointerLockElement;
      delete root.requestPointerLock;
      delete document.exitPointerLock;
    };
    clickAt([512, 600]);
    for (let i = 0; i < 25 && !document.pointerLockElement; i++) await sleep(20);
    const granted = Boolean(document.pointerLockElement);
    if (!granted) {
      stub();
      clickAt([512, 600]);
      for (let i = 0; i < 25 && !document.pointerLockElement; i++) await sleep(20);
      assertEqual(JSON.stringify(requests), '[{"unadjustedMovement":true},null]',"an unadjusted request, then a plain one");
    } else if (real) {
      assert(requests[0]?.unadjustedMovement === true, `the lock asked for unadjusted movement: ${JSON.stringify(requests)}`);
    }
    assert(document.pointerLockElement === root, "the pointer locked");
    down("KeyW");
    await until((s) => s.level.player.moving, "W to walk");
    key("KeyI");
    s = await until((s) => s.inventory, "the inventory screen");
    await live(false);
    assert(!document.pointerLockElement, "the pointer released");
    if (!granted) unstub();
    else delete root.requestPointerLock;
    await sleep(300);
    s = await state();
    assert(s.inventory && s.level.player.moving, `W walks on under the screen: ${JSON.stringify(s.level.player)}`);
    up("KeyW");
    await until((s) => !s.level.player.moving, "the player to stop");
    // Control (the crouch key; its keydown carries ctrlKey) crouches under
    // the screen: the page forwards it while the character takes keys.
    down("ControlLeft", { ctrlKey: true });
    await until((s) => s.level.player.crouch, "Control to crouch under the screen");
    up("ControlLeft");
    await until((s) => !s.level.player.crouch, "the crouch released");
    const outfitList = s.inventory.lists.find((l) => l.list === "outfit");
    const outfit = outfitList.cells[0];
    assertEqual(outfit.section, "novice_outfit", "the worn outfit's cell item");
    assertEqual(s.inventory.money, "40 RU", "money");
    assert(s.inventory.weight_line.includes("4.3"), `the weight line: ${s.inventory.weight_line}`);
    s = await until((s) => s.level.game_time > clock, "game time to run under the screen");
    // A mouse drag of the outfit onto the backpack list undresses it.
    const from = client(...centreOf4(outfit.rect, outfitList.rect));
    pointer("pointermove", from);
    pointer("pointerdown", from, { button: 0, buttons: 1 });
    pointer("pointermove", [from[0] + 6, from[1] + 6], { buttons: 1 });
    await until((s) => s.inventory?.dragging === outfit.items[0], "the drag to begin");
    const to = client(100, 600);
    pointer("pointermove", to, { buttons: 1 });
    pointer("pointerup", to, { button: 0, buttons: 0 });
    s = await until((s) => item(s, "novice_outfit")?.place === "backpack", "the outfit in the backpack");
    assert(s.inventory.lists.find((l) => l.list === "bag").cells.some((c) => c.section === "novice_outfit"), "drawn in the backpack");
    assertEqual(s.inventory.protections, [], "no protection without an outfit");
    // Bread (given through the test interface: nothing to pick up yet) is
    // eaten with a double click: satiety rises, the bread is gone.
    const bread = await volya.call("debug_give_item", { section: "bread" });
    s = await until((s) => s.inventory.lists.find((l) => l.list === "bag").cells.some((c) => c.items.includes(bread)), "the bread in the backpack");
    const satiety = s.level.character.satiety;
    const cell = s.inventory.lists.find((l) => l.list === "bag").cells.find((c) => c.items.includes(bread));
    const at = client(...centreOf4(cell.rect));
    pointer("pointermove", at);
    for (let i = 0; i < 2; i++) {
      pointer("pointerdown", at, { button: 0, buttons: 1 });
      pointer("pointerup", at, { button: 0, buttons: 0 });
    }
    s = await until((s) => !items(s).some((i) => i.id === bread), "the bread eaten");
    assert(s.level.character.satiety > satiety, `satiety ${satiety} → ${s.level.character.satiety}`);
    // Escape closes it (the screen has the key: no menu opens).
    key("Escape");
    s = await until((s) => s.phase === "level" && !s.inventory, "the screen closed");
    assert(!s.menu, "Escape opened the menu");
    await live(true);
    // On a touch device, the HUD button at the top right opens it; the
    // level's touch controls switch to the cursor's while it shows.
    const tap = { pointerType: "touch", pointerId: 60, isPrimary: true, button: 0 };
    pointer("pointerdown", client(512, 100), { ...tap, buttons: 1 });
    pointer("pointerup", client(512, 100), { ...tap, buttons: 0 });
    const tc = await untilTouch((tc) => tc.view === "level", "the touch controls show");
    const inv = tcButton(tc, "inventory").rect;
    assert(inv[0] > tc.look_area[0] && inv[1] < 100, `at the top right: ${JSON.stringify(inv)}`);
    touchCanvas("pointerdown", 61, rectCentre(inv), { isPrimary: true });
    touchCanvas("pointerup", 61, rectCentre(inv), { isPrimary: true });
    s = await until((s) => s.inventory, "the touch button to open the screen");
    // Trackpad emulation shows over it (#1359): Menu, the canvas a
    // trackpad.
    const cur = await cursorControls();
    assertEqual(cur.buttons.map((b) => b.name), ["menu"], "the cursor's buttons");
    // A slide moves the cursor onto the outfit in the backpack, a tap
    // selects it, a two-finger tap opens its menu, whose first row («одеть
    // костюм») a tap chooses.
    const bag = s.inventory.lists.find((l) => l.list === "bag");
    const suitCell = bag.cells.find((c) => c.section === "novice_outfit");
    await slideTo(centreOf4(suitCell.rect));
    await tapClick();
    s = await until((s) => s.inventory?.selected === suitCell.items[0], "Click to select the outfit");
    await tapClick("right-click");
    s = await until((s) => s.inventory?.menu, "Right-click to open the context menu");
    assertEqual(s.inventory.menu.entries, ["st_dress_outfit", "st_drop"], "the outfit's entries");
    await slideTo(centreOf({ rect: s.inventory.menu.rows[0] }));
    await tapClick();
    s = await until((s) => item(s, "novice_outfit")?.place === "slot", "the outfit worn again");
    // Tap, then touch again on the character picture and slide: the
    // outfit dragged; let go on the backpack, it is undressed.
    const worn = s.inventory.lists.find((l) => l.list === "outfit");
    await slideTo(centreOf4(worn.cells[0].rect, worn.rect));
    await sleep(300);
    await cursorButton("click", true);
    const bagNow = s.inventory.lists.find((l) => l.list === "bag");
    await slideTo(centreOf4(bagNow.rect));
    s = await until((s) => s.inventory?.dragging === worn.cells[0].items[0], "Click held to drag");
    await cursorButton("click", false);
    s = await until((s) => item(s, "novice_outfit")?.place === "backpack", "the drag to the backpack");
    s = await until((s) => s.inventory && s.inventory.dragging == null, "the drag to end");
    // Dragged back onto the character, worn again.
    const inBag = s.inventory.lists.find((l) => l.list === "bag").cells.find((c) => c.section === "novice_outfit");
    await slideTo(centreOf4(inBag.rect));
    await sleep(300);
    await cursorButton("click", true);
    await slideTo(centreOf4(worn.rect));
    await cursorButton("click", false);
    s = await until((s) => item(s, "novice_outfit")?.place === "slot", "dragged back on");
    // The exit button closes it.
    clickAt(centreOf({ rect: s.inventory.exit }));
    s = await until((s) => s.phase === "level" && !s.inventory, "the exit button to close the screen");
    assert(!s.menu, "no menu");
    await live(true);
    return `game time ran ${((s.level.game_time - clock) / 1000).toFixed(1)} s under the screen; pointer lock ${granted ? "granted" : "stubbed"}`;
  },

  "the PDA: P opens it on the tasks tab, M switches to the map and closes it, a click on a caption switches tabs, Escape closes it without the menu; on touch the PDA button opens it, a slide and a tap switch tabs, and the PDA button over it closes it": async () => {
    needsGame();
    const live = (on) => untilTouch((tc) => tc.live === on, "the level's controls live");
    // The keys bound to `active_jobs` (P) and `map` (M)
    // (docs/behavior/pda-window.md 4.1).
    key("KeyP");
    let s = await until((s) => s.pda, "P to open the PDA");
    assertEqual(s.pda.tab, 0, "the tasks tab");
    await live(false);
    s = await until((s) => s.pda?.clock, "the clock");
    assert(/^\d\d:\d\d \d\d\/\d\d\/\d{4}$/.test(s.pda.clock), `the clock: ${s.pda.clock}`);
    key("KeyM");
    s = await until((s) => s.phase === "level" && !s.pda, "M to close it");
    key("KeyP");
    s = await until((s) => s.pda, "P to open it again");
    assertEqual(s.pda.tab, 0, "P switched back to the tasks tab");
    // The page takes the mouse as the cursor once the engine says so; the
    // click comes past the double-click time of the inventory test's last
    // (a press within it is a double click, which selects no tab).
    await live(false);
    await sleep(300);
    // A click on the diary's caption switches to it (3.3).
    clickAt(centreOf({ rect: s.pda.tabs[2].rect }));
    s = await until((s) => s.pda?.tab === 2, "a click on the diary's caption");
    key("Escape");
    s = await until((s) => s.phase === "level" && !s.pda, "Escape to close it");
    assert(!s.menu, "Escape opened the menu");
    await live(true);
    // Touch: the PDA button at the top, left of Inventory.
    const tap = { pointerType: "touch", pointerId: 65, isPrimary: true, button: 0 };
    pointer("pointerdown", client(512, 100), { ...tap, buttons: 1 });
    pointer("pointerup", client(512, 100), { ...tap, buttons: 0 });
    let tc = await untilTouch((tc) => tc.view === "level", "the touch controls show");
    const inventory = tcButton(tc, "inventory").rect;
    const pdaRect = tcButton(tc, "pda").rect;
    assert(pdaRect[0] + pdaRect[2] < inventory[0] && pdaRect[1] < 100, `left of Inventory at the top: ${JSON.stringify(pdaRect)}`);
    const pressPda = async () => {
      const at = rectCentre(tcButton(await touchControlsState(), "pda").rect);
      touchCanvas("pointerdown", 66, at, { isPrimary: true });
      touchCanvas("pointerup", 66, at, { isPrimary: true });
    };
    await pressPda();
    s = await until((s) => s.pda, "the PDA button to open it");
    assertEqual(s.pda.tab, 0, "the tasks tab, as P");
    tc = await untilTouch((tc) => tc.pda_open && tc.view === "cursor", "the PDA button over the window");
    // With trackpad emulation (#1359).
    assertEqual(tc.buttons.map((b) => b.name).sort(), ["menu", "pda"], "the PDA button and Menu");
    // A slide onto the contacts' caption, a tap switches to it.
    await slideTo(centreOf({ rect: s.pda.tabs[3].rect }));
    await tapClick();
    s = await until((s) => s.pda?.tab === 3, "Click to switch to the contacts");
    await pressPda();
    s = await until((s) => s.phase === "level" && !s.pda, "the PDA button to close it");
    tc = await untilTouch((tc) => tc.live && !tc.pda_open, "the level's controls again");
    return "";
  },

  "the PDA map: M opens it, flying to the player's marks; the wheel forward zooms out; on touch a slide and taps on zoom in zoom back in, and two fingers sliding down zoom out, up in; a pinch magnifies the picture, not the map": async () => {
    needsGame();
    key("KeyM");
    let s = await until((s) => s.pda?.tab === 1 && s.pda.map?.shown, "M to open the map");
    // docs/behavior/pda-map.md 3: the first showing flies to the player.
    s = await until((s) => s.pda?.map && !s.pda.map.moving, "the flight to the player", 15000);
    const map = s.pda.map;
    assert(Math.abs(map.scale - 6) < 1e-3, `at the largest zoom: ${map.scale}`);
    assertEqual(map.marks.length, 2, "the player's two marks");
    // The mouse: the wheel forward (up) zooms out by 2/3 (5.5).
    await untilTouch((tc) => !tc.live, "level controls off");
    await sleep(300);
    pointer("pointermove", client(480, 334));
    await sleep(100);
    view().dispatchEvent(new WheelEvent("wheel", { deltaY: -1, deltaMode: 1, bubbles: true, cancelable: true }));
    s = await until((s) => Math.abs(s.pda.map.zoom - 4) < 1e-3, "the wheel forward to zoom out");
    // Touch: a slide and a tap select the map toolbar's `zoom_in_btn` (`tools[2]`), then Click on the map zooms in (pda-map.md 5.4).
    await slideTo(centreOf({ rect: s.pda.map.tools[2] }));
    await tapClick();
    s = await until((s) => s.pda.map.tool === 2, "zoom_in_btn to toggle on");
    await slideTo(centreOf({ rect: s.pda.map.main }));
    await tapClick();
    s = await until((s) => s.pda.map.zoom > 5.9, "Click with zoom_in_btn to zoom in");
    // Two fingers sliding are the wheel (#1359), naturally: down a step is
    // wheel up, zooming out (pda-map.md 5.5); up zooms back in.
    s = await until((s) => !s.pda.map.moving, "the zoom to settle");
    await twoFingerSlide(60);
    s = await until((s) => Math.abs(s.pda.map.zoom - 4) < 1e-3, "two fingers down to zoom out");
    s = await until((s) => !s.pda.map.moving, "the zoom to settle");
    await twoFingerSlide(-60);
    s = await until((s) => s.pda.map.zoom > 5.9, "two fingers up to zoom in");
    // A pinch magnifies the whole picture about the cursor (#1360), never
    // the map: the map's zoom stays on the wheel and its tools (#803).
    s = await until((s) => !s.pda.map.moving, "the zoom to settle");
    const mapZoom = s.pda.map.zoom;
    const plain = gpu.state === "ready" && (await volya.call("debug_capture", { width: 320, height: 180, overlay: true }));
    await pinch(2);
    await untilTouch((tc) => Math.abs(tc.zoom - 2) < 1e-3, "the pinch to magnify twice");
    s = await state();
    assertEqual(s.pda.map.zoom, mapZoom, "the map's zoom kept");
    let differ = 0;
    if (plain) {
      const zoomed = await volya.call("debug_capture", { width: 320, height: 180, overlay: true });
      for (let i = 0; i < plain.rgba.length; i += 4) {
        const d = [0, 1, 2].reduce((n, c) => n + Math.abs(plain.rgba[i + c] - zoomed.rgba[i + c]), 0);
        if (d > 24) differ++;
      }
      assert(differ > plain.rgba.length / 4 / 10, `the picture magnified (${differ} pixels changed)`);
    }
    await pinch(0.25);
    await untilTouch((tc) => tc.zoom === 1, "pinching in to the picture's own size");
    assertEqual((await state()).pda.map.zoom, mapZoom, "the map's zoom still kept");
    await pinch(1.5);
    await untilTouch((tc) => tc.zoom > 1.4, "magnified again");
    key("Escape");
    s = await until((s) => s.phase === "level" && !s.pda, "Escape to close it");
    await untilTouch((tc) => tc.live && tc.zoom === 1, "level controls back, unmagnified");
    return "";
  },

  "touch: Torch and Night vision give the torch's commands as L and N do; Night vision shows only with an outfit that has it": async () => {
    needsGame();
    // A touch anywhere shows the controls (a touch device).
    const tap = { pointerType: "touch", pointerId: 70, isPrimary: true, button: 0 };
    pointer("pointerdown", client(512, 100), { ...tap, buttons: 1 });
    pointer("pointerup", client(512, 100), { ...tap, buttons: 0 });
    await untilTouch((tc) => tc.view === "level", "the touch controls show");
    const press = async (name) => {
      const b = tcButton(await touchControlsState(), name);
      assert(b, `no ${name} button`);
      const at = rectCentre(b.rect);
      touchCanvas("pointerdown", 71, at, { isPrimary: true });
      touchCanvas("pointerup", 71, at, { isPrimary: true });
    };
    const shown = (name, pressed, what) =>
      untilTouch((tc) => {
        const b = tcButton(tc, name);
        return Boolean(b) && b.pressed === pressed;
      }, `${what} shown ${pressed ? "on" : "off"}`);
    // The torch attached and off: Torch shows, off; no outfit with night
    // vision is worn, so Night vision is hidden.
    let s = await state();
    assert(s.level.torch.attached && !s.level.torch.on, "the torch attached and off");
    const tc0 = await shown("torch", false, "Torch");
    assert(!tcButton(tc0, "night_vision"), "Night vision hidden without an outfit that has it");
    const active = s.level.lights.active;
    await press("torch");
    s = await until((s) => s.level.torch.on, "Torch to switch the torch on");
    assert(s.level.torch.main_active && s.level.torch.glow_on, "its main light and glow");
    assertEqual(s.level.lights.active, active + 1, "one more active light record");
    await shown("torch", true, "Torch");
    await press("torch");
    await until((s) => !s.level.torch.on && s.level.lights.active === active, "Torch to switch it off");
    await shown("torch", false, "Torch");
    // An outfit with night vision worn: Night vision shows and switches its
    // effect on and off (torch.md 15.2).
    const outfit = await volya.call("debug_nightvision_outfit", { wear: true });
    await shown("night_vision", false, "Night vision");
    await press("night_vision");
    s = await until((s) => s.level.torch.night_vision_effect, "Night vision to start the effect");
    assert(s.level.torch.night_vision_requested, "requested");
    await shown("night_vision", true, "Night vision");
    await press("night_vision");
    s = await until((s) => !s.level.torch.night_vision_effect, "Night vision to stop it");
    assert(!s.level.torch.night_vision_requested && !s.level.torch.on, "not requested, the torch still off");
    await shown("night_vision", false, "Night vision");
    // The outfit gone: hidden again.
    await volya.call("debug_nightvision_outfit", { wear: false });
    await untilTouch((tc) => !tcButton(tc, "night_vision"), "Night vision hidden once the outfit is gone");
    return `outfit ${outfit}`;
  },

  "touch: a slow look drag across the look half turns about 180°, quicker drags up to twice as far (the look curve, #747)": async () => {
    needsGame();
    await until((s) => s.phase === "level" && !s.menu && !s.intro, "the level's controls");
    if (coarse() && innerHeight > innerWidth) {
      assert(turned(view()), "the game turned");
      assert(render[0] > render[1], `drawn landscape: ${render}`);
    }
    const tap = { pointerType: "touch", pointerId: 30, isPrimary: true, button: 0 };
    pointer("pointerdown", client(512, 100), { ...tap, buttons: 1 });
    pointer("pointerup", client(512, 100), { ...tap, buttons: 0 });
    const tc = await untilTouch((tc) => tc.view === "level" && tc.look_area !== null, "the touch controls show");
    const [lx, ly] = rectCentre(tc.look_area);
    // The screen's width in the game's own (landscape) layout: the phone's
    // long side, upright (turned) or not.
    const width = view().clientWidth;
    const touchOn = (type, at) => touchCanvas(type, 81, at, { isPrimary: true });
    const settled = async () => {
      let last = (await state()).level.yaw;
      for (let i = 0; i < 100; i++) {
        await sleep(50);
        const yaw = (await state()).level.yaw;
        if (yaw === last) return yaw;
        last = yaw;
      }
      assert(false, "the view to stop turning");
    };
    // One swipe of `length` px at `speed` CSS px/s, its moves placed by the
    // clock (about every 8 ms) so jitter changes their count, not the speed;
    // the degrees it turned and the speed it took.
    const sweep = async (length, speed, dir) => {
      const before = await settled();
      touchOn("pointerdown", [lx, ly]);
      const t0 = performance.now();
      let x = 0;
      while (x < length) {
        await sleep(8);
        x = Math.min(length, ((performance.now() - t0) / 1000) * speed);
        touchOn("pointermove", [lx + dir * x, ly]);
      }
      const took = (performance.now() - t0) / 1000;
      touchOn("pointerup", [lx + dir * length, ly]);
      const turned = Math.abs((await settled()) - before) * (180 / Math.PI);
      return { turned, speed: length / took };
    };
    // The look area: the right half.
    const half = tc.look_area[2];
    const runs = {};
    for (const [what, length, speed] of [
      ["slow", width, 250],
      ["steady", width, 1000],
      ["quick", width, width / 0.2],
      ["half slow", half, 250],
      ["half quick", half, half / 0.15],
    ]) {
      // Right, then back left alike, so the next tests find the view as it was.
      runs[what] = await sweep(length, speed, 1);
      await sweep(length, speed, -1);
    }
    const report = `${width} px wide, look half ${Math.round(half)}: ${Object.entries(runs)
      .map(([what, r]) => `${what} (${Math.round(r.speed)} px/s) ${r.turned.toFixed(0)}°`)
      .join(", ")}`;
    // At the default mouse_sens 0.12 (0.1375° a count): slow turns the base
    // 3.25 counts a pixel, so a slow drag across the look half about 180°; a
    // quick flick across it at least as far; nothing past the 6.5 cap.
    const degree = 0.1375;
    const perPixel = runs.slow.turned / width;
    assert(Math.abs(perPixel - 3.25 * degree) < 0.01, `slow: ${perPixel.toFixed(4)}° a pixel; ${report}`);
    const halfSlow = runs["half slow"].turned;
    assert(halfSlow >= 150 && halfSlow <= 200, `the slow half drag: ${report}`);
    assert(runs["half quick"].turned >= halfSlow, `the half flick: ${report}`);
    assert(runs.quick.turned <= 6.5 * degree * width + 1, `the quick swipe within the cap: ${report}`);
    return report;
  },

  "touch: the stick walks and its sprint lock sprints, drags look (from Jump too), Crouch and its swipe down, Menu opens the menu, where a slide and a tap return to the game, and Menu does": async () => {
    needsGame();
    // A touch anywhere shows them (a touch device).
    const tap = { pointerType: "touch", pointerId: 30, isPrimary: true, button: 0 };
    pointer("pointerdown", client(512, 100), { ...tap, buttons: 1 });
    pointer("pointerup", client(512, 100), { ...tap, buttons: 0 });
    let tc = await untilTouch((tc) => tc.view === "level", "the touch controls show");
    const touchOn = (type, id, at) => touchCanvas(type, id, at, { isPrimary: id === 31 });
    const start = (await state()).level;
    // The stick pulled fully down runs back the way the inventory test's
    // walk came (clear for its whole run), held until the player has gone
    // half a metre from where this test started, however long the frames
    // take; a second finger then drags right to look.
    const [mx, my] = rectCentre(tc.move_area);
    const from = (s) => Math.hypot(s.level.player.position[0] - start.player.position[0], s.level.player.position[2] - start.player.position[2]);
    touchOn("pointerdown", 31, [mx, my]);
    touchOn("pointermove", 31, [mx, my + 80]);
    let s = await until((s) => s.level.player.moving && s.level.player.running, "the stick to run");
    s = await until((s) => from(s) > 0.5, "the stick to run half a metre", 4000);
    touchOn("pointerup", 31, [mx, my + 80]);
    s = await until((s) => !s.level.player.moving, "the player to stop");
    const p = s.level.player;
    const moved = from(s);
    assert(moved > 0.5, `moved ${moved.toFixed(2)} m: ${JSON.stringify(p)}`);
    const [lx, ly] = rectCentre(tc.look_area);
    touchOn("pointerdown", 32, [lx, ly]);
    touchOn("pointermove", 32, [lx + 100, ly + 20]);
    touchOn("pointerup", 32, [lx + 100, ly + 20]);
    // 100 px at mouse_sens 0.12: 0.24 rad right or more (the look curve),
    // a little down.
    s = await until((s) => s.level.yaw > start.yaw + 0.2, "the drag to turn right");
    assert(s.level.pitch > start.pitch, "the drag looks down");
    const turned = s.level.yaw - start.yaw;
    // The sprint lock: the stick pushed forward past its rim (1.5 radii)
    // sprints; let go on the lock target (2.1 radii up) it keeps sprinting
    // with nobody on it; a touch on the stick ends it.
    touchOn("pointerdown", 36, [mx, my]);
    touchOn("pointermove", 36, [mx, my - 84]);
    await until((s) => s.level.player.sprint_requested, "past the rim to request the sprint");
    assert((await touchControlsState()).stick?.past, "the lock target shown past the rim");
    touchOn("pointermove", 36, [mx, my - 118]);
    touchOn("pointerup", 36, [mx, my - 118]);
    s = await until((s) => s.level.player.sprint_locked && s.level.player.sprint, "the lock to sprint hands-free");
    const sprintAt = s.level.player.position;
    await sleep(150);
    s = await state();
    assert(s.level.player.sprint_locked, `the lock held: ${JSON.stringify(s.level.player)}`);
    await untilTouch((tc) => Boolean(tc.stick?.locked), "the stick shown locked");
    touchOn("pointerdown", 37, [mx, my]);
    touchOn("pointerup", 37, [mx, my]);
    s = await until((s) => !s.level.player.sprint_locked && !s.level.player.sprint_requested, "a touch to end the lock");
    s = await until((s) => !s.level.player.moving, "the player to stop after the lock");
    const sprinted = Math.hypot(s.level.player.position[0] - sprintAt[0], s.level.player.position[2] - sprintAt[2]);
    await untilTouch((tc) => !tc.stick?.locked, "the stick shown unlocked");
    // Thumbs landing high: the target is drawn closer (1.95 radii, its
    // drop area just below the safe area's top edge), or at the very top
    // turned aside; either way on the screen, and the engine locks where
    // it is drawn.
    const top = tcButton(tc, "menu").rect[1];
    let id = 50;
    for (const [y, what] of [
      [top + 142, "closer"],
      [top + 4, "aside"],
    ]) {
      touchOn("pointerdown", ++id, [mx, y]);
      const targetRect = (await touchControlsState()).stick.target_rect;
      assert(targetRect[1] >= top - 1 && targetRect[0] >= 0, `the ${what} lock target on the screen: ${JSON.stringify(targetRect)}`);
      const [tx, ty] = rectCentre(targetRect);
      const d = Math.hypot(tx - mx, ty - y);
      touchOn("pointermove", id, [mx + ((tx - mx) / d) * 84, y + ((ty - y) / d) * 84]);
      await until((s) => s.level.player.sprint_requested, `past the rim toward the ${what} target`);
      touchOn("pointermove", id, [tx, ty]);
      touchOn("pointerup", id, [tx, ty]);
      await until((s) => s.level.player.sprint_locked && s.level.player.sprint, `the ${what} target to lock`);
      touchOn("pointerdown", ++id, [mx, my]);
      touchOn("pointerup", id, [mx, my]);
      await until((s) => !s.level.player.sprint_locked && !s.level.player.moving, "a touch to end the lock and stop");
    }
    // A cancelled touch on the target neither locks nor keeps sprinting.
    touchOn("pointerdown", ++id, [mx, my]);
    touchOn("pointermove", id, [mx, my - 84]);
    await until((s) => s.level.player.sprint_requested, "past the rim to request the sprint again");
    touchOn("pointermove", id, [mx, my - 118]);
    touchOn("pointercancel", id, [mx, my - 118]);
    s = await until((s) => !s.level.player.sprint_requested && !s.level.player.moving, "the cancel to end the sprint");
    assert(!s.level.player.sprint_locked && !(await touchControlsState()).stick?.locked, "a cancelled touch locked");

    // A drag begun on Jump jumps and turns too.
    tc = await touchControlsState();
    const [jx, jy] = rectCentre(tcButton(tc, "jump").rect);
    // A jump needs the player standing on the ground, not landing: wait for
    // that, then press; a press the movement layer didn't take (a frame
    // still landing, a take-off refused on a steep contact where the
    // sprints left the player) is let go and tried again, the release and
    // the new press often in one frame on a loaded machine (#852).
    await until((s) => !s.level.player.airborne && !s.level.player.landing && !s.level.player.moving, "a state to jump from", 3000);
    const yaw = (await state()).level.yaw;
    let jumped = false;
    const seen = [];
    for (let attempt = 0, id = 380; attempt < 3 && !jumped; attempt++, id++) {
      touchOn("pointerdown", id, [jx, jy]);
      touchOn("pointermove", id, [jx - 20, jy]);
      touchOn("pointermove", id, [jx - 100, jy]);
      // What the attempt saw: the jump flag (a take-off refused still
      // sets it), the button held, the latest actions.
      const look = { jump: false };
      jumped = await until(
        (s) => {
          look.jump ||= s.level.player.jump;
          return s.level.player.airborne;
        },
        "Jump to jump",
        1500,
      ).then(
        () => true,
        () => false,
      );
      const i = await volya.call("input_state");
      look.held = i.held.includes("touch_jump");
      look.recent = i.recent.slice(-4).map((a) => `${a.action} ${a.control ?? ""}`);
      seen.push(look);
      touchOn("pointerup", id, [jx - 100, jy]);
    }
    if (!jumped) {
      const { held } = await volya.call("input_state");
      const s = await state();
      const p = s.level.player;
      assert(false, `Jump to jump: held ${held}; ${JSON.stringify({ airborne: p.airborne, landing: p.landing, moving: p.moving, crouch: p.crouch, posture: p.posture, jump: p.jump, falling: p.falling, climbing: p.climbing, velocity: p.velocity, position: p.position, menu: Boolean(s.menu), seen })}; jump at ${[jx, jy]}`);
    }
    s = await until((s) => s.level.yaw < yaw - 0.15, "the drag from Jump to turn left");
    s = await until((s) => !s.level.player.airborne, "the jump to land", 3000);
    // Crouch toggles: the engine reports it back to the button.
    const [cx, cy] = rectCentre(tcButton(tc, "crouch").rect);
    touchOn("pointerdown", 33, [cx, cy]);
    touchOn("pointerup", 33, [cx, cy]);
    await until((s) => s.level.player.crouch, "Crouch to crouch");
    await untilTouch((tc) => tcButton(tc, "crouch")?.pressed === true, "Crouch shown on");
    // Crouch swiped down: the low crouch, shown on the button.
    touchOn("pointerdown", 39, [cx, cy]);
    touchOn("pointermove", 39, [cx, cy + 30]);
    touchOn("pointerup", 39, [cx, cy + 30]);
    await until((s) => s.level.player.posture === 2 && s.level.player.crouch_toggled, "the swipe to crouch low");
    await untilTouch((tc) => {
      const c = tcButton(tc, "crouch");
      return Boolean(c?.pressed && c.low);
    }, "low crouch shown");
    // Crouch while crouched waits for its gesture: nothing on the press,
    // a swipe down stays crouched, a tap stands up on release.
    touchOn("pointerdown", 42, [cx, cy]);
    await sleep(100);
    assert(!(await volya.call("input_state")).held.includes("touch_crouch"), "no press while crouched");
    touchOn("pointermove", 42, [cx, cy + 30]);
    touchOn("pointerup", 42, [cx, cy + 30]);
    await sleep(150);
    s = await state();
    assert(s.level.player.crouch_toggled && s.level.player.posture === 2, `still low: ${JSON.stringify(s.level.player)}`);
    touchOn("pointerdown", 44, [cx, cy]);
    touchOn("pointercancel", 44, [cx, cy]);
    await sleep(150);
    assert((await state()).level.player.crouch_toggled, "a cancelled touch on Crouch is no tap");
    touchOn("pointerdown", 43, [cx, cy]);
    await sleep(100);
    assert((await state()).level.player.crouch_toggled, "a tap waits for its release");
    touchOn("pointerup", 43, [cx, cy]);
    await until((s) => !s.level.player.crouch_toggled, "a tap while crouched to stand up");
    await untilTouch((tc) => tcButton(tc, "crouch")?.pressed === false, "Crouch shown off");
    // Jump held down while Menu is pressed: when the controls hide in the
    // menu, nothing stays held.
    touchOn("pointerdown", 35, [jx, jy]);
    await sleep(100);
    assert((await volya.call("input_state")).held.includes("touch_jump"), "Jump held");
    const menuAt = rectCentre(tcButton(tc, "menu").rect);
    touchOn("pointerdown", 34, menuAt);
    touchOn("pointerup", 34, menuAt);
    const opened = await until((s) => inGame(s), "the in-game menu");
    assertEqual(inGame(opened).list, "menu_main_single", "list");
    await untilTouch((tc) => tc.view === "cursor", "the cursor's controls in the menu");
    await sleep(100);
    const held = (await volya.call("input_state")).held;
    assert(!held.some((h) => h.startsWith("touch_")), `held after the level's controls went: ${held}`);
    // A slide (#1359): "Возврат к игре" under the cursor, selected and
    // under the glass once the bar rests; Click activates it; the level's
    // controls show again.
    await slideTo(centreOfRow(0));
    await until((s) => inGame(s)?.selected === 0 && !inGame(s).moving, "item 0 at rest", 3000);
    await tapClick();
    await until((s) => s.phase === "level" && !s.menu, "back in the game");
    await untilTouch((tc) => tc.view === "level", "the level's controls again");
    // Menu again; on the menu Menu is back (the gamepad's east): the game
    // again.
    touchOn("pointerdown", 36, menuAt);
    touchOn("pointerup", 36, menuAt);
    await until((s) => inGame(s), "the in-game menu again");
    await untilTouch((tc) => tc.view === "cursor", "the cursor's controls again");
    touchOn("pointerdown", 37, menuAt);
    touchOn("pointerup", 37, menuAt);
    await until((s) => s.phase === "level" && !s.menu, "Menu on the menu to return to the game");
    await quitToTitle();
    return `moved ${moved.toFixed(2)} m, turned ${turned.toFixed(2)} rad, sprint-locked ${sprinted.toFixed(2)} m`;
  },

  "touch and gamepad: Use shows while the trader or his door is under the crosshair; a tap and west start a talk with him, Menu and east end it; on the door they play the servomotor and leave it locked": async () => {
    needsGame();
    if ((await state()).phase === "menu") await enterLevel();
    let s = await until((s) => s.phase === "level" && !s.menu && !s.intro, "the level's controls");
    // A touch anywhere shows the controls (a touch device).
    const t = { pointerType: "touch", pointerId: nextTouch(), isPrimary: true, button: 0 };
    pointer("pointerdown", client(512, 100), { ...t, buttons: 1 });
    pointer("pointerup", client(512, 100), { ...t, buttons: 0 });
    await untilTouch((tc) => tc.view === "level", "the touch controls show");
    const tap = async (name) => {
      const b = tcButton(await touchControlsState(), name);
      assert(b, `no ${name} button`);
      const at = rectCentre(b.rect);
      const id = nextTouch();
      touchCanvas("pointerdown", id, at, { isPrimary: true });
      touchCanvas("pointerup", id, at, { isPrimary: true });
    };
    // The trader's body is a little over 2 m from the start (use-action.md
    // 2.1, 2.2: the crosshair meets his bones' shapes within take_dist):
    // the arrows nudge the view to him, a few steps forward bring him
    // within reach.
    const nudge = async (code) => {
      document.body.dispatchEvent(new KeyboardEvent("keydown", { code, bubbles: true, cancelable: true }));
      await sleep(15);
      document.body.dispatchEvent(new KeyboardEvent("keyup", { code, bubbles: true, cancelable: true }));
      await sleep(60);
      return state();
    };
    const aim = async (yaw, pitch) => {
      for (let i = 0; i < 200 && Math.abs(s.level.yaw - yaw) > 0.01; i++) s = await nudge(s.level.yaw > yaw ? "ArrowLeft" : "ArrowRight");
      for (let i = 0; i < 200 && Math.abs(s.level.pitch - pitch) > 0.01; i++) s = await nudge(s.level.pitch < pitch ? "ArrowDown" : "ArrowUp");
      return s;
    };
    const startView = { yaw: s.level.yaw, pitch: s.level.pitch };
    const steps = [];
    s = await aim(startView.yaw - 0.045, startView.pitch + 0.15);
    for (let i = 0; i < 30 && s.level.talk.picked === null; i++) {
      s = await nudge("KeyW");
      steps.push(s.level.player.position.map((v) => +v.toFixed(3)));
    }
    const traderView = { yaw: s.level.yaw, pitch: s.level.pitch };
    // His intro moves his body under the line and off it: a while for it.
    for (let t = performance.now(); s.level.talk.picked === null && performance.now() < t + 10000; ) {
      await sleep(30);
      s = await state();
    }
    // The trader under the crosshair: Use shows (docs/behavior/talk.md
    // 2.1); a tap starts a talk, the controls turn to the cursor's, and
    // their Menu (the key bound to `quit`) ends it (talk-window-input.md
    // 3.2).
    assert(s.level.talk.picked !== null, `the trader picked: ${JSON.stringify(s.level.talk)} at ${JSON.stringify(traderView)} from ${JSON.stringify(startView)}, steps ${JSON.stringify(steps)}`);
    await untilTouch((tc) => Boolean(tcButton(tc, "use")), "Use shown for the trader");
    // His talk is off until his scheme reaches mob_trader@new_start_intro3
    // (esc_trader.ltx, trader-and-crows-scope.md 1.1), about 30 s after his
    // logic starts (measured 35 s after this loop began, #1171). His
    // binder's hint text (hud-pickup-hint.md 1.4) is "" with his talk off,
    // a line with no visible text, and character_use with it on, the
    // HUD's line showing it (4.1) while his moving body is under the
    // crosshair (#1181).
    assert(["", "character_use"].includes(s.level.player.hint), `the trader's hint: ${JSON.stringify(s.level.player.hint)}`);
    s = await until((s) => s.level.player.hint === "character_use" && s.hint_line, "the hint line for the trader", 90000);
    assert(/^Говорить \(.+\)$/.test(s.hint_line), `the hint line: ${JSON.stringify(s.hint_line)}`);
    // Use, while his body is under the crosshair, until his talk opens.
    const deadline = performance.now() + 90000;
    for (;;) {
      await until((s) => s.level.talk.picked !== null, "the trader under the crosshair to use", 10000);
      await untilTouch((tc) => Boolean(tcButton(tc, "use")), "Use button shown");
      await tap("use");
      try {
        await until((s) => s.talk, "the touch Use to start a talk", 1500);
        break;
      } catch (e) {
        if (performance.now() > deadline) throw e;
      }
    }
    await untilTouch((tc) => tc.view === "cursor", "the cursor's controls over the talk screen");
    await tap("menu");
    s = await until((s) => !s.talk, "Menu to end the talk");
    assert(!s.menu, "Menu opened no menu");
    // The gamepad: west (button 2) starts it, east (1) and Menu (9) end it.
    {
      const pad = { index: 0, mapping: "standard", axes: [0, 0, 0, 0], buttons: Array.from({ length: 17 }, () => ({ pressed: false, value: 0 })) };
      const getGamepads = navigator.getGamepads;
      navigator.getGamepads = () => [pad];
      const press = async (i) => {
        pad.buttons[i] = { pressed: true, value: 1 };
        await sleep(100);
        pad.buttons[i] = { pressed: false, value: 0 };
      };
      try {
        for (const close of [1, 9]) {
          await until((s) => s.level.talk.talking.length === 0, "the trader's side to end");
          await press(2);
          await until((s) => s.talk, "west to start a talk");
          await press(close);
          s = await until((s) => !s.talk, `button ${close} to end the talk`);
          assert(!s.menu, `button ${close} opened no menu`);
        }
      } finally {
        navigator.getGamepads = getGamepads;
      }
    }
    // The door is behind (a half turn with the right arrow).
    const down = (code) => document.body.dispatchEvent(new KeyboardEvent("keydown", { code, bubbles: true, cancelable: true }));
    const up = (code) => document.body.dispatchEvent(new KeyboardEvent("keyup", { code, bubbles: true, cancelable: true }));
    const yaw = s.level.yaw;
    down("ArrowRight");
    await until((s) => s.level.yaw > yaw + Math.PI - 0.08, "the right arrow to turn round", 3000);
    up("ArrowRight");
    await until((s) => s.level.player.hint === "tip_door_locked", "the door-locked hint");
    await untilTouch((tc) => Boolean(tcButton(tc, "use")), "Use shown");
    await doorSound(false);
    await tap("use");
    // 2.5: the use plays the servomotor and leaves the door locked.
    await doorSound();
    s = await state();
    assertEqual([s.level.doors.find((d) => d.name === "trader_door").tip, s.level.player.hint], ["tip_door_locked", "tip_door_locked"], "the door after the touch Use");
    await doorSound(false);
    // The gamepad's west (button 2 of the standard mapping).
    const pad = { index: 0, mapping: "standard", axes: [0, 0, 0, 0], buttons: Array.from({ length: 17 }, () => ({ pressed: false, value: 0 })) };
    const getGamepads = navigator.getGamepads;
    navigator.getGamepads = () => [pad];
    try {
      pad.buttons[2] = { pressed: true, value: 1 };
      await sleep(100);
      pad.buttons[2] = { pressed: false, value: 0 };
      await doorSound();
      s = await state();
    } finally {
      navigator.getGamepads = getGamepads;
    }
    assertEqual([s.level.doors.find((d) => d.name === "trader_door").tip, s.level.player.hint], ["tip_door_locked", "tip_door_locked"], "the door after west");
    // A quarter turn back, nothing has a hint and no character is under
    // the crosshair: Use hides.
    const back = s.level.yaw;
    down("ArrowLeft");
    await until((s) => s.level.yaw < back - Math.PI / 2 + 0.08, "the left arrow to turn a quarter back", 3000);
    up("ArrowLeft");
    await until((s) => !s.level.player.hint && s.level.talk.picked === null, "nothing to use turned away");
    await untilTouch((tc) => !tcButton(tc, "use"), "Use hidden once nothing is under the crosshair");
    // Turned back to the trader, him again.
    const quarter = (await state()).level.yaw;
    down("ArrowLeft");
    await until((s) => s.level.yaw < quarter - Math.PI / 2 + 0.08, "the left arrow to turn back", 3000);
    up("ArrowLeft");
    s = await state();
    s = await aim(traderView.yaw, traderView.pitch);
    // His pose since the talk may leave the view's line beside his body: a
    // few steps toward him.
    for (let i = 0; i < 30 && s.level.talk.picked === null; i++) s = await nudge("KeyW");
    await until((s) => s.level.talk.picked !== null, "the trader under the crosshair again");
    return "";
  },

  "a gamepad: the left stick runs, R3 switches the torch, B crouches; where the game shows its cursor the gamepad is a mouse: View opens and closes the PDA, the stick moves the cursor to a PDA caption and A presses it, the shoulders zoom the map as the wheel, A held drags an inventory item, Menu opens the menu and A presses a menu item; B and Menu close screens": async () => {
    needsGame();
    // A New Game's level after the touch test's quit to the title menu.
    if ((await state()).phase === "menu") await enterLevel();
    await until((s) => s.phase === "level" && !s.menu && !s.intro, "the level's controls");
    // A gamepad (the Gamepad API, faked): the left stick pushed up runs.
    const start = (await state()).level.player;
    const pad = { index: 0, mapping: "standard", axes: [0, -1, 0, 0], buttons: Array.from({ length: 17 }, () => ({ pressed: false, value: 0 })) };
    const getGamepads = navigator.getGamepads;
    navigator.getGamepads = () => [pad];
    const hold = (i, pressed) => (pad.buttons[i] = { pressed, value: pressed ? 1 : 0 });
    const tap = async (i) => {
      hold(i, true);
      await sleep(100);
      hold(i, false);
      await sleep(100);
    };
    // The virtual cursor (#835): the left stick steers the game's cursor,
    // read back by `cursor`, to UI point `to`, easing off near it.
    const stickTo = async (cursor, to, what) => {
      for (let i = 0; i < 400; i++) {
        const [x, y] = cursor(await state());
        const [dx, dy] = [to[0] - x, to[1] - y];
        const d = Math.hypot(dx, dy);
        if (d < 6) {
          pad.axes[0] = pad.axes[1] = 0;
          await sleep(100);
          return;
        }
        const tilt = d > 100 ? 0.75 : d > 30 ? 0.5 : 0.4;
        pad.axes[0] = (dx / d) * tilt;
        pad.axes[1] = (dy / d) * tilt;
        await sleep(30);
      }
      pad.axes[0] = pad.axes[1] = 0;
      throw new Error(`the stick to bring the cursor to ${what}: at ${cursor(await state())}`);
    };
    const centre4 = ([x, y, w, h], within) => {
      const [lx, ly, lw, lh] = within ?? [x, y, w, h];
      return [Math.min(x + w / 2, lx + lw / 2), Math.min(y + h / 2, ly + lh / 2)];
    };
    try {
      await until((s) => s.level.player.moving && s.level.player.running, "the left stick to run");
      await sleep(250);
      pad.axes[1] = 0;
      const stopped = await until((s) => !s.level.player.moving, "the player to stop");
      const p = stopped.level.player;
      const moved = Math.hypot(p.position[0] - start.position[0], p.position[2] - start.position[2]);
      assert(moved > 0.1, `the gamepad moved ${moved.toFixed(2)} m`);
      // B (east, 1) toggles crouch in the level without opening the menu (#1287).
      await tap(1);
      let s = await until((s) => s.level.player.crouch && s.level.player.crouch_toggled, "B to crouch in the level");
      assert(!s.menu, "B did not open the menu");
      await tap(1);
      await until((s) => !s.level.player.crouch_toggled && !s.level.player.crouch, "B to stand up again");
      // R3 (11) switches the torch on and off; LB + R3 (4 + 11) is night
      // vision only and leaves the torch alone (#1287).
      for (const on of [true, false]) {
        hold(11, true);
        await until((s) => s.level.torch.on === on, `R3 to switch the torch ${on ? "on" : "off"}`);
        hold(11, false);
        await sleep(100);
      }
      hold(4, true);
      await sleep(80);
      await tap(11);
      hold(4, false);
      await sleep(100);
      assertEqual((await state()).level.torch.on, false, "LB + R3 left the torch off");
      // The PDA (#1287): View (8) opens and closes it as P does; in it the
      // left stick moves the cursor, south presses, east and Menu close it
      // as Escape does.
      pointer("pointermove", client(512, 384));
      await tap(8);
      s = await until((s) => s.pda, "View to open the PDA");
      assertEqual(s.pda.tab, 0, "the tasks tab");
      await tap(8);
      s = await until((s) => s.phase === "level" && !s.pda, "View to close the PDA");
      await tap(8);
      s = await until((s) => s.pda, "View to open the PDA again");
      await stickTo((s) => s.pda.cursor, centreOf(s.pda.tabs[6]), "the last caption");
      await tap(0);
      s = await until((s) => s.pda?.tab === 6, "A to switch to the last tab");
      // The d-pad nudges the cursor.
      const before = s.pda.cursor;
      await tap(15);
      s = await until((s) => s.pda.cursor[0] > before[0], "the d-pad right to nudge the cursor");
      assert(s.pda.cursor[0] - before[0] < 10, `a small step: ${before} to ${s.pda.cursor}`);
      await tap(1);
      s = await until((s) => s.phase === "level" && !s.pda, "B to close it");
      assert(!s.menu, "B opened the menu");
      // The map (our design, #743): over it the right shoulder zooms in at
      // the cursor, the left out, as the wheel; Menu (9) closes it.
      key("KeyM");
      s = await until((s) => s.pda?.map?.shown && !s.pda.map.moving, "M to open the map", 15000);
      const [mx, my, mw, mh] = s.pda.map.main;
      await stickTo((s) => s.pda.cursor, [mx + mw / 2, my + mh / 2], "the map");
      const zoom = (await state()).pda.map.zoom;
      await tap(4);
      s = await until((s) => s.pda.map.zoom < zoom - 1e-3, "the left shoulder to zoom out");
      await tap(5);
      s = await until((s) => Math.abs(s.pda.map.zoom - zoom) < 1e-3, "the right shoulder to zoom in");
      await tap(9);
      s = await until((s) => s.phase === "level" && !s.pda, "Menu to close the map");
      assert(!s.menu, "Menu closed the map without opening the pause menu");
      // The inventory: north opens it; A held over the worn outfit drags it
      // to the backpack, and back.
      await tap(3);
      s = await until((s) => s.inventory, "Y to open the inventory");
      const place = (s) => s.level.character.items.find((i) => i.section === "novice_outfit")?.place;
      assertEqual(place(s), "slot", "the outfit worn");
      const outfitList = s.inventory.lists.find((l) => l.list === "outfit");
      await stickTo((s) => s.inventory.cursor, centre4(outfitList.cells[0].rect, outfitList.rect), "the outfit");
      hold(0, true);
      await sleep(100);
      await tap(13);
      await until((s) => s.inventory?.dragging != null, "A held and a nudge to drag the outfit");
      await stickTo((s) => s.inventory.cursor, [100, 600], "the backpack");
      hold(0, false);
      s = await until((s) => place(s) === "backpack", "the outfit dropped in the backpack");
      const bagCell = s.inventory.lists.find((l) => l.list === "bag").cells.find((c) => c.section === "novice_outfit");
      await stickTo((s) => s.inventory.cursor, centre4(bagCell.rect), "the outfit in the backpack");
      hold(0, true);
      await sleep(100);
      await tap(13);
      await until((s) => s.inventory?.dragging != null, "the drag back");
      await stickTo((s) => s.inventory.cursor, centre4(outfitList.rect), "the outfit list");
      hold(0, false);
      await until((s) => place(s) === "slot", "the outfit worn again");
      await tap(1);
      s = await until((s) => s.phase === "level" && !s.inventory, "B to close the inventory");
      assert(!s.menu, "B opened the menu");
      // Menu (9) in the level opens the menu; the stick moves the cursor to
      // the return item and A presses it.
      await tap(9);
      s = await until((s) => inGame(s) && !inGame(s).moving, "Menu to open the menu");
      const back = inGame(s).items.findIndex((i) => i.name === "btn_ret");
      assert(back >= 0, `the return item: ${inGame(s).items.map((i) => i.name)}`);
      await stickTo((s) => inGame(s).cursor, centreOfRow(back), "the return item");
      await until((s) => inGame(s)?.selected === back && !inGame(s).moving, "the return item at rest under the glass", 3000);
      await tap(0);
      await until((s) => s.phase === "level" && !s.menu, "A to return to the game");
    } finally {
      pad.axes = [0, 0, 0, 0];
      navigator.getGamepads = getGamepads;
    }
  },

  ...keptTeardown(),
};
