// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

// Game UI: importing the game from a GOG installer and launching it. Plain
// DOM with native buttons, so touch, mouse and keyboard all work.
//
// The app always opens here; the game starts from the Play button. That tap
// also lets the browser play sound (it stays silent until the first user
// gesture), and keeps this screen, where the engine's settings live, in
// view. While the game runs the engine takes the screen and its input, and
// this interface hides until the player quits (the Q key or the title
// menu's last item).
//
// Home holds Play only; secondary actions (an update offer, Settings) sit at
// the bottom, away from it. Settings holds updates, the screen, the logs and,
// in a danger zone, deleting the game's saves and settings
// and deleting the import.

import { SHARE_ICON, canOffer, chromium, install, installed, platform } from "./install.js";
import * as diagnostics from "./diagnostics.js";
import { keepAwakeEnabled, setKeepAwake, wakeLockSupported } from "./wake-lock.js";
import { clearPendingLogs, onUploadStatus, sendLogsEnabled, setSendLogsEnabled, uploadStatus } from "./log-upload.js";
import {
  DEFAULT_VR_FOVEATION,
  DEFAULT_VR_PLAYER_HEIGHT_CM,
  DEFAULT_VR_RENDER_SCALE,
  MAX_VR_PLAYER_HEIGHT_CM,
  MAX_VR_RENDER_SCALE,
  MIN_VR_PLAYER_HEIGHT_CM,
  MIN_VR_RENDER_SCALE,
  clearVrSettings,
  isVrSupported,
  requestVrSession,
  setVrFoveation,
  setVrPlayerHeightCm,
  setVrRenderScale,
  vrFoveation,
  vrPlayerHeightCm,
  vrRenderScale,
} from "./xr.js";


let call;
let updates = null;
/** The problem shown, if any: Licences' Back shows it again. */
let shownProblem = null;
/** Tears down any document listeners held by the current screen. */
let cleanupScreen = null;
let brandWired = false;

export const LAUNCH_MODE_KEY = "volya-engine.launch-mode";

const LAUNCH_MODE_ICONS = {
  vr: '<svg viewBox="0 0 16 16" width="16" height="16" aria-hidden="true"><path d="M3.5 4.5h9a2 2 0 0 1 2 2v3a2 2 0 0 1-2 2h-2.25c-.75 0-1.05-2.15-2.25-2.15S6.5 11.5 5.75 11.5H3.5a2 2 0 0 1-2-2v-3a2 2 0 0 1 2-2Z" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"/></svg>',
  screen:
    '<svg viewBox="0 0 16 16" width="16" height="16" aria-hidden="true"><rect x="1.75" y="2.75" width="12.5" height="8.5" rx="1.5" fill="none" stroke="currentColor" stroke-width="1.5"/><path d="M8 11.25v2M5.25 13.25h5.5" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/></svg>',
};

function readLaunchMode() {
  const override = globalThis.volyaLaunchMode;
  if (override === "vr" || override === "screen") return override;
  try {
    const stored = localStorage.getItem(LAUNCH_MODE_KEY);
    if (stored === "vr" || stored === "screen") return stored;
  } catch {
    // Storage refused.
  }
  return "vr";
}

function writeLaunchMode(mode) {
  const normalized = mode === "screen" ? "screen" : "vr";
  if (globalThis.volyaLaunchMode === "vr" || globalThis.volyaLaunchMode === "screen") {
    globalThis.volyaLaunchMode = normalized;
    return;
  }
  try {
    localStorage.setItem(LAUNCH_MODE_KEY, normalized);
  } catch {
    // Storage refused.
  }
}

const lastSentFormatter = new Intl.DateTimeFormat(undefined, { dateStyle: "medium", timeStyle: "short" });

function settingsStatusText({ state, count, lastSentAt }) {
  if (state === "sending") return count > 1 ? `Sending ${count} logs…` : "Sending log…";
  if (state === "sent") return "Log sent";
  if (state === "waiting") return `Waiting for connection · ${count > 1 ? `${count} logs queued` : "1 log queued"}`;
  if (lastSentAt !== null) return `Last log sent ${lastSentFormatter.format(new Date(lastSentAt))}`;
  return "No logs sent yet";
}
const root = () => document.getElementById("game");
/** Replaces the game section's content, skipping absent (null) parts. */
const show = (...children) => {
  cleanupScreen?.();
  cleanupScreen = null;
  shownProblem = null;
  delete document.documentElement.dataset.screen;
  const brand = document.querySelector(".brand");
  brand?.removeAttribute("tabindex");
  brand?.removeAttribute("role");
  brand?.removeAttribute("title");
  root().replaceChildren(...children.filter((c) => c !== null && c !== undefined));
};

/**
 * Moves to another screen, sliding forward (deeper, e.g. into Settings) or
 * back; instant where the browser can't animate it or the player asked for
 * reduced motion.
 */
function navigate(direction, render) {
  // A new screen starts at its top, not where the last one was scrolled to.
  const go = async () => {
    await render();
    scrollTo(0, 0);
  };
  if (!document.startViewTransition || matchMedia("(prefers-reduced-motion: reduce)").matches) return go();
  document.documentElement.dataset.nav = direction;
  const transition = document.startViewTransition(go);
  // A quick second tap skips this animation; the screen still changes.
  transition.ready.catch(() => {});
  return transition.finished.finally(() => delete document.documentElement.dataset.nav);
}

const formatBytes = (n) =>
  n >= 2 ** 30 ? `${(n / 2 ** 30).toFixed(2)} GiB` : n >= 2 ** 20 ? `${(n / 2 ** 20).toFixed(1)} MiB` : n >= 1024 ? `${(n / 1024).toFixed(1)} KiB` : `${n} B`;

function element(tag, props = {}, ...children) {
  const node = Object.assign(document.createElement(tag), props);
  node.append(...children.filter((c) => c !== null && c !== undefined));
  return node;
}

/** Entry point, called by main.js once the engine runs. */
export async function start(engineCall, updateState = null, { isolated = true } = {}) {
  call = engineCall;
  updates = updateState;
  pageIsolated = isolated;
  globalThis.volya.importGame = importGame;
  globalThis.volya.showSettings = showSettings;
  globalThis.volya.refresh = refresh;
  // On deeper screens the compact lockup on top is the way Home, like Back.
  if (!brandWired) {
    brandWired = true;
    const brand = document.querySelector(".brand");
    const home = () => document.documentElement.dataset.screen && navigate("back", refresh);
    brand?.addEventListener("click", home);
    brand?.addEventListener("keydown", (event) => (event.key === "Enter" || event.key === " ") && (event.preventDefault(), home()));
  }
  await refresh();
}

