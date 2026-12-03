//! The Rust → Java calls, all to `RemotouchActivity`
//! (`android/app/src/main/java/dev/remotouch/`), and the three Java →
//! Rust callbacks it makes. Through the `jni` crate on whatever thread
//! asks (jni 0.22: `attach_current_thread` takes a closure, `jni_str!`
//! and `jni_sig!` name methods and signatures). Adapted from baucord's.
//!
//! The Activity comes from `AndroidApp`, not `ndk-context`, which holds
//! the Application: our methods are on the Activity.

use std::ffi::c_void;
use std::sync::OnceLock;

use jni::errors::{LogErrorAndDefault, Result as JniResult};
use jni::objects::{JClass, JObject, JString, JValue};
use jni::sys::jobject;
use jni::{Env, JavaVM};

/// The `JavaVM` and the Activity (a global reference android-activity
/// keeps for the life of the process), as addresses.
static ACTIVITY: OnceLock<(usize, usize)> = OnceLock::new();

/// Remember the Activity for every later call; first thing in
/// `android_main`.
pub fn init(vm: *mut c_void, activity: *mut c_void) {
    let _ = ACTIVITY.set((vm as usize, activity as usize));
}

/// Run `f` with a JNI environment and the Activity.
fn with_activity<R>(
    f: impl for<'j> FnOnce(&mut Env<'j>, &JObject<'j>) -> JniResult<R>,
) -> JniResult<R> {
    let Some((vm_raw, activity_raw)) = ACTIVITY.get().copied() else {
        return Err(jni::errors::Error::NullPtr(
            "the Activity: java::init has not run",
        ));
    };
    // SAFETY: the process's JavaVM (android-activity's); `from_raw`
    // only wraps it.
    let vm = unsafe { JavaVM::from_raw(vm_raw as *mut jni::sys::JavaVM) };
    vm.attach_current_thread(|env: &mut Env<'_>| {
        // SAFETY: a global reference android-activity keeps alive while
        // the process runs; wrapped, not owned.
        let activity = unsafe { JObject::from_raw(env, activity_raw as jobject) };
        f(env, &activity)
    })
}

/// `deviceInfo()`: the phone's name, its maker and model, and the
/// Android version, one per line.
///
/// # Errors
/// Any JNI failure, as text.
pub fn device_info() -> Result<(String, String, String), String> {
    let text = with_activity(|env, activity| {
        let out = env
            .call_method(
                activity,
                jni::jni_str!("deviceInfo"),
                jni::jni_sig!("()Ljava/lang/String;"),
                &[],
            )?
            .l()?;
        let out = env.cast_local::<JString>(out)?;
        out.try_to_string(env)
    })
    .map_err(|e| e.to_string())?;
    let mut lines = text.lines().map(str::to_string);
    Ok((
        lines.next().unwrap_or_default(),
        lines.next().unwrap_or_default(),
        lines.next().unwrap_or_default(),
    ))
}

/// `haptic(kind)`: 0 a tap, 1 a long press, 2 a tick.
///
/// # Errors
/// Any JNI failure, as text.
pub fn haptic(kind: i32) -> Result<(), String> {
    call_void(
        jni::jni_str!("haptic"),
        jni::jni_sig!("(I)V"),
        &[JValue::Int(kind)],
    )
}

/// `keepScreenOn(on)`.
///
/// # Errors
/// Any JNI failure, as text.
pub fn keep_screen_on(on: bool) -> Result<(), String> {
    call_void(
        jni::jni_str!("keepScreenOn"),
        jni::jni_sig!("(Z)V"),
        &[JValue::Bool(on)],
    )
}

/// `showScanner(x, y, w, h)`: the camera at this rectangle, in Slint's
/// logical pixels (the Activity scales them).
///
/// # Errors
/// Any JNI failure, as text.
pub fn show_scanner(x: f32, y: f32, width: f32, height: f32) -> Result<(), String> {
    call_void(
        jni::jni_str!("showScanner"),
        jni::jni_sig!("(FFFF)V"),
        &[
            JValue::Float(x),
            JValue::Float(y),
            JValue::Float(width),
            JValue::Float(height),
        ],
    )
}

/// `hideScanner()`.
///
/// # Errors
/// Any JNI failure, as text.
pub fn hide_scanner() -> Result<(), String> {
    call_void(jni::jni_str!("hideScanner"), jni::jni_sig!("()V"), &[])
}

