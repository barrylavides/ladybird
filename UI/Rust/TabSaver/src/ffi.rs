/*
 * Copyright (c) 2026-present, the Ladybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

use crate::protocol::{handle_collapse_tabs, handle_webui_message};
use crate::store::TabSaverStore;
use std::ffi::{CStr, CString, c_char};
use std::sync::Mutex;

pub struct TabSaverHandle {
    store: Mutex<TabSaverStore>,
}

fn c_str_to_str<'a>(ptr: *const c_char) -> &'a str {
    if ptr.is_null() {
        return "";
    }
    // SAFETY: Caller passes a valid null-terminated UTF-8 C string for the duration of the FFI call.
    unsafe { CStr::from_ptr(ptr) }.to_str().unwrap_or("")
}

fn string_to_c_ptr(value: String) -> *mut c_char {
    CString::new(value)
        .unwrap_or_else(|_| CString::new(r#"{"error":"NUL byte in response"}"#).expect("valid fallback"))
        .into_raw()
}

/// # Safety
/// `data_dir` must be a valid null-terminated UTF-8 C string pointing to Ladybird's data directory.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tab_saver_create(data_dir: *const c_char) -> *mut TabSaverHandle {
    let dir = c_str_to_str(data_dir);
    let store = TabSaverStore::open(dir);
    Box::into_raw(Box::new(TabSaverHandle {
        store: Mutex::new(store),
    }))
}

/// # Safety
/// `handle` must be a pointer returned by `tab_saver_create` (or null), and must not be used after this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tab_saver_destroy(handle: *mut TabSaverHandle) {
    if !handle.is_null() {
        // SAFETY: `handle` was allocated by `Box::into_raw` in `tab_saver_create`.
        drop(unsafe { Box::from_raw(handle) });
    }
}

/// # Safety
/// `handle` must be a valid pointer from `tab_saver_create`; `tabs_json` must be a valid null-terminated UTF-8 string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tab_saver_collapse_tabs(
    handle: *mut TabSaverHandle,
    tabs_json: *const c_char,
) -> *mut c_char {
    if handle.is_null() {
        return string_to_c_ptr(r#"{"error":"Null TabSaver handle"}"#.to_owned());
    }
    // SAFETY: Caller guarantees `handle` is live for this call.
    let handle_ref = unsafe { &*handle };
    let Ok(mut store) = handle_ref.store.lock() else {
        return string_to_c_ptr(r#"{"error":"TabSaver lock poisoned"}"#.to_owned());
    };
    let response = handle_collapse_tabs(&mut store, c_str_to_str(tabs_json));
    let serialized = serde_json::to_string(&response).unwrap_or_else(|_| "{}".to_owned());
    string_to_c_ptr(serialized)
}

/// # Safety
/// `handle` must be a valid pointer from `tab_saver_create`; `name` and `data_json` must be valid null-terminated UTF-8 strings.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tab_saver_handle_message(
    handle: *mut TabSaverHandle,
    name: *const c_char,
    data_json: *const c_char,
) -> *mut c_char {
    if handle.is_null() {
        return string_to_c_ptr(r#"{"error":"Null TabSaver handle"}"#.to_owned());
    }
    // SAFETY: Caller guarantees `handle` is live for this call.
    let handle_ref = unsafe { &*handle };
    let Ok(mut store) = handle_ref.store.lock() else {
        return string_to_c_ptr(r#"{"error":"TabSaver lock poisoned"}"#.to_owned());
    };
    let response = handle_webui_message(&mut store, c_str_to_str(name), c_str_to_str(data_json));
    let serialized = serde_json::to_string(&response).unwrap_or_else(|_| "{}".to_owned());
    string_to_c_ptr(serialized)
}

/// # Safety
/// `ptr` must be a pointer previously returned by `tab_saver_collapse_tabs` or `tab_saver_handle_message` (or null).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tab_saver_free_string(ptr: *mut c_char) {
    if !ptr.is_null() {
        // SAFETY: `ptr` was created via `CString::into_raw` in this crate.
        drop(unsafe { CString::from_raw(ptr) });
    }
}