/**
 * The update offer: Finish update once one is downloaded (the app never
 * restarts by itself); with automatic downloads off, Download update first.
 * Hidden while there's nothing to do, and while downloading automatically
 * unless the player asked (Check for updates).
 */
function updateOffer() {
  if (!updates) return null;
  const button = element("button", { className: "primary wide" });
  const render = () => {
    const { status, bytes, auto, requested } = updates;
    button.hidden = !(status === "ready" || (!auto && status === "available") || ((!auto || requested) && status === "downloading"));
    button.disabled = status === "downloading";
    button.textContent =
      status === "ready" ? "Finish update" : status === "downloading" ? "Downloading update…" : `Download update · ${formatBytes(bytes)}`;
  };
  button.addEventListener("click", () => (updates.status === "ready" ? updates.apply() : updates.download()));
  const stop = updates.onChange(() => (button.isConnected ? render() : stop()));
  render();
  return button;
}

/** Secondary actions at the bottom of a screen. */
const bottom = (...children) => element("div", { className: "bottom" }, ...children);

function settingsButton() {
  const button = element("button", { className: "wide", textContent: "Settings" });
  button.addEventListener("click", () => navigate("forward", showSettings));
  return button;
}

/** Whether the page is cross-origin isolated, which sound needs (isolation.js). */
let pageIsolated = true;

/** Why the game can't play its sound here: one sentence. */
const ISOLATION_PROBLEM = "Volya Engine plays the game's sound through shared memory, which this browser doesn't allow this page to use.";

/** Whether the engine can draw (without WebGL 2 the game would run unseen). */
const graphics = async () => (await call("status")).gpu.state === "ready";

/** Why the game can't be drawn here: one sentence; the browser's own words go in details. */
const GRAPHICS_PROBLEM = "Volya Engine draws the game with WebGL 2, which isn't working in this browser.";

/**
 * The screen when this browser can't draw the game, imported or not: said
 * before anything is downloaded or imported (it couldn't be played here).
 * Settings stays reachable, e.g. to delete an import.
 */
async function showUnsupported() {
  const { gpu } = await call("status");
  const drawn = gpu.state === "ready";
  show(
    element(
      "div",
      { className: "panel" },
      element("p", { className: "label", textContent: "Unavailable here" }),
      element("h2", { textContent: "This browser can't run the game" }),
      drawn ? null : element("p", { textContent: GRAPHICS_PROBLEM }),
      !drawn && gpu?.message ? element("p", { className: "note", textContent: `Details: ${gpu.message}.` }) : null,
      pageIsolated ? null : element("p", { textContent: ISOLATION_PROBLEM }),
    ),
    bottom(updateOffer(), settingsButton()),
  );
}

/** Shows the home or the import screen. */
async function refresh() {
  root().hidden = false;
  try {
    const status = await call("game_status");
    // Without graphics nothing else matters: neither importing nor playing.
    if (!pageIsolated || !(await graphics())) await showUnsupported();
    else if (status.imported) await showHome(status);
    else showImport(status, null, { kept: await navigator.storage.persisted(), deleted: !status.problem && deletedByBrowser(status) });
  } catch (error) {
    showProblem(error);
  }
}

/**
 * Imports the game. `exe` and `bin` are the installer's Files (or, in tests,
 * `{ url, size }` sources); `only` optionally limits the paths imported.
 */
export async function importGame({ exe, bin, only }, onProgress = () => {}) {
  await call("unmount_game");
  const worker = new Worker(new URL("./import-worker.js", import.meta.url), { type: "module" });
  const request = (message) =>
    new Promise((resolve, reject) => {
      worker.onmessage = ({ data }) => {
        if (data.type === "progress") onProgress(data);
        else if (data.type === "error") reject(new Error(data.message));
        else resolve(data);
      };
      worker.onerror = (event) => {
        event.preventDefault();
        reject(new Error(`import worker: ${event.message ?? "failed to load"}`));
      };
      worker.postMessage(message);
    });
  try {
    const { plan } = await request({ type: "plan", exe });
    const needed = only ? plan.files.filter((f) => only.includes(f.path)).reduce((s, f) => s + f.size, 0) : plan.total;
    const { usage, quota } = await navigator.storage.estimate();
    if (quota - usage < needed) {
      // The browser's allowance for this app, not the disk's free space
      // (browsers don't tell): say so.
      throw new Error(`Not enough storage: the game files need ${formatBytes(needed)}, and this browser allows Volya Engine ${formatBytes(quota - usage)} more.`);
    }
    const persisted = await navigator.storage.persist();
    await request({ type: "run", bin, only });
    return { plan, persisted, status: await call("game_status") };
  } finally {
    worker.terminate();
  }
}

/**
 * What went wrong with an import, for people: a title and what to do. The
 * engine's messages are technical (they name formats and checksums).
 */
function importProblem(message) {
  // Messages name files exactly as the steps do, in their style.
  const again = () => ["Choose ", ...installerFiles(), " again: the import continues where it stopped."];
  if (message === "pick") {
    return { title: "Pick both installer files", text: ["Choose ", ...installerFiles(), " together in the file picker."] };
  }
  if (/^Inno Setup headers|no game archives|not an Inno/i.test(message)) {
    return {
      title: "These aren't the game's installer files",
      text: ["Choose ", ...installerFiles(), " downloaded from GOG."],
    };
  }
  const mismatch = message.match(/^(.*): MD5 mismatch/);
  if (mismatch) {
    return {
      title: "The installer files are damaged",
      text: [
        fileName(mismatch[1]),
        " doesn't match the installer's checksum. Download ",
        ...installerFiles(),
        " from GOG again, then choose them here.",
      ],
    };
  }
  if (message.startsWith("Not enough storage")) {
    return { title: "Not enough storage", text: `${message.replace(/^Not enough storage:\s*/, "").replace(/^./, (c) => c.toUpperCase())} Free some space, then try again.` };
  }
  if (/^installer read/i.test(message)) {
    return { title: "The installer files couldn't be read", text: again() };
  }
  return { title: "The import failed", text: [`${reported(message)} `, ...again()] };
}

