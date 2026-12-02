// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

// Module worker for the platform suite: checks wasm in a module worker
// (`audio-worker.js`, `import-worker.js`) and `FileSystemSyncAccessHandle` in
// a worker (`io-worker.js`, `import-worker.js`).

// The app lives above `__test/` (which may be `__test/run/<id>/`). Imported
// lazily: `onmessage` must be set before any await, or early messages are lost.
const base = location.pathname.slice(0, location.pathname.indexOf("/__test/") + 1);
const engine = import(`${base}pkg/volya_engine_web.js`);

const ops = {
  async wasm() {
    const { default: init, call } = await engine;
    await init();
    return JSON.parse(await call("status", "{}"));
  },

  async opfs() {
    const root = await navigator.storage.getDirectory();
    const dir = await root.getDirectoryHandle("volya-engine", { create: true });
    const name = `test-${Date.now()}`;
    const file = await dir.getFileHandle(name, { create: true });
    const handle = await file.createSyncAccessHandle();
    try {
      const data = new TextEncoder().encode("volya");
      handle.write(data, { at: 0 });
      handle.flush();
      const back = new Uint8Array(handle.getSize());
      handle.read(back, { at: 0 });
      return new TextDecoder().decode(back);
    } finally {
      handle.close();
      await dir.removeEntry(name);
    }
  },

  // The steps of "OPFS writes within capacity, shrinks and flushes complete
  // while the page thread spins": each runs when the page stores its number in `GO` (the page then
  // spins until `DONE` holds it), and stores its time in milliseconds and its
  // number in `DONE`, and any error in `errors`. `DONE` is -1 once ready.
  async spinProbe({ shared }) {
    const ctrl = new Int32Array(shared, 0, 2);
    const times = new Float64Array(shared, 8);
    const root = await navigator.storage.getDirectory();
    const dir = await root.getDirectoryHandle("volya-engine", { create: true });
    const name = `spin-probe-${Date.now()}`;
    const mib = (n) => new Uint8Array(n * 1024 * 1024).fill(0x5a);
    let file = null;
    let handle = null;
    const steps = [
      () => {},
      async () => {
        file = await dir.getFileHandle(name, { create: true });
      },
      async () => {
        handle = await file.createSyncAccessHandle();
      },
      () => handle.write(new Uint8Array(4096).fill(1), { at: 0 }),
      () => handle.write(mib(4), { at: 4096 }),
      () => handle.truncate(16 * 1024 * 1024),
      () => handle.write(mib(1), { at: 8 * 1024 * 1024 }),
      () => handle.truncate(1024),
      () => handle.flush(),
      () => handle.close(),
      () => dir.removeEntry(name),
    ];
    const errors = [];
    Atomics.store(ctrl, 1, -1);
    for (let step = 1; step <= steps.length; step++) {
      Atomics.wait(ctrl, 0, step - 1);
      const start = performance.now();
      try {
        await steps[step - 1]();
      } catch (error) {
        errors[step] = `${error?.name}: ${error?.message}`;
      }
      times[step] = performance.now() - start;
      Atomics.store(ctrl, 1, step);
    }
    return { errors };
  },
};

onmessage = async ({ data }) => {
  try {
    postMessage({ ok: await ops[data.op](data) });
  } catch (error) {
    postMessage({ error: String(error?.message ?? error) });
  }
};
