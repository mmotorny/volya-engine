# Architecture

Decisions, their reasons, and where things live. Update the document an area's decision belongs to when it changes; track work in issues.

## Crates

Split only where a split buys compile-time isolation, a compiler-enforced boundary, or reuse outside the product; subsystems (AI, physics, A-Life, UI) are modules, not crates. Naming: AGENTS.md.

| Package | Contents | Why separate |
|---|---|---|
| `crates/volya-engine` | The platform-free product: composes the role crates into one engine (screens such as the startup sequence, the title menu, the loading screen and the level, driven by a clock and input, producing scenes the presenter turns into draw lists), save and load, the traits platforms implement (`SaveFiles`, `AudioOut`), and the test interface. | The product as one library every platform ships. |
| `crates/volya-engine-core` | Platform-free engine: the VFS trait, its native backend and the game-archive tree, configuration and the console, audio mixing and the sound rules, the offline simulation, collision and movement, the character, weather, lights, particles, zones. | Deterministic and headless-testable; cannot reach rendering or any platform. |
| `crates/volya-engine-ode` | The physics library build and runtime hooks: patched Open Dynamics Engine 0.5.0 core and 0.14 generated matrix routines, the x87 trigonometric emulation, the C run time's `rand`, the wasm32 C heap (`c_heap`), and the global solver lock. | Isolates the C++ build and ODE's arithmetic rules so core and format edits never rebuild or rerun the physics library tests. |
| `crates/volya-engine-odeharness` | Test support: the physics library comparison's scenarios and driver in C (docs/testing.md) over our physics library build, natively and for wasm32. | Keeps the scenarios out of the product's release build: linked only into the comparison's tests (`tests/odeharness`) and test builds of the web app. |
| `crates/volya-engine-render` | The WebGL 2 renderer over its GL layer (`gl.rs`): textures, video textures, the level's world, sky, particles, lights, GPU timing; draw lists to frames. | Keeps renderer rebuilds off the simulation's edit loop; keeps rendering out of simulation. |
| `crates/volya-engine-formats` | Parsers and decoders over `Read + Seek` or bytes, no I/O: the game's own formats (from clean specs) and the public ones it uses (DDS, Ogg Vorbis, Ogg Theora), the ETC2 encoder; the `volya-engine-db` tool. | Reused by tools; one home for clean-room provenance and game-data tests. |
| `crates/volya-engine-script` | The script runtime: vendored LuaJIT 1.0.3, our C library for wasm32, a thin safe Rust API, the loader of the game's scripts over core's VFS. | Keeps the C build and all `unsafe` FFI in one place; one home for the third-party source and its provenance. |
| `crates/volya-engine-installer` | GOG offline installer reader and extractor (Inno Setup headers, GOG parts). | Unrelated to the game; runs in the import worker; has its own CLI. |
| `platforms/web` | Crate `volya-engine-web` (wasm `cdylib`: page-thread runtime, shared-memory OPFS VFS client, workers, `<canvas>`) plus `static/` (HTML, JS, CSS, icons). The only package using `web-sys` but the render crate's GL layer (WebGL 2). | Platform packaging and APIs; compiles to nothing elsewhere. |

Dependencies point one way: `volya-engine-web` → `volya-engine` (and `formats`, `installer`; in test builds `odeharness`); `odeharness` → `ode`; `volya-engine` → `core`, `render`, `script`, `formats`; `script` → `core`; `core` → `ode`, `formats`; `render` → `formats`; `ode` has no crate dependencies. `core` and `render` never see each other; the installer is otherwise only a dev-dependency (game-data tests). Everything in `crates/` builds and tests natively. Tools live in `tools/`, each its own package run as `bazel run //tools/<tool>` (docs/architecture/build.md, Commands), over the dependency-free shared library `tools/common` (`volya-engine-common`): among them `devserver` (serves the app and the browser suites), `suite` (`volya-engine-suite`, the browser suites' and Simulator's runner over `devserver`), `winrunner` (`volya-engine-winrunner`, the Windows runners' builds, zips and releases), and `simdriver` (an XCUITest project outside the workspace, run by `//tools/sim`).

## Threads and workers

| Where | Runs |
|---|---|
| Page (`static/main.js`, the wasm build) | The app's own interface, input, the AudioContext, and the whole engine on one thread: VFS client (`io_ring`), loading, simulation, scripts, the sound system, rendering on `<canvas id="view">` through WebGL 2. |
| OPFS I/O worker (`static/io-worker.js`, plain JavaScript) | Holds the OPFS `FileSystemSyncAccessHandle`s, `.sav` snapshots and writable mirrors; serves synchronous I/O over `SharedArrayBuffer`, sleeping in `Atomics.wait`. |
| Audio worker (`static/audio-worker.js`, the same wasm build in its own instance) | Applies the sound system's mixer commands, decodes and mixes. |
| AudioWorklet (`static/audio-worklet.js`) | Plays the mixed frames. |
| Import worker (`static/import-worker.js`) | Unpacks the GOG installer into OPFS. |

## Main data flow

1. **Import, once**: the player picks the GOG installer; the import worker inflates every game file into OPFS as stored ([game-data.md](game-data.md)).
2. **Start**: `main.js` loads the wasm engine on `Window`, mounts `io-worker.js` and WebGL 2 on `<canvas id="view">`, connects audio, and when a game launches mounts the imported files read-only and reads the configuration and `user.ltx` ([web-platform.md](web-platform.md)).
3. **Each frame** on the page thread (`window.requestAnimationFrame`): queued input → the app's update (screens, the level: [simulation.md](simulation.md), [scripts.md](scripts.md)) → the sound system → mixer commands into a shared ring for the audio worker ([audio.md](audio.md)) → a scene → draw lists → the renderer → the canvas ([rendering.md](rendering.md)).
4. **Loading a level**: one loading stage per frame, reading the game's original formats synchronously from OPFS over `io_ring`, then the level's textures and geometry prepared on the GPU before the level shows ([rendering.md](rendering.md#level-preparation)).

## Documents

- [web-platform.md](web-platform.md): threads and workers, synchronous I/O over `SharedArrayBuffer`, the page, the hidden page, browser zoom, hosting, isolation, the service worker and updates, the UX audit page.
- [game-data.md](game-data.md): bringing the installer, import, original formats, storage.
- [rendering.md](rendering.md): WebGL 2, textures and ETC2, level preparation, the video mode, the world, objects, colour and video.
- [audio.md](audio.md): the workers' split, the shared-memory transport, decoding, positional playback, the level's sounds, footsteps.
- [simulation.md](simulation.md): the offline simulation, collision and movement, the character, particles, zones, lights, torches.
- [scripts.md](scripts.md): the LuaJIT runtime, its build and the script loader.
- [input.md](input.md): input forwarding, trackpad emulation where the cursor shows, the level's controls, text entry, full screen.
- [screens.md](screens.md): fatal errors, settings, the menu during a game, saved games, the inventory screen, the PDA window.
- [diagnostics.md](diagnostics.md): the diagnostic log.
- [memory.md](memory.md): memory by lifetime and owner, the one-heap design, GPU ownership and release, the migration.
- [build.md](build.md): Bazel: sharing across worktrees, Rust and crates, build scripts, the web app, checks, tests and their tags, commands, Cargo and editors, measurements.
- [vr.md](vr.md): WebXR (`immersive-vr`) over the page-thread engine: targets, session lifecycle, stereo rendering, 6DoF camera and locomotion, world-space UI and audio.
- Testing: [docs/testing.md](../testing.md).
