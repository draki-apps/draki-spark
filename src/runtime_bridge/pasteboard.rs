#![allow(unused_imports)]
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use anyhow::Context;
use draki_plugin_clipboard::{ClipboardPlugin, DummyClipboardListener, SystemClipboard};
use draki_plugin_opener::OpenerPlugin;
use draki_runtime::{AppHandle, WindowCommand};
use spark_core::file_buffer::{self, BufferToggle, FileBuffer};
use spark_core::system::execute_system_command;
use spark_core::{
    ActiveContext, AsyncPluginProvider, ClipboardStore, ContextProviderRegistry, FilePreview,
    FrontmostAppRef, HotkeySetupManager, ItemAction, ItemControl, ItemKind, PluginActionOutcome,
    PluginHotkeyBinding, PluginHotkeyStore, QueryResponse, SearchItem, SparkEngine,
    SpotlightConflictStatus, SummonContext, TaskScope, TriggerBadge, detect_summon_context,
    preview_path_page_async,
};
use spark_plugin_host::WasmPluginHost;
use tokio_util::sync::CancellationToken;

use crate::plugin_hub::PluginHub;

use super::activate::*;
use super::browse::*;
use super::buffer::*;
use super::catalog::*;
use super::clipboard::*;
use super::launcher::*;
use super::mapping::*;
use super::plugin_actions::*;
use super::preview::*;
use super::runtime::*;
use super::search::*;
use super::summon::*;
use super::triggers::*;
use super::types::*;
use super::{commit_after_debounce, debounce_delay_for_query, supersede_debounce};

#[cfg(target_os = "macos")]
pub(in crate::runtime_bridge) mod macos_pasteboard {
    use std::ffi::{c_char, c_void};

    #[link(name = "objc", kind = "dylib")]
    unsafe extern "C" {
        fn objc_getClass(name: *const c_char) -> *mut c_void;
        fn sel_registerName(name: *const c_char) -> *const c_void;
        fn objc_msgSend();
        fn objc_autoreleasePoolPush() -> *mut c_void;
        fn objc_autoreleasePoolPop(pool: *mut c_void);
    }

    #[link(name = "System", kind = "dylib")]
    unsafe extern "C" {
        fn pthread_main_np() -> i32;
        #[cfg_attr(test, allow(dead_code))]
        static _dispatch_main_q: c_void;
        #[cfg_attr(test, allow(dead_code))]
        fn dispatch_sync_f(
            queue: *mut c_void,
            context: *mut c_void,
            work: unsafe extern "C" fn(*mut c_void),
        );
    }

    pub(in crate::runtime_bridge) fn change_count() -> Option<isize> {
        unsafe {
            if pthread_main_np() != 0 {
                return read_change_count();
            }
        }
        #[cfg(test)]
        {
            None
        }
        #[cfg(not(test))]
        unsafe {
            let mut slot: Option<isize> = None;
            let queue: *mut c_void = std::ptr::addr_of!(_dispatch_main_q).cast_mut().cast();
            dispatch_sync_f(queue, (&mut slot as *mut Option<isize>).cast(), on_main);
            slot
        }
    }

    #[cfg(not(test))]
    unsafe extern "C" fn on_main(context: *mut c_void) {
        if context.is_null() {
            return;
        }
        unsafe {
            let slot = &mut *context.cast::<Option<isize>>();
            *slot = read_change_count();
        }
    }

    fn read_change_count() -> Option<isize> {
        unsafe {
            let pool = objc_autoreleasePoolPush();
            let count = read_change_count_in_pool();
            if !pool.is_null() {
                objc_autoreleasePoolPop(pool);
            }
            count
        }
    }

    unsafe fn read_change_count_in_pool() -> Option<isize> {
        unsafe {
            let class = objc_getClass(c"NSPasteboard".as_ptr());
            if class.is_null() {
                return None;
            }
            let pasteboard = send0(class, sel(c"generalPasteboard"));
            if pasteboard.is_null() {
                return None;
            }
            Some(send0_isize(pasteboard, sel(c"changeCount")))
        }
    }

    fn sel(name: &std::ffi::CStr) -> *const c_void {
        unsafe { sel_registerName(name.as_ptr()) }
    }

    unsafe fn send0(recv: *mut c_void, selector: *const c_void) -> *mut c_void {
        unsafe {
            type Msg = unsafe extern "C" fn(*mut c_void, *const c_void) -> *mut c_void;
            let msg: Msg = std::mem::transmute(objc_msgSend as *const ());
            msg(recv, selector)
        }
    }

    unsafe fn send0_isize(recv: *mut c_void, selector: *const c_void) -> isize {
        unsafe {
            type Msg = unsafe extern "C" fn(*mut c_void, *const c_void) -> isize;
            let msg: Msg = std::mem::transmute(objc_msgSend as *const ());
            msg(recv, selector)
        }
    }
}