/**
 * `snapshot` shows a moment of an import on the UX page: under way
 * ({ done, total, path }) or failed ({ done, total, error }).
 */
function showImport(status, snapshot = null, { kept = false, deleted = false } = {}) {
  const message = element("p", { className: "message", hidden: true });
  const progress = element("progress", { max: 1, value: 0, hidden: true });
  const notice = element("div", { hidden: true });
  // Declaring the installer's types sends iOS straight to the Files picker
  // (no Photos or camera menu); both files stay selectable (checked in the
  // simulator with real taps, `xtask sim`).
  const input = element("input", { type: "file", multiple: true, accept: ".exe,.bin", hidden: true });
  const choose = element("button", { className: "primary wide", textContent: "Choose installer files" });
  const say = (text) => {
    message.textContent = text;
    message.hidden = !text;
  };
  /** A warning (amber) or a problem (red): a title and what to do. */
  const warn = ({ title, text }, kind = "problem") => {
    notice.className = `callout ${kind}`;
    progress.className = kind;
    notice.replaceChildren(element("strong", { textContent: title }), element("span", {}, ...[text].flat()));
    notice.hidden = false;
  };
  /** A failed import: the bar stays where it stopped, with what happened. */
  const fail = (error) => {
    warn(importProblem(error));
    choose.disabled = false;
    choose.textContent = "Choose installer files";
    if (progress.value > 0) say(message.textContent.replace(/ · .*$/, ""));
    else {
      progress.hidden = true;
      say("");
    }
  };
  choose.addEventListener("click", () => input.click());
  input.addEventListener("change", async () => {
    const files = [...input.files];
    const exe = files.find((f) => f.name.toLowerCase().endsWith(".exe"));
    const bin = files.find((f) => f.name.toLowerCase().endsWith(".bin"));
    input.value = "";
    if (!exe || !bin) {
      fail("pick");
      return;
    }
    notice.hidden = true;
    progress.className = "";
    choose.disabled = true;
    progress.hidden = false;
    say("Reading the installer…");
    try {
      await importGame({ exe, bin }, ({ done, total, path }) => {
        progress.value = done / total;
        say(`${formatBytes(done)} of ${formatBytes(total)} · ${path}`);
      });
      markImported(true);
      await refresh();
    } catch (error) {
      fail(error.message);
    }
  });
  if (snapshot) {
    choose.disabled = true;
    if (snapshot.total) {
      progress.hidden = false;
      progress.value = snapshot.done / snapshot.total;
      say(`${formatBytes(snapshot.done)} of ${formatBytes(snapshot.total)}${snapshot.path ? ` · ${snapshot.path}` : ""}`);
    }
    if (snapshot.error) fail(snapshot.error);
  }
  // Before anything is imported: how to keep the game on this device, said
  // only for it; importing in a tab anyway accepts the risk.
  const installFirst = kept || installed() ? null : installAdvice();
  // A damaged import (its record unreadable): import again from scratch.
  if (status.problem && !snapshot) {
    warn({
      title: "The game files are damaged",
      text: [`${reported(status.problem)} Choose `, ...installerFiles(), " to import them again."],
    });
  }
  // The browser deleted an earlier import (it can, to free space): say so
  // where the advice above applies.
  if (deleted && !snapshot && status.written === 0) {
    warn({ title: "The browser deleted the game files", text: "Browsers can delete a site's stored data when they need space." });
  }
  // An interrupted import looks like one under way, stopped where it was,
  // with what happened and how to go on.
  if (status.written > 0 && !snapshot) {
    choose.textContent = "Choose installer files to continue";
    if (status.total_bytes) {
      progress.hidden = false;
      progress.value = status.bytes / status.total_bytes;
      say(`${formatBytes(status.bytes)} of ${formatBytes(status.total_bytes)}`);
    } else {
      say(`${formatBytes(status.bytes)} imported`);
    }
    warn(
      {
        title: "The import stopped before it finished",
        text: [
          "This can happen when the app is closed or the device locks during an import. Choose ",
          ...installerFiles(),
          " again: it continues where it stopped.",
        ],
      },
      "warning",
    );
  }
  show(
    element(
      "div",
      { className: "panel" },
      element("p", { className: "label", textContent: "Bring your own game" }),
      element("h2", { textContent: "Import S.T.A.L.K.E.R.: Shadow of Chernobyl" }),
      element("p", { textContent: "Volya Engine runs the game from your own copy, imported from its GOG offline installer." }),
      installFirst,
      element(
        "ol",
        { className: "steps" },
        element(
          "li",
          {},
          "Download both installer files from your ",
          link("https://www.gog.com/en/account", "GOG library"),
          " (the game's offline backup installers): ",
          ...installerFiles(),
          ".",
        ),
        // Storage needs are only known once the installer is read; the check
        // after choosing says exactly what's needed (iOS's temporary copy of
        // the installer has been made by then).
        element("li", { textContent: "Choose both files below. The game files are copied into this app's storage. Afterwards you can delete the installer files." }),
      ),
      progress,
      message,
      notice,
      choose,
      input,
    ),
    bottom(updateOffer(), settingsButton()),
  );
}

/** An error as the engine reported it, as a sentence (one full stop). */
const reported = (message) => `The engine reported: ${message}${/[.!?]$/.test(message) ? "" : "."}`;

/** An error as the browser reported it, as a sentence (one full stop). */
const browserReported = (message) => `The browser reported: ${message}${/[.!?]$/.test(message) ? "" : "."}`;

/** A file's name, as the steps show it. */
const fileName = (name) => element("code", { textContent: name });

/** The two installer files, named as the steps name them. */
const installerFiles = () => [fileName("setup_….exe"), " and ", fileName("setup_…-1.bin")];

/** A link that opens outside the app. */
const link = (href, text) => element("a", { href, textContent: text, target: "_blank", rel: "noopener" });

/** Engine errors start lower-case; sentences in the interface don't. */
const sentence = (text) => text.charAt(0).toUpperCase() + text.slice(1);

/**
 * The app couldn't start: the engine failed to load (a broken deploy). The
 * error as reported; nothing else works then, so nothing else is offered.
 */
export function showProblem(error) {
  root().hidden = false;
  show(
    element(
      "div",
      { className: "panel" },
      element("p", { className: "label", textContent: "Problem" }),
      element("h2", { textContent: "Volya Engine couldn't start" }),
      element("p", { textContent: reported(error.message) }),
    ),
  );
  shownProblem = error;
}

