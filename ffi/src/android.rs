//! Android: cpal's AAudio backend asks Java's AudioManager for details through `ndk_context`, which a Unity app
//! never initializes. Unity loads plugin libraries through Java, which calls `JNI_OnLoad`: hand the VM and the
//! application context over there.

use std::ffi::c_void;
use std::ptr::null_mut;

use jni_sys::{JNI_ERR, JNI_OK, JNI_VERSION_1_6, JNIEnv, JavaVM, jint};

/// # Safety
/// Called by the Android runtime with a valid VM.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn JNI_OnLoad(vm: *mut JavaVM, _reserved: *mut c_void) -> jint {
    // SAFETY: the VM and the env it gives are valid for this call; every function used is in JNI 1.6.
    unsafe {
        let mut env: *mut JNIEnv = null_mut();
        if ((**vm).GetEnv.unwrap())(vm, (&mut env as *mut *mut JNIEnv).cast(), JNI_VERSION_1_6) != JNI_OK {
            return JNI_ERR;
        }
        let f = &**env;
        let class = (f.FindClass.unwrap())(env, c"android/app/ActivityThread".as_ptr());
        let method = if class.is_null() {
            null_mut()
        } else {
            (f.GetStaticMethodID.unwrap())(env, class, c"currentApplication".as_ptr(), c"()Landroid/app/Application;".as_ptr())
        };
        let app = if method.is_null() { null_mut() } else { (f.CallStaticObjectMethodA.unwrap())(env, class, method, std::ptr::null()) };
        if (f.ExceptionCheck.unwrap())(env) != 0 {
            (f.ExceptionClear.unwrap())(env);
        }
        if !app.is_null() {
            ndk_context::initialize_android_context(vm.cast(), (f.NewGlobalRef.unwrap())(env, app).cast());
        }
    }
    JNI_VERSION_1_6
}
