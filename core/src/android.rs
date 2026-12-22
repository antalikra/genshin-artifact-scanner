//! JNI entry points, see `Native.kt`.

use std::sync::{Mutex, PoisonError};

use jni::JNIEnv;
use jni::objects::JClass;
use jni::sys::{jint, jstring};

use crate::engine::Engine;
use crate::tun::Tun;

static ENGINE: Mutex<Option<Engine>> = Mutex::new(None);

fn java_string(env: &JNIEnv, text: Option<String>) -> jstring {
    text.and_then(|text| env.new_string(text).ok())
        .map_or(std::ptr::null_mut(), |s| s.into_raw())
}

/// Takes ownership of `fd`. Returns an error message, or null on success.
#[unsafe(no_mangle)]
pub extern "system" fn Java_app_artifactscanner_Native_start(env: JNIEnv, _: JClass, fd: jint) -> jstring {
    // SAFETY: the service passes the result of `detachFd()`, which nothing else owns.
    let started = Engine::start(|| unsafe { Tun::from_raw_fd(fd) });
    let error = match started {
        Ok(engine) => {
            *ENGINE.lock().unwrap_or_else(PoisonError::into_inner) = Some(engine);
            None
        }
        Err(e) => Some(format!("{e:#}")),
    };
    java_string(&env, error)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_artifactscanner_Native_stop(_: JNIEnv, _: JClass) {
    if let Some(engine) = ENGINE.lock().unwrap_or_else(PoisonError::into_inner).as_mut() {
        engine.stop();
    }
}

/// Status as JSON, or null before the first scan.
#[unsafe(no_mangle)]
pub extern "system" fn Java_app_artifactscanner_Native_status(env: JNIEnv, _: JClass) -> jstring {
    let status = ENGINE.lock().unwrap_or_else(PoisonError::into_inner).as_ref().map(Engine::status);
    java_string(&env, status)
}

/// The GOOD document, or null if there is nothing to export yet.
#[unsafe(no_mangle)]
pub extern "system" fn Java_app_artifactscanner_Native_export(env: JNIEnv, _: JClass) -> jstring {
    let export = ENGINE.lock().unwrap_or_else(PoisonError::into_inner).as_ref().and_then(Engine::export);
    java_string(&env, export)
}