async function showHome(status) {
  const vr = await isVrSupported();
  const problem = element("div", { className: "callout problem", hidden: true });
  const showLaunchFailure = (error) => {
    problem.replaceChildren(
      element("strong", { textContent: "The game couldn't start" }),
      element("span", { textContent: reported(error.message) }),
    );
    problem.hidden = false;
  };

  if (!vr) {
    const launch = element("button", { className: "primary play", textContent: "Play" });
    launch.addEventListener("click", async () => {
      // One start at a time (#369). Click serves the pointer, touch and the
      // keyboard alike.
      launch.disabled = true;
      launch.textContent = "Starting…";
      problem.hidden = true;
      try {
        await call("launch");
      } catch (error) {
        // Only what's known: the engine's own words.
        showLaunchFailure(error);
      } finally {
        // Home shows again as it was once the game ends.
        launch.disabled = false;
        launch.textContent = "Play";
      }
    });

    show(
      element(
        "div",
        { className: "panel ready" },
        await cover(),
        element("p", { className: "label", textContent: "Ready" }),
        element("p", { className: "game-title", textContent: "S.T.A.L.K.E.R.: Shadow of Chernobyl" }),
        launch,
        problem,
      ),
      bottom(updateOffer(), settingsButton()),
    );
    return;
  }

  let mode = readLaunchMode();
  const modeIcon = element("span", { className: "play-mode-icon" });
  modeIcon.setAttribute("aria-hidden", "true");
  const play = element("button", { className: "primary play" });
  const renderPlay = (busy = false) => {
    if (busy) {
      play.textContent = "Starting…";
      return;
    }
    modeIcon.dataset.mode = mode;
    modeIcon.innerHTML = LAUNCH_MODE_ICONS[mode];
    play.replaceChildren(modeIcon, "Play");
  };
  renderPlay(false);

  const playMore = element("button", { className: "primary play-more" });
  playMore.setAttribute("aria-label", "Launch mode");
  playMore.setAttribute("aria-expanded", "false");
  playMore.innerHTML =
    '<svg viewBox="0 0 16 16" width="16" height="16" aria-hidden="true"><path d="M4 6.25 8 10.25 12 6.25" fill="none" stroke="currentColor" stroke-width="2.25" stroke-linecap="round" stroke-linejoin="round"/></svg>';

  const makeOption = (value, label) => {
    const input = element("input", {
      type: "radio",
      name: "launch-mode",
      value,
      checked: mode === value,
    });
    const icon = element("span", { className: "play-mode-option-icon" });
    icon.setAttribute("aria-hidden", "true");
    icon.innerHTML = LAUNCH_MODE_ICONS[value];
    const row = element(
      "label",
      { className: "play-mode-option" },
      input,
      icon,
      element("span", { textContent: label }),
    );
    return { row, input };
  };
  const screenOption = makeOption("screen", "This screen");
  const vrOption = makeOption("vr", "VR");
  const modeOptions = [screenOption, vrOption];

  const playMenu = element(
    "div",
    { className: "play-menu", hidden: true },
    screenOption.row,
    vrOption.row,
  );
  playMenu.setAttribute("role", "radiogroup");
  playMenu.setAttribute("aria-label", "Launch mode");
  const playSplit = element("div", { className: "play-split" }, play, playMore, playMenu);

  const focusCheckedRadio = () => {
    const checked = modeOptions.find(({ input }) => input.checked)?.input ?? modeOptions[0].input;
    checked.focus();
  };

  let menuController = null;
  const closeMenu = ({ refocus = false } = {}) => {
    menuController?.abort();
    menuController = null;
    if (playMenu.hidden) return;
    const focusInsideMenu = playMenu.contains(document.activeElement);
    playMenu.hidden = true;
    playMore.setAttribute("aria-expanded", "false");
    if ((refocus || focusInsideMenu) && playMore.isConnected && !playMore.disabled) {
      playMore.focus();
    }
  };
  const openMenu = ({ focusChecked = false } = {}) => {
    if (playMore.disabled) return;
    if (!playMenu.hidden) {
      if (focusChecked) focusCheckedRadio();
      return;
    }
    playMenu.hidden = false;
    playMore.setAttribute("aria-expanded", "true");
    menuController?.abort();
    const controller = new AbortController();
    menuController = controller;
    const { signal } = controller;
    const closeOutside = (event) => {
      if (!playSplit.isConnected || !playSplit.contains(event.target)) closeMenu();
    };
    document.addEventListener("pointerdown", closeOutside, { signal });
    document.addEventListener("click", closeOutside, { signal });
    document.addEventListener(
      "keydown",
      (event) => {
        if (!playSplit.isConnected) {
          closeMenu();
          return;
        }
        if (event.key === "Escape") {
          event.preventDefault();
          closeMenu({ refocus: true });
        }
      },
      { signal },
    );
    if (focusChecked) focusCheckedRadio();
  };

  playMore.addEventListener("click", () => {
    if (playMenu.hidden) openMenu();
    else closeMenu();
  });
  playMore.addEventListener("keydown", (event) => {
    if (event.key === "ArrowDown") {
      event.preventDefault();
      openMenu({ focusChecked: true });
    }
  });

  const syncMode = (nextMode) => {
    mode = nextMode === "screen" ? "screen" : "vr";
    writeLaunchMode(mode);
    for (const { input } of modeOptions) input.checked = input.value === mode;
    if (!play.disabled) renderPlay(false);
  };

  let arrowNavigating = false;
  playMenu.addEventListener(
    "keydown",
    (event) => {
      if (
        event.key === "ArrowDown" ||
        event.key === "ArrowUp" ||
        event.key === "ArrowLeft" ||
        event.key === "ArrowRight"
      ) {
        arrowNavigating = true;
        queueMicrotask(() => {
          arrowNavigating = false;
        });
      } else if (event.key === "Enter") {
        event.preventDefault();
        closeMenu({ refocus: true });
      }
    },
    { capture: true },
  );

  for (const { input } of modeOptions) {
    input.addEventListener("change", () => {
      if (input.checked) syncMode(input.value);
      if (!arrowNavigating) closeMenu();
    });
    input.addEventListener("click", () => {
      if (input.checked) syncMode(input.value);
      if (!arrowNavigating) closeMenu();
    });
  }

  const setStarting = (busy) => {
    play.disabled = busy;
    playMore.disabled = busy;
    for (const { input } of modeOptions) input.disabled = busy;
    renderPlay(busy);
  };

  play.addEventListener("click", async () => {
    if (mode === "screen") {
      closeMenu();
      setStarting(true);
      problem.hidden = true;
      try {
        await call("launch");
      } catch (error) {
        showLaunchFailure(error);
      } finally {
        setStarting(false);
      }
      return;
    }

    // Request the XRSession synchronously inside the click gesture while
    // transient user activation holds (WebXR Device API §5.2).
    let pendingSession;
    try {
      pendingSession = globalThis.volya?.xr?.requestSession
        ? globalThis.volya.xr.requestSession()
        : requestVrSession();
    } catch (error) {
      pendingSession = Promise.reject(error);
    }
    closeMenu();
    setStarting(true);
    problem.hidden = true;
    let session = null;
    try {
      session = await pendingSession;
      if (globalThis.volya?.xr?.enterSession) {
        await globalThis.volya.xr.enterSession(session);
      }
    } catch (error) {
      await session?.end?.().catch(() => {});
      const detail = error?.message ? browserReported(error.message) : null;
      problem.replaceChildren(
        element("strong", { textContent: "VR couldn't start" }),
        detail ? element("span", { textContent: detail }) : null,
      );
      problem.hidden = false;
      setStarting(false);
      return;
    }
    try {
      await call("launch");
    } catch (error) {
      await session.end().catch(() => {});
      showLaunchFailure(error);
    } finally {
      setStarting(false);
    }
  });

  show(
    element(
      "div",
      { className: "panel ready" },
      await cover(),
      element("p", { className: "label", textContent: "Ready" }),
      element("p", { className: "game-title", textContent: "S.T.A.L.K.E.R.: Shadow of Chernobyl" }),
      playSplit,
      problem,
    ),
    bottom(updateOffer(), settingsButton()),
  );
  cleanupScreen = () => closeMenu();
}

