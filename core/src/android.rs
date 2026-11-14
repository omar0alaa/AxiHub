//! Android glue that is not part of the UniFFI interface.
//!
//! iroh's DNS resolver reads the system DNS servers through JNI (Android has no resolv.conf).
//! Without a JVM context it catches a panic and falls back to public resolvers (Cloudflare,
//! Google, Quad9), which fails on networks that block them (spike S2, finding 2). This plain JNI
//! function lets the app pass its application context once, before `AxiHub.start`:
//!
//! ```kotlin
//! package dev.axihub.core
//! object NativeInit { @JvmStatic external fun installContext(context: android.content.Context) }
//! // System.loadLibrary("axihub_core"); NativeInit.installContext(applicationContext)
//! ```
//!
//! It is not a UniFFI function because JNA, which UniFFI's Kotlin bindings use, never calls
//! `JNI_OnLoad` and cannot pass a `JNIEnv`.

use std::ffi::c_void;

use jni_sys::{JNIEnv, JavaVM, jclass, jobject};

/// # Safety
/// Called by the JVM with a valid `env` and a local reference to a `Context`.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_dev_axihub_core_NativeInit_installContext(
    env: *mut JNIEnv,
    _class: jclass,
    context: jobject,
) {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| unsafe {
        let fns = &**env;
        let mut vm: *mut JavaVM = std::ptr::null_mut();
        let Some(get_vm) = fns.GetJavaVM else { return };
        if get_vm(env, &mut vm) != 0 || vm.is_null() {
            return;
        }
        // A global reference stays valid for the life of the process, as ndk_context requires.
        let Some(new_global) = fns.NewGlobalRef else { return };
        let global = new_global(env, context);
        iroh_dns::install_android_jni_context(vm as *mut c_void, global as *mut c_void);
    });
}