/// `openAppSettings()`: this app's page in the system settings.
///
/// # Errors
/// Any JNI failure, as text.
pub fn open_app_settings() -> Result<(), String> {
    call_void(jni::jni_str!("openAppSettings"), jni::jni_sig!("()V"), &[])
}

/// `goHome()`: Back on the first page; the app stays alive behind.
///
/// # Errors
/// Any JNI failure, as text.
pub fn go_home() -> Result<(), String> {
    call_void(jni::jni_str!("goHome"), jni::jni_sig!("()V"), &[])
}

/// `clipboardText()`: the clipboard's text, empty when there is none.
///
/// # Errors
/// Any JNI failure, as text.
pub fn clipboard_text() -> Result<String, String> {
    with_activity(|env, activity| {
        let out = env
            .call_method(
                activity,
                jni::jni_str!("clipboardText"),
                jni::jni_sig!("()Ljava/lang/String;"),
                &[],
            )?
            .l()?;
        let out = env.cast_local::<JString>(out)?;
        out.try_to_string(env)
    })
    .map_err(|e| e.to_string())
}

/// An Activity method that answers nothing.
fn call_void<N, S>(name: N, sig: S, args: &[JValue<'_>]) -> Result<(), String>
where
    N: AsRef<jni::strings::JNIStr>,
    S: AsRef<jni::signature::MethodSignature<'static, 'static>>,
{
    with_activity(|env, activity| {
        env.call_method(activity, &name, &sig, args)?;
        Ok(())
    })
    .map_err(|e| e.to_string())
}

// ── Java → Rust ─────────────────────────────────────────────────────────
// Registered rather than exported by name: NativeActivity loads this
// library itself, so the Activity's class loader would not find a
// `Java_…` symbol in it. Each hops to Slint's thread, where the UI is.

/// `nativeScanned(String text)`: the camera read a code.
const SCANNED: jni::NativeMethod = jni::native_method! {
    static fn native_scanned(text: JString),
    fn = scanned,
    error_policy = LogErrorAndDefault,
};

// The JNI signature hands the string over by value.
#[allow(clippy::needless_pass_by_value)]
fn scanned<'local>(
    env: &mut Env<'local>,
    _class: JClass<'local>,
    text: JString<'local>,
) -> JniResult<()> {
    if text.is_null() {
        return Ok(());
    }
    let text = text.try_to_string(env)?;
    on_ui(move || remote_ui::scanned(&text));
    Ok(())
}

/// `nativeCameraDenied()`: the camera permission was refused.
const CAMERA_DENIED: jni::NativeMethod = jni::native_method! {
    static fn native_camera_denied(),
    fn = camera_denied,
    error_policy = LogErrorAndDefault,
};

// The JNI signature hands the class over by value; `native_method!`
// takes a JNI result.
#[allow(clippy::needless_pass_by_value, clippy::unnecessary_wraps)]
fn camera_denied<'local>(_env: &mut Env<'local>, _class: JClass<'local>) -> JniResult<()> {
    on_ui(remote_ui::camera_denied);
    Ok(())
}

/// `nativeBack()`: the system's Back. On the first page it sends the
/// app home rather than ending it.
const BACK: jni::NativeMethod = jni::native_method! {
    static fn native_back(),
    fn = back,
    error_policy = LogErrorAndDefault,
};

// The JNI signature hands the class over by value; `native_method!`
// takes a JNI result.
#[allow(clippy::needless_pass_by_value, clippy::unnecessary_wraps)]
fn back<'local>(_env: &mut Env<'local>, _class: JClass<'local>) -> JniResult<()> {
    on_ui(|| {
        if !remote_ui::back()
            && let Err(e) = go_home()
        {
            log::warn!("back: {e}");
        }
    });
    Ok(())
}

fn on_ui(f: impl FnOnce() + Send + 'static) {
    if let Err(e) = slint::invoke_from_event_loop(f) {
        log::warn!("the UI is gone: {e}");
    }
}

/// Bind the callbacks on the running Activity's class.
///
/// # Errors
/// The Activity is not a `RemotouchActivity`, or any JNI failure.
pub fn register_natives() -> Result<(), String> {
    with_activity(|env, activity| {
        let class = env.get_object_class(activity)?;
        // SAFETY: all three are built by `native_method!`, which checks
        // each Rust function against its declared static signature.
        unsafe { env.register_native_methods(&class, &[SCANNED, CAMERA_DENIED, BACK]) }
    })
    .map_err(|e| e.to_string())
}