/** The imported game's splash picture (the engine decodes it), or nothing. */
let coverImage = null;
async function cover() {
  try {
    coverImage ??= await call("cover");
  } catch (error) {
    // Decoration only: a verified import always has it, so this is a bug or
    // storage damaged since; Play reports real damage.
    console.warn(`game art: ${error.message}`);
    return null;
  }
  if (!coverImage) return null;
  const { width, height, rgba } = coverImage;
  const bytes = Uint8ClampedArray.from(atob(rgba), (c) => c.charCodeAt(0));
  const canvas = element("canvas", { className: "cover", width, height });
  canvas.getContext("2d").putImageData(new ImageData(bytes, width, height), 0, 0);
  canvas.setAttribute("aria-hidden", "true");
  return canvas;
}

/**
 * Whether an import finished here earlier: a mark set when it did. Under
 * storage pressure Chromium evicts a site's quota-managed storage (the
 * imported files, the service worker's cache) but not localStorage (measured,
 * docs/architecture/game-data.md), so the app can tell a deleted game from a first
 * start; where the mark goes too (Safari's 7-day limit, clearing site data),
 * it's a first start. localStorage, not a cookie: nothing to send to the
 * server. Namespaced: the github.io origin is shared. The UX page sets
 * `volyaImportedBefore` per frame.
 */
const MARK = "volya-engine.imported";
function markImported(on) {
  if (on) localStorage.setItem(MARK, "1");
  else localStorage.removeItem(MARK);
}
const importedBefore = () => globalThis.volyaImportedBefore ?? localStorage.getItem(MARK) === "1";
const deletedByBrowser = (status) => !status.imported && status.written === 0 && importedBefore();

/** The Share symbol, inline in text. */
function shareIcon() {
  const span = element("span", { className: "inline-icon" });
  span.innerHTML = SHARE_ICON;
  return span;
}

/**
 * Before importing in a browser tab: install the app first, so the browser
 * doesn't delete the game. For this device only (install.js). On iPhone the
 * Home Screen app has its own storage, so the game is imported there.
 */
function installAdvice() {
  const callout = (...text) =>
    element("div", { className: "callout warning" }, element("strong", { textContent: "Install the app first" }), element("span", {}, ...text));
  if (platform() === "ios") {
    return callout(
      "The browser may delete game files imported in a tab. Install Volya Engine first: tap ",
      shareIcon(),
      ", then ",
      element("strong", { textContent: "Add to Home Screen" }),
      ", and import from the app on your Home Screen.",
    );
  }
  if (!chromium() && !canOffer()) return null;
  const advice = callout(
    canOffer()
      ? "The browser may delete game files imported in a tab. Install Volya Engine as an app, or bookmark it, before importing."
      : "The browser may delete game files imported in a tab. Install Volya Engine as an app (the install icon at the right of the address bar), or bookmark it, before importing.",
  );
  if (canOffer()) {
    const button = element("button", { className: "wide", textContent: "Install app" });
    button.addEventListener("click", async () => {
      if (await install()) await refresh();
    });
    advice.append(button);
  }
  return advice;
}

/** How long a check's result shows before the button returns. The UX page holds it. */
const CHECK_RESULT_MS = 3000;

/**
 * Check for updates: asks now. An update found is offered on Home, where
 * its row downloads or finishes it; otherwise the result shows in the
 * button's place for a moment.
 */
function checkButton() {
  if (!updates) return null;
  const label = "Check for updates";
  const button = element("button", { className: "panel-action", textContent: label });
  button.setAttribute("aria-live", "polite");
  const RESULTS = { none: "Up to date", offline: "Can't check while offline", failed: "Couldn't check for updates" };
  button.addEventListener("click", async () => {
    button.disabled = true;
    button.textContent = "Checking…";
    const outcome = await updates.checkNow();
    if (!button.isConnected) return;
    if (outcome === "found") {
      await navigate("back", refresh);
      return;
    }
    button.textContent = RESULTS[outcome] ?? RESULTS.failed;
    if (globalThis.volyaHoldCheckResult) return;
    await new Promise((resolve) => setTimeout(resolve, CHECK_RESULT_MS));
    if (!button.isConnected) return;
    // Disabling may have dropped keyboard focus: give it back.
    const refocus = document.activeElement === button || document.activeElement === document.body;
    button.disabled = false;
    button.textContent = label;
    if (refocus) button.focus();
  });
  return button;
}

