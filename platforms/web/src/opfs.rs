// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! Origin Private File System helpers for the import worker
//! (`static/import-worker.js`, [`crate::import`]), plus [`NAMESPACE`] and
//! [`sleep`] shared across contexts. Engine VFS and user-data I/O on `Window`
//! go through [`crate::io_ring`] and `static/io-worker.js` instead.

use js_sys::Reflect;
use volya_engine::core::vfs::normalize;
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::JsFuture;
use web_sys::{
    FileSystemDirectoryHandle, FileSystemFileHandle, FileSystemGetDirectoryOptions,
    FileSystemGetFileOptions, FileSystemReadWriteOptions, FileSystemSyncAccessHandle,
    WorkerGlobalScope,
};

/// Every file the engine stores lives under this OPFS directory: the
/// github.io origin is shared with unrelated sites (docs/architecture/web-platform.md).
pub const NAMESPACE: &str = "volya-engine";

/// The engine's OPFS namespace directory, created if needed (worker-only).
pub async fn namespace() -> Result<FileSystemDirectoryHandle, JsValue> {
    let scope: WorkerGlobalScope = js_sys::global().dyn_into()?;
    let root: FileSystemDirectoryHandle =
        JsFuture::from(scope.navigator().storage().get_directory())
            .await?
            .dyn_into()?;
    subdir(&root, NAMESPACE, true).await
}

/// Resolves after `ms` milliseconds on either `Window` or a worker.
pub async fn sleep(ms: i32) -> Result<(), JsValue> {
    let set_timeout: js_sys::Function =
        Reflect::get(&js_sys::global(), &"setTimeout".into())?.dyn_into()?;
    let promise = js_sys::Promise::new(&mut |resolve, _| {
        let _ = set_timeout.call2(&JsValue::UNDEFINED, &resolve, &ms.into());
    });
    JsFuture::from(promise).await.map(drop)
}

/// Creates (or opens) directory `name` in `dir`.
pub async fn create_dir(
    dir: &FileSystemDirectoryHandle,
    name: &str,
) -> Result<FileSystemDirectoryHandle, JsValue> {
    subdir(dir, name, true).await
}

async fn subdir(
    dir: &FileSystemDirectoryHandle,
    name: &str,
    create: bool,
) -> Result<FileSystemDirectoryHandle, JsValue> {
    let options = FileSystemGetDirectoryOptions::new();
    options.set_create(create);
    JsFuture::from(dir.get_directory_handle_with_options(name, &options))
        .await?
        .dyn_into()
}

/// Opens `path` under `root` for synchronous access in the import worker,
/// creating it and its directories as needed. The caller must close the handle.
pub async fn open_sync(
    root: &FileSystemDirectoryHandle,
    path: &str,
) -> Result<FileSystemSyncAccessHandle, JsValue> {
    let path = normalize(path).map_err(|e| JsValue::from_str(&e.to_string()))?;
    let (dirs, name) = path.rsplit_once('/').unwrap_or(("", &path));
    let mut dir = root.clone();
    for part in dirs.split('/').filter(|p| !p.is_empty()) {
        dir = subdir(&dir, part, true).await?;
    }
    let options = FileSystemGetFileOptions::new();
    options.set_create(true);
    let file: FileSystemFileHandle =
        JsFuture::from(dir.get_file_handle_with_options(name, &options))
            .await?
            .dyn_into()?;
    JsFuture::from(file.create_sync_access_handle())
        .await?
        .dyn_into()
}

/// Reads the whole file `name` in `dir`, or `None` if it doesn't exist (worker-only).
pub async fn read_file(
    dir: &FileSystemDirectoryHandle,
    name: &str,
) -> Result<Option<Vec<u8>>, JsValue> {
    let Ok(file) = JsFuture::from(dir.get_file_handle(name)).await else {
        return Ok(None);
    };
    let file: FileSystemFileHandle = file.dyn_into()?;
    let handle: FileSystemSyncAccessHandle = JsFuture::from(file.create_sync_access_handle())
        .await?
        .dyn_into()?;
    let at = FileSystemReadWriteOptions::new();
    at.set_at(0.0);
    let result = handle.get_size().and_then(|size| {
        let mut data = vec![0u8; size as usize];
        handle
            .read_with_u8_array_and_options(&mut data, &at)
            .map(|_| data)
    });
    handle.close();
    result.map(Some)
}

/// Writes `data` to `path` under `root`, creating directories as needed (worker-only).
pub async fn write_file(
    root: &FileSystemDirectoryHandle,
    path: &str,
    data: &[u8],
) -> Result<(), JsValue> {
    let handle = open_sync(root, path).await?;
    let at = FileSystemReadWriteOptions::new();
    at.set_at(0.0);
    let result = handle
        .write_with_u8_array_and_options(data, &at)
        .and_then(|_| handle.truncate_with_f64(data.len() as f64))
        .and_then(|_| handle.flush());
    handle.close();
    result
}
