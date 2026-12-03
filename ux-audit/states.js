// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

// The app states shown on the UX audit page: each is what the fake engine
// and updates report, and which screen to show. Grouped into the board's
// sections. Devices: desktop first, for balance.

const GAME = 5.56 * 2 ** 30;
const imported = { imported: true, written: 3020, total: 3020, bytes: GAME };
const fresh = { imported: false, written: 0, total: 0, bytes: 0 };

export const SECTIONS = [
  {
    title: "Import",
    states: [
      { id: "import", name: "First start", game: fresh },
      { id: "import-tab", name: "First start in a browser tab", game: fresh, tab: true, persisted: false },
      { id: "import-deleted", name: "The browser deleted the game files", game: fresh, tab: true, persisted: false, deleted: true },
      { id: "import-no-graphics", name: "WebGL 2 not working (before or after import)", game: fresh, gpu: false },
      { id: "import-not-isolated", name: "Not cross-origin isolated after the one reload (no shared memory for sound)", game: fresh, isolated: false },
      { id: "import-not-isolated-no-graphics", name: "Not isolated, and no WebGL 2", game: fresh, isolated: false, gpu: false },
      { id: "import-pick", name: "Picked the wrong files", game: fresh, snapshot: { error: "pick" } },
      { id: "import-not-installer", name: "Not the game's installer", game: fresh, snapshot: { error: "Inno Setup headers: unexpected signature" } },
      {
        id: "import-storage",
        name: "Not enough storage",
        game: fresh,
        snapshot: { error: "Not enough storage: the game files need 5.56 GiB, and this browser allows Volya Engine 3.10 GiB more." },
      },
      {
        id: "import-progress",
        name: "Importing",
        game: fresh,
        snapshot: { done: 2.31 * 2 ** 30, total: GAME, path: "gamedata.db5" },
      },
      {
        id: "import-damaged",
        name: "Damaged installer files",
        game: fresh,
        snapshot: { done: 2.31 * 2 ** 30, total: GAME, path: "gamedata.db5", error: "gamedata.db5: MD5 mismatch" },
      },
      {
        id: "import-record-damaged",
        name: "Game files damaged (their record unreadable)",
        game: { ...fresh, problem: "import.json: expected value at line 1 column 1" },
      },
      { id: "import-resume", name: "Interrupted import", game: { ...fresh, written: 1210, bytes: 2.31 * 2 ** 30, total_bytes: GAME } },
    ],
  },
  {
    title: "Home",
    states: [
      { id: "home", name: "Ready", game: imported },
      { id: "home-starting", name: "Starting the game (Play pressed)", game: imported, starting: true },
      { id: "home-play-failed", name: "Play failed", game: imported, launchError: "level.geom: unexpected end of file" },
      { id: "home-vr", name: "Ready with a VR headset: VR selected", game: imported, vr: true, devices: ["desktop"] },
      {
        id: "home-vr-screen",
        name: "Ready with a VR headset: This screen selected",
        game: imported,
        vr: { mode: "screen" },
        devices: ["desktop"],
      },
      {
        id: "home-vr-menu",
        name: "Launch mode menu open",
        game: imported,
        vr: { menuOpen: true },
        devices: ["desktop"],
      },
      {
        id: "home-vr-starting",
        name: "Starting in VR (Play pressed)",
        game: imported,
        vr: { starting: true },
        devices: ["desktop"],
      },
      {
        id: "home-vr-failed",
        name: "VR couldn't start (session refused by the browser)",
        game: imported,
        vr: { error: "The session request was denied" },
        devices: ["desktop"],
      },
      // An update, in order: offered (automatic downloads off), downloading
      // on request or after Check for updates found it, downloaded (either way).
      {
        id: "home-offer",
        name: "Update available (automatic downloads off)",
        game: imported,
        updates: { auto: false, status: "available", bytes: 1.9 * 2 ** 20 },
      },
      {
        id: "home-offer-downloading",
        name: "Downloading the update on request",
        game: imported,
        updates: { auto: false, status: "downloading", bytes: 1.9 * 2 ** 20 },
      },
      {
        id: "home-checked-downloading",
        name: "Downloading an update found by Check for updates",
        game: imported,
        updates: { status: "downloading", requested: true, bytes: 1.9 * 2 ** 20 },
      },
      { id: "home-finish", name: "Update downloaded", game: imported, updates: { status: "ready" } },
    ],
  },
  // In the level, over a plain backdrop: on desktop Chrome, the full screen
  // offer (#85).
  {
    title: "In the level",
    states: [
      { id: "level-fullscreen-offer", name: "Full screen offered (desktop Chrome)", level: { offer: true }, devices: ["desktop"] },
    ],
  },
  {
    title: "Settings",
    states: [
      { id: "settings", name: "Game files imported", game: imported, screen: "settings" },
      { id: "settings-checking", name: "Check for updates pressed: checking", game: imported, screen: "settings", check: "checking" },
      { id: "settings-up-to-date", name: "Checked: up to date (for a few seconds)", game: imported, screen: "settings", check: "none" },
      { id: "settings-check-offline", name: "Checked while offline (for a few seconds)", game: imported, screen: "settings", check: "offline" },
      {
        id: "settings-check-failed",
        name: "Check failed, not known to be offline (for a few seconds)",
        game: imported,
        screen: "settings",
        check: "failed",
      },
      // Keep screen on while playing (#1437, #1442): off by default in the other states.
      { id: "settings-keep-awake", name: "Keep screen on while playing: on", game: imported, screen: "settings", keepAwake: true },
      // VR player height, resolution scale and foveated rendering (#1308, #1310, #1319): shown only where `immersive-vr` is supported.
      {
        id: "settings-vr",
        name: "With a VR headset: player height, resolution scale and foveated rendering at defaults",
        game: imported,
        screen: "settings",
        vr: {},
        devices: ["desktop"],
      },
      {
        id: "settings-vr-custom",
        name: "VR player height, resolution scale and foveated rendering adjusted",
        game: imported,
        screen: "settings",
        vr: { playerHeight: 180, renderScale: 1.5, foveation: 1.0 },
        devices: ["desktop"],
      },
      // Automatic log uploads (#1298, #1307): off by default in the states above.
      {
        id: "settings-logs-empty",
        name: "Send anonymous logs on: before first upload",
        game: imported,
        screen: "settings",
        sendLogs: true,
      },
      {
        id: "settings-logs-idle-sent",
        name: "Send anonymous logs on: idle after upload",
        game: imported,
        screen: "settings",
        sendLogs: true,
        lastLogSentAt: Date.UTC(2026, 10, 29, 20, 4, 0),
      },
      {
        id: "settings-log-sending",
        name: "Sending the session's log",
        game: imported,
        screen: "settings",
        logUpload: "sending",
      },
      {
        id: "settings-log-sent",
        name: "Log sent (for a few seconds)",
        game: imported,
        screen: "settings",
        logUpload: "sent",
      },
      {
        id: "settings-log-waiting",
        name: "Offline: logs waiting for connection",
        game: imported,
        screen: "settings",
        logUpload: { state: "waiting", count: 2 },
      },
      // Danger zone: the game's saves and settings (#535, #1300); its note names the VR settings only with a VR headset (settings-vr-custom, #1362).
      {
        id: "settings-delete-user-data",
        name: "Delete saves and settings pressed: confirming",
        game: imported,
        screen: "settings",
        press: ["Delete saves and settings"],
      },
      {
        id: "settings-user-data-deleted",
        name: "Saves and settings deleted",
        game: imported,
        screen: "settings",
        press: ["Delete saves and settings", "Delete"],
      },
      {
        id: "settings-user-data-not-deleted",
        name: "Delete pressed, but the performance log couldn't be deleted",
        game: imported,
        screen: "settings",
        log: { deleteFails: true },
        press: ["Delete saves and settings", "Delete"],
      },
      // Danger zone: the game files (#538).
      {
        id: "settings-delete-game",
        name: "Delete game files pressed: confirming",
        game: imported,
        screen: "settings",
        press: ["Delete game files"],
      },
      {
        id: "settings-delete-game-failed",
        name: "Delete pressed, but the game files couldn't be deleted",
        game: imported,
        screen: "settings",
        deleteGameFails: true,
        press: ["Delete game files", "Delete"],
      },
      { id: "settings-no-user-data", name: "No settings or saves stored", game: imported, screen: "settings", userData: false },
      {
        id: "settings-delete-game-no-user-data",
        name: "No settings or saves stored: Delete game files pressed, confirming",
        game: imported,
        screen: "settings",
        userData: false,
        press: ["Delete game files"],
      },
      { id: "settings-no-game", name: "No game files, settings or saves stored", game: fresh, screen: "settings" },
      { id: "settings-nothing-stored", name: "No game files, nothing stored", game: fresh, screen: "settings", userData: false },
    ],
  },
  {
    // The footer's Licences (#859), on every screen: Volya Engine's licence,
    // then the third-party notices, in the app (#854, #860).
    title: "Licences",
    states: [
      { id: "licences", name: "Volya Engine's licence, then the third-party notices (their first lines here; the screen scrolls through all)", game: imported, screen: "licences" },
      { id: "licences-loading", name: "Loading the licences", game: imported, screen: "licences", notices: "loading" },
      { id: "licences-failed", name: "The licences couldn't be read", game: imported, screen: "licences", notices: "failed" },
    ],
  },
  {
    title: "Problems",
    states: [
      { id: "start-failed", name: "Volya Engine couldn't start", startError: "the wasm module could not be compiled" },
    ],
  },
];

export const STATES = SECTIONS.flatMap((section) => section.states);

/** Devices: CSS size, safe-area insets, how input works, and whether the
 * board starts with it unticked (`hidden`). */
export const DEVICES = [
  { id: "desktop", name: "Desktop Chrome", width: 1280, height: 800, insets: { top: 0, right: 0, bottom: 0, left: 0 }, touch: false },
  { id: "iphone", name: "iPhone 17 Pro Max", width: 440, height: 956, insets: { top: 62, right: 0, bottom: 34, left: 0 }, touch: true },
  { id: "iphone-landscape", name: "iPhone 17 Pro Max · landscape", width: 956, height: 440, insets: { top: 0, right: 62, bottom: 21, left: 62 }, touch: true, hidden: true },
];
