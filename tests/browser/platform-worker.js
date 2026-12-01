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
};

onmessage = async ({ data }) => {
  try {
    postMessage({ ok: await ops[data.op](data) });
  } catch (error) {
    postMessage({ error: String(error?.message ?? error) });
  }
};