export const VR_FOVEATION_OPTIONS = [
  { value: 0, label: "Off" },
  { value: 0.25, label: "Low" },
  { value: 0.5, label: "Medium" },
  { value: 1.0, label: "High" },
];

function formatVrPlayerHeight(cm) {
  return cm === DEFAULT_VR_PLAYER_HEIGHT_CM
    ? `${DEFAULT_VR_PLAYER_HEIGHT_CM} cm (default)`
    : `${cm} cm`;
}

function formatVrRenderScale(scale) {
  const pct = Math.round(scale * 100);
  return pct === Math.round(DEFAULT_VR_RENDER_SCALE * 100)
    ? `${pct}% (default)`
    : `${pct}%`;
}

function formatVrFoveation(level) {
  const opt =
    VR_FOVEATION_OPTIONS.find((o) => o.value === level) ??
    VR_FOVEATION_OPTIONS.find((o) => o.value === DEFAULT_VR_FOVEATION);
  return opt.value === DEFAULT_VR_FOVEATION ? `${opt.label} (default)` : opt.label;
}

function vrSliderControl({
  label,
  min,
  max,
  step,
  readValue,
  writeValue,
  formatValue,
  note,
  onChanged,
}) {
  const initial = readValue();
  const valueText = element("span", {
    className: "vr-setting-value",
    textContent: formatValue(initial),
  });
  const slider = element("input", {
    type: "range",
    className: "vr-setting-slider",
    min: String(min),
    max: String(max),
    step: String(step),
  });
  slider.value = String(initial);
  slider.setAttribute("aria-label", label);
  const syncFill = (v) => {
    const pct = ((v - min) / (max - min)) * 100;
    slider.style.setProperty("--vr-pct", `${Math.min(100, Math.max(0, pct)).toFixed(2)}%`);
  };
  syncFill(initial);
  const onInput = () => {
    const next = writeValue(Number(slider.value));
    slider.value = String(next);
    valueText.textContent = formatValue(next);
    syncFill(next);
    onChanged();
  };
  slider.addEventListener("input", onInput);
  slider.addEventListener("change", onInput);
  const rootEl = element(
    "div",
    { className: "vr-setting" },
    element(
      "div",
      { className: "vr-setting-head" },
      element("strong", { textContent: label }),
      valueText,
    ),
    slider,
    element("p", { className: "note", textContent: note }),
  );
  return {
    element: rootEl,
    reset() {
      const v = readValue();
      slider.value = String(v);
      valueText.textContent = formatValue(v);
      syncFill(v);
    },
  };
}

function vrRadioControl({
  label,
  name,
  options,
  readValue,
  writeValue,
  formatValue,
  note,
  onChanged,
}) {
  const initial = readValue();
  const valueText = element("span", {
    className: "vr-setting-value",
    textContent: formatValue(initial),
  });
  const group = element("div", { className: "vr-setting-options" });
  group.setAttribute("role", "radiogroup");
  group.setAttribute("aria-label", label);

  const radios = options.map(({ value, label: optionLabel }) => {
    const input = element("input", {
      type: "radio",
      name,
      value: String(value),
      checked: value === initial,
    });
    const option = element(
      "label",
      { className: "vr-setting-option" },
      input,
      element("span", { textContent: optionLabel }),
    );
    input.addEventListener("change", () => {
      if (!input.checked) return;
      const next = writeValue(value);
      for (const r of radios) r.input.checked = r.value === next;
      valueText.textContent = formatValue(next);
      onChanged();
    });
    return { value, label: optionLabel, input, option };
  });
  group.append(...radios.map((r) => r.option));

  const rootEl = element(
    "div",
    { className: "vr-setting" },
    element(
      "div",
      { className: "vr-setting-head" },
      element("strong", { textContent: label }),
      valueText,
    ),
    group,
    element("p", { className: "note", textContent: note }),
  );
  return {
    element: rootEl,
    reset() {
      const v = readValue();
      for (const r of radios) r.input.checked = r.value === v;
      valueText.textContent = formatValue(v);
    },
  };
}

/**
 * VR (#1308, #1310, #1319): standing player height (`150 – 210 cm`, default
 * `165 cm` -> `1.53 m` eye height), stereo world resolution scale
 * (`50% – 200%`, default `100%`), and foveated rendering (`Off` / `Low` /
 * `Medium` / `High`, default `Low` `0.25`), shown only where `immersive-vr` is
 * supported.
 */
function vrPanel(onChanged = () => {}) {
  const heightControl = vrSliderControl({
    label: "Player height",
    min: MIN_VR_PLAYER_HEIGHT_CM,
    max: MAX_VR_PLAYER_HEIGHT_CM,
    step: 1,
    readValue: () => vrPlayerHeightCm(),
    writeValue: (cm) => setVrPlayerHeightCm(cm),
    formatValue: (cm) => formatVrPlayerHeight(cm),
    note: "Standing height in VR (sets eye level relative to the world).",
    onChanged,
  });
  const scaleControl = vrSliderControl({
    label: "Resolution scale",
    min: Math.round(MIN_VR_RENDER_SCALE * 100),
    max: Math.round(MAX_VR_RENDER_SCALE * 100),
    step: 5,
    readValue: () => Math.round(vrRenderScale() * 100),
    writeValue: (pct) => Math.round(setVrRenderScale(pct / 100) * 100),
    formatValue: (pct) => formatVrRenderScale(pct / 100),
    note: "Stereo world render resolution relative to the headset's native display.",
    onChanged,
  });
  const foveationControl = vrRadioControl({
    label: "Foveated rendering",
    name: "vr-foveation",
    options: VR_FOVEATION_OPTIONS,
    readValue: () => vrFoveation(),
    writeValue: (level) => setVrFoveation(level),
    formatValue: (level) => formatVrFoveation(level),
    note: "Lowers rendering resolution toward the edges of the view.",
    onChanged,
  });
  const panel = element(
    "div",
    { className: "panel" },
    element("p", { className: "label", textContent: "VR" }),
    heightControl.element,
    scaleControl.element,
    foveationControl.element,
  );
  return {
    panel,
    reset() {
      heightControl.reset();
      scaleControl.reset();
      foveationControl.reset();
    },
  };
}

/**
 * Screen (#1437): Keep screen awake, off by default, shown only where the
 * Screen Wake Lock API exists (wake-lock.js).
 */
