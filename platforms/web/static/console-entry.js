// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

// Unseen 1×1 text input for typing into the engine's console on touch screens
// (#642, #1328). The Console buttons, top-half console tap area, and 7-key
// strip above the software keyboard live in `volya-engine::touch_controls` and
// draw on `<canvas id="view">`; this module owns only the DOM `<input>` needed
// to raise the device's keyboard inside a user gesture and forward its text,
// composition, paste, Backspace, and Return events.

import { KEYS } from "./input.js";

/** Keys a software keyboard may report without a physical `KeyboardEvent.code`. */
const EDITING = {
  Backspace: "backspace",
  Enter: "enter",
  Escape: "escape",
  Tab: "tab",
  ArrowUp: "up",
  ArrowDown: "down",
  PageUp: "page_up",
  PageDown: "page_down",
};

/**
 * Creates the unseen `#console-entry` input shim. `keys` is `input.js`'s
 * `consoleKeys` (`press(name, pressed)`, `type(text)`, `paste(text)`), and
 * `onFocusChange(focused)` notifies the engine when the input gains or loses
 * focus so the canvas key strip and picture lift follow the keyboard.
 */
export function createConsoleEntry(keys, { onFocusChange = () => {} } = {}) {
  const input = document.createElement("input");
  input.id = "console-entry";
  input.type = "text";
  input.setAttribute("aria-label", "Console input");
  input.autocomplete = "off";
  input.setAttribute("autocapitalize", "off");
  input.setAttribute("autocorrect", "off");
  input.spellcheck = false;
  input.enterKeyHint = "go";

  let open = false;
  let focused = false;
  let pendingFocus = false;

  input.addEventListener("focus", () => {
    focused = true;
    onFocusChange(true);
  });
  input.addEventListener("blur", () => {
    focused = false;
    onFocusChange(false);
  });

  let composing = false;
  input.addEventListener("compositionstart", () => {
    composing = true;
  });
  input.addEventListener("compositionend", (event) => {
    composing = false;
    if (event.data) keys.type(event.data);
    input.value = "";
  });
  const tap = (name) => {
    keys.press(name, true);
    keys.press(name, false);
  };
  input.addEventListener("input", (event) => {
    const type = event.inputType ?? "";
    if (composing || event.isComposing || type === "insertCompositionText" || type === "insertFromComposition") return;
    if (type === "insertFromPaste" || type === "insertFromDrop") keys.paste(event.data ?? input.value);
    else if (type === "insertLineBreak" || type === "insertParagraph") tap("enter");
    else if (type.startsWith("insert") && event.data) keys.type(event.data);
    else if (type === "deleteContentBackward") tap("backspace");
    input.value = "";
  });
  input.addEventListener("keydown", (event) => {
    const name = EDITING[event.key];
    if (KEYS[event.code] || !name || event.repeat) return;
    event.preventDefault();
    tap(name);
  });

  return {
    element: input,
    isFocused: () => focused,
    raise() {
      pendingFocus = !open;
      const v = globalThis.visualViewport;
      if (document.activeElement === input && !(v && v.height < innerHeight - 1)) input.blur();
      input.focus({ preventScroll: true });
    },
    update({ open: isOpen }) {
      open = Boolean(isOpen);
      if (open) pendingFocus = false;
      if (!open && !pendingFocus && document.activeElement === input) input.blur();
    },
    setCapture(on) {
      if (!on) {
        pendingFocus = false;
        if (document.activeElement === input) input.blur();
      }
    },
    afterFrame(isOpen) {
      if (!pendingFocus) return;
      pendingFocus = false;
      if (!isOpen && document.activeElement === input) input.blur();
    },
  };
}
