package dev.remotouch;

import android.Manifest;
import android.app.NativeActivity;
import android.content.ClipData;
import android.content.ClipboardManager;
import android.content.Intent;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.provider.Settings;
import android.view.HapticFeedbackConstants;
import android.view.WindowManager;
import android.window.OnBackInvokedDispatcher;

/**
 * The platform's NativeActivity, which loads libremotouch_android.so,
 * plus what Rust asks of Android through JNI (crates/android/src/java.rs):
 * every public method here is called from native code, on Slint's
 * thread, and posts to the UI thread what must run there.
 *
 * <p>Three calls go the other way, registered by Rust at startup:
 * a scanned code, a refused camera, and Back.
 */
public class RemotouchActivity extends NativeActivity {
    static final int CAMERA_REQUEST = 1;

    static native void nativeScanned(String text);

    static native void nativeCameraDenied();

    static native void nativeBack();

    private Scanner scanner;

    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        scanner = new Scanner(this);
        if (Build.VERSION.SDK_INT >= 33) {
            getOnBackInvokedDispatcher().registerOnBackInvokedCallback(
                    OnBackInvokedDispatcher.PRIORITY_DEFAULT, RemotouchActivity::back);
        }
    }

    /** Back before Android 13: the key Slint did not use comes here. */
    @Override
    @SuppressWarnings("deprecation")
    public void onBackPressed() {
        back();
    }

    @Override
    protected void onPause() {
        super.onPause();
        scanner.pause();
    }

    @Override
    protected void onResume() {
        super.onResume();
        scanner.resume();
    }

    @Override
    public void onRequestPermissionsResult(int requestCode, String[] permissions, int[] results) {
        super.onRequestPermissionsResult(requestCode, permissions, results);
        if (requestCode == CAMERA_REQUEST) {
            scanner.permissionResult(results.length > 0 && results[0] == 0);
        }
    }

    // ── Java → Rust ──────────────────────────────────────────────────
    // Before Rust has registered the natives (the first moments of a
    // launch) a call would throw: it is dropped instead.

    static void back() {
        try {
            nativeBack();
        } catch (UnsatisfiedLinkError e) {
            // Not running yet.
        }
    }

    static void scanned(String text) {
        try {
            nativeScanned(text);
        } catch (UnsatisfiedLinkError e) {
            // Not running yet.
        }
    }

    static void cameraDenied() {
        try {
            nativeCameraDenied();
        } catch (UnsatisfiedLinkError e) {
            // Not running yet.
        }
    }

    // ── Rust → Java ──────────────────────────────────────────────────

    /** The phone's name, its maker and model, the Android version: one per line. */
    public String deviceInfo() {
        String model = Build.MODEL == null ? "Android" : Build.MODEL;
        String maker = Build.MANUFACTURER;
        if (maker != null && !maker.isEmpty()
                && !model.toLowerCase().startsWith(maker.toLowerCase())) {
            model = Character.toUpperCase(maker.charAt(0)) + maker.substring(1) + " " + model;
        }
        String name = null;
        try {
            name = Settings.Global.getString(getContentResolver(), Settings.Global.DEVICE_NAME);
        } catch (RuntimeException e) {
            // Some makers hide it.
        }
        if (name == null || name.trim().isEmpty()) {
            name = model;
        }
        return oneLine(name) + "\n" + oneLine(model) + "\n" + oneLine(Build.VERSION.RELEASE);
    }

    private static String oneLine(String s) {
        return s == null ? "" : s.replace('\n', ' ').trim();
    }

    /** 0 a tap, 1 a long press, 2 a tick. Follows the system's touch feedback setting. */
    public void haptic(final int kind) {
        final int feedback = kind == 1 ? HapticFeedbackConstants.LONG_PRESS
                : kind == 2 ? HapticFeedbackConstants.CLOCK_TICK
                : HapticFeedbackConstants.KEYBOARD_TAP;
        runOnUiThread(() -> getWindow().getDecorView().performHapticFeedback(feedback));
    }

    public void keepScreenOn(final boolean on) {
        runOnUiThread(() -> {
            if (on) {
                getWindow().addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
            } else {
                getWindow().clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
            }
        });
    }

    /** The clipboard's text, empty when there is none. */
    public String clipboardText() {
        ClipboardManager clipboard = getSystemService(ClipboardManager.class);
        if (clipboard == null) {
            return "";
        }
        ClipData clip = clipboard.getPrimaryClip();
        if (clip == null || clip.getItemCount() == 0) {
            return "";
        }
        CharSequence text = clip.getItemAt(0).coerceToText(this);
        return text == null ? "" : text.toString();
    }

    /** This app's page in the system settings, where the camera can be allowed. */
    public void openAppSettings() {
        runOnUiThread(() -> {
            Intent intent = new Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS,
                    Uri.fromParts("package", getPackageName(), null));
            intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
            startActivity(intent);
        });
    }

    /** Back on the first page: the app goes home and stays alive behind. */
    public void goHome() {
        runOnUiThread(() -> moveTaskToBack(true));
    }

    /** The camera over this rectangle, in Slint's logical pixels. */
    public void showScanner(final float x, final float y, final float width, final float height) {
        runOnUiThread(() -> scanner.show(x, y, width, height));
    }

    public void hideScanner() {
        runOnUiThread(() -> scanner.hide());
    }

    boolean hasCamera() {
        return checkSelfPermission(Manifest.permission.CAMERA) == 0;
    }

    void askCamera() {
        requestPermissions(new String[] {Manifest.permission.CAMERA}, CAMERA_REQUEST);
    }
}