function screenPanel() {
  if (!wakeLockSupported()) return null;
  const toggleInput = element("input", { type: "checkbox", checked: keepAwakeEnabled() });
  toggleInput.addEventListener("change", () => setKeepAwake(toggleInput.checked));
  return element(
    "div",
    { className: "panel" },
    element("p", { className: "label", textContent: "Screen" }),
    element("label", { className: "switch" }, toggleInput, element("span", {}, element("strong", { textContent: "Keep screen awake" }))),
    element("p", { className: "note", textContent: "Stops the screen from dimming and locking while the app is open." }),
  );
}

/**
 * Logs (#1298, #1307): opt-in automatic upload of each gameplay session's game
 * and performance logs when a game ends (always shown in Settings so the player
 * can opt in before launching), with live upload status and last-sent timestamp
 * shown below when enabled.
 */
function logsPanel() {
  const toggleInput = element("input", { type: "checkbox", checked: sendLogsEnabled() });
  toggleInput.addEventListener("change", () => setSendLogsEnabled(toggleInput.checked));
  const statusLine = element("p", { className: "log-status-line", hidden: true });
  statusLine.setAttribute("aria-live", "polite");
  const panel = element(
    "div",
    { className: "panel" },
    element("p", { className: "label", textContent: "Logs" }),
    element("label", { className: "switch" }, toggleInput, element("span", {}, element("strong", { textContent: "Send anonymous logs" }))),
    element("p", { className: "note", textContent: "Sends each session's game and performance logs when a game ends." }),
    statusLine,
  );
  const render = (status = uploadStatus()) => {
    if (!sendLogsEnabled()) {
      statusLine.hidden = true;
      delete statusLine.dataset.state;
      statusLine.textContent = "";
      return;
    }
    statusLine.dataset.state = status.state;
    statusLine.textContent = settingsStatusText(status);
    statusLine.hidden = false;
  };
  const stop = onUploadStatus((status) => (panel.isConnected ? render(status) : stop()));
  render();
  return { panel, stop };
}

/**
 * A confirmation in place of the control that asked for it: `question`,
 * `detail` (if any), the action (`actionLabel`, filled red) and Cancel (focused;
 * Escape too). `result` settles true on the action, false on Cancel;
 * `busy()` disables both while the action runs.
 */
function confirmation(question, detail, actionLabel) {
  const action = element("button", { className: "danger filled", textContent: actionLabel });
  const cancel = element("button", { textContent: "Cancel" });
  const box = element(
    "div",
    { className: "callout problem confirm" },
    element("strong", { textContent: question }),
    detail ? element("span", { textContent: detail }) : null,
    element("div", { className: "confirm-actions" }, action, cancel),
  );
  box.setAttribute("role", "alertdialog");
  const result = new Promise((resolve) => {
    action.addEventListener("click", () => resolve(true));
    cancel.addEventListener("click", () => resolve(false));
    box.addEventListener("keydown", (event) => {
      if (event.key === "Escape") resolve(false);
    });
  });
  return {
    element: box,
    result,
    focus: () => cancel.focus(),
    busy() {
      action.disabled = true;
      cancel.disabled = true;
    },
  };
}

/**
 * Danger zone: Delete saves and settings (#535, #1300): the engine's
 * `savedgames/` and `user.ltx` (plus any leftover raw or queued logs, #646,
 * #669, #1298; the performance log starts anew) and the VR settings, after a
 * confirmation; the game then starts from the installer's defaults. The note
 * names the VR settings only where `vr`, where Settings shows them (#1362).
 * Settings shows only while no game runs. `deleted` runs after.
 */
function userDataSection(deleted, vr) {
  const title = "Delete saves and settings";
  const button = element("button", { className: "danger filled", textContent: title });
  const note = element("p", {
    className: "note",
    textContent: `Deletes the game's saves, settings${vr ? ", stored logs and VR settings" : " and stored logs"} from this app's storage. The game then starts with its default settings.`,
  });
  const section = element("div", { className: "danger-item" }, element("p", { className: "value", textContent: title }), note, button);
  button.addEventListener("click", async () => {
    const ask = confirmation("Delete the game's saves and settings?", "This can't be undone.", "Delete");
    button.replaceWith(ask.element);
    ask.focus();
    if (!(await ask.result)) {
      ask.element.replaceWith(button);
      button.focus();
      return;
    }
    ask.busy();
    try {
      await call("forget_user_data");
      await clearPendingLogs();
      clearVrSettings();
      const trace = await diagnostics.restart(call);
      if (trace.deleted === false) throw new Error("the performance log's files stayed");
      await deleted();
      const done = element("p", { className: "value", textContent: "Saves and settings deleted", tabIndex: -1 });
      done.setAttribute("role", "status");
      section.replaceChildren(done);
      done.focus();
    } catch (error) {
      console.warn(`deleting the saves and settings: ${error.message}`);
      await deleted();
      note.textContent = "Couldn't delete the saves and settings.";
      note.classList.add("error");
      ask.element.replaceWith(button);
      button.focus();
    }
  });
  return section;
}

/**
 * Danger zone: Delete game files, after a confirmation (#538) that says
 * the game's saves and settings stay when stored (`hasUserData()`; nothing
 * said without saves or settings, #681); then the import screen.
 */
function importSection(status, hasUserData) {
  const title = "Delete game files";
  const button = element("button", { className: "danger filled", textContent: title });
  const note = element("p", {
    className: "note",
    textContent: `Deletes ${formatBytes(status.bytes)} of game files from this app's storage. You can import them again from the installer.`,
  });
  button.addEventListener("click", async () => {
    const detail = hasUserData() ? "The game's saves and settings stay." : null;
    const ask = confirmation("Delete the game files?", detail, "Delete");
    button.replaceWith(ask.element);
    ask.focus();
    if (!(await ask.result)) {
      ask.element.replaceWith(button);
      button.focus();
      return;
    }
    ask.busy();
    try {
      await call("forget_game");
    } catch (error) {
      console.warn(`deleting the game files: ${error.message}`);
      note.textContent = "Couldn't delete the game files.";
      note.classList.add("error");
      ask.element.replaceWith(button);
      button.focus();
      return;
    }
    markImported(false);
    coverImage = null;
    await refresh();
  });
  return element("div", { className: "danger-item" }, element("p", { className: "value", textContent: title }), note, button);
}

/**
 * Settings: updates, the screen (where the wake lock exists), VR (where
 * supported), the logs and, in a danger zone,
 * the player's saves and settings and the game files.
 */
async function showSettings() {
  const [status, vr] = await Promise.all([call("game_status"), isVrSupported()]);
  const diskUserDataStored = async () => Boolean((await call("user_data_status").catch(() => null))?.present);
  let diskUserData = await diskUserDataStored();
  const hasCustomVrSettings = () =>
    vr &&
    (vrPlayerHeightCm() !== DEFAULT_VR_PLAYER_HEIGHT_CM ||
      Math.round(vrRenderScale() * 100) !== Math.round(DEFAULT_VR_RENDER_SCALE * 100) ||
      vrFoveation() !== DEFAULT_VR_FOVEATION);
  const hasAnyUserData = () => diskUserData || hasCustomVrSettings();

  let vrSettings = null;
  let dangerPanel = null;
  let userSection = null;
  // What Delete saves and settings leaves, for Delete game files' confirmation.
  const deleted = async () => {
    vrSettings?.reset();
    diskUserData = await diskUserDataStored();
  };
  const syncDangerZone = () => {
    const wantUser = hasAnyUserData();
    const wantImport = Boolean(status.imported);
    if (!wantUser && !wantImport && !userSection?.querySelector('[role="status"]')) {
      dangerPanel?.remove();
      dangerPanel = null;
      userSection = null;
      return;
    }
    if (!dangerPanel) {
      dangerPanel = element(
        "div",
        { className: "panel danger-zone" },
        element("p", { className: "label", textContent: "Danger zone" }),
        wantImport ? importSection(status, hasAnyUserData) : null,
      );
      root().append(dangerPanel);
    }
    if (wantUser && (!userSection || userSection.querySelector('[role="status"]'))) {
      const next = userDataSection(deleted, vr);
      if (userSection) userSection.replaceWith(next);
      else dangerPanel.querySelector(".label").after(next);
      userSection = next;
    } else if (!wantUser && userSection && !userSection.querySelector('[role="status"]')) {
      userSection.remove();
      userSection = null;
    }
  };
  vrSettings = vr ? vrPanel(syncDangerZone) : null;

  const back = element("button", { className: "back", textContent: "‹ Back" });
  back.addEventListener("click", () => navigate("back", refresh));

  // The download setting and a check: the version is in the footer, and the
  // update itself is offered on Home (its bottom row), where a check that
  // finds one leads.
  const auto = element("input", { type: "checkbox", checked: updates?.auto ?? true });
  auto.addEventListener("change", () => updates?.setAuto(auto.checked));
  const check = checkButton();
  const logs = logsPanel();

  show(
    element("div", { className: "screen-head" }, back, element("h2", { textContent: "Settings" })),
    element(
      "div",
      { className: "panel" },
      element("p", { className: "label", textContent: "Updates" }),
      updates
        ? element("label", { className: "switch" }, auto, element("span", {}, element("strong", { textContent: "Download updates automatically" })))
        : null,
      check,
    ),
    screenPanel(),
    vrSettings?.panel ?? null,
    logs.panel,
  );
  syncDangerZone();
  cleanupScreen = logs.stop;
  deeper("settings", back);
}

/**
 * Marks the screen just shown as a deeper one (`name`): no logo (it's
 * Home's), the compact lockup on top leads Home, Back at the top, focused.
 */
function deeper(name, back) {
  document.documentElement.dataset.screen = name;
  const brand = document.querySelector(".brand");
  brand?.setAttribute("tabindex", "0");
  brand?.setAttribute("role", "link");
  brand?.setAttribute("title", "Home");
  back.focus();
}

/** The site's licences: Volya Engine's, then the third-party notices (tools/site), beside this module. */
const NOTICES = new URL("third-party-licenses.txt", import.meta.url).href;

/**
 * The footer's Licences (#757, #859): a link to the licences, but a plain
 * click or tap opens them in the app (#854), as an installed app has no tab
 * bar to come back by; Back returns to the screen it was opened from.
 * Shown once this module can open them (main.js loads it once the engine
 * runs, or to say it couldn't start).
 */
function footerLicences() {
  const a = document.querySelector("footer a.licences");
  if (!a) return;
  a.href = NOTICES;
  a.addEventListener("click", (event) => {
    if (event.button !== 0 || event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) return;
    event.preventDefault();
    const screen = document.documentElement.dataset.screen;
    if (screen === "licences") return;
    const shown = shownProblem;
    const back = screen === "settings" ? showSettings : shown ? () => showProblem(shown) : refresh;
    navigate("forward", () => showLicences(readNotices, back));
  });
  a.closest(".licences-part").hidden = false;
}
footerLicences();

/** The licences' text; rejects if it can't be read. */
async function readNotices() {
  const response = await fetch(NOTICES);
  if (!response.ok) throw new Error(`HTTP ${response.status}`);
  return response.text();
}

/**
 * Licences (#854, #860): Volya Engine's licence, then the third-party
 * notices, as `load` reads them, in a
 * monospace block to scroll and select; Loading… until then, or a failure
 * with Try again. Back shows `from`, the screen it was opened from.
 */
function showLicences(load = readNotices, from = refresh) {
  root().hidden = false;
  const back = element("button", { className: "back", textContent: "‹ Back" });
  back.addEventListener("click", () => navigate("back", from));
  const body = element("div", { className: "panel notices" });
  const read = async () => {
    const loading = element("p", { className: "note", textContent: "Loading…" });
    loading.setAttribute("role", "status");
    body.replaceChildren(loading);
    try {
      body.replaceChildren(element("pre", { textContent: await load() }));
    } catch (error) {
      console.warn(`reading the licences: ${error.message}`);
      const failed = element("p", { className: "note error", textContent: "Couldn't load the licences." });
      failed.setAttribute("role", "alert");
      const retry = element("button", { textContent: "Try again" });
      retry.addEventListener("click", read);
      body.replaceChildren(failed, retry);
    }
  };
  show(element("div", { className: "screen-head" }, back, element("h2", { textContent: "Licences" })), body);
  deeper("licences", back);
  // The screen shows at once, loading; the text replaces that in place.
  read();
}

/** Every screen, for the UX audit page (static/ux-audit/), which shows each state. */
export const screens = { showImport, showHome, showSettings, showLicences, showProblem };
