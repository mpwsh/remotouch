package dev.remotouch;

import android.graphics.Outline;
import android.view.Gravity;
import android.view.View;
import android.view.ViewOutlineProvider;
import android.widget.PopupWindow;

import androidx.annotation.NonNull;
import androidx.camera.core.CameraSelector;
import androidx.camera.core.ImageAnalysis;
import androidx.camera.mlkit.vision.MlKitAnalyzer;
import androidx.camera.view.LifecycleCameraController;
import androidx.camera.view.PreviewView;
import androidx.lifecycle.Lifecycle;
import androidx.lifecycle.LifecycleOwner;
import androidx.lifecycle.LifecycleRegistry;

import com.google.mlkit.vision.barcode.BarcodeScanner;
import com.google.mlkit.vision.barcode.BarcodeScannerOptions;
import com.google.mlkit.vision.barcode.BarcodeScanning;
import com.google.mlkit.vision.barcode.common.Barcode;

import java.util.Collections;
import java.util.List;
import java.util.concurrent.Executor;

/**
 * The QR scanner: the back camera in a window of its own laid over the
 * Slint page, exactly where the page draws its finder, reading codes
 * with ML Kit. A window of its own because NativeActivity's surface is
 * Slint's: views in the Activity's own window are never drawn (Slint's
 * text handles use the same kind of popup). Touches pass through it.
 *
 * <p>The camera runs while the finder is wanted, the Activity is in the
 * foreground and the camera is allowed. Its lifecycle is this object's
 * own, since NativeActivity has none for CameraX to follow. UI thread
 * only.
 */
final class Scanner implements LifecycleOwner {
    /** The finder's corner radius in the UI (Theme.radius-xl). */
    private static final float CORNER_DP = 24f;

    private final RemotouchActivity activity;
    private final LifecycleRegistry lifecycle;

    private PopupWindow popup;
    private LifecycleCameraController controller;
    private BarcodeScanner reader;

    /** Where the page wants the camera (x, y, width, height); null: nowhere. */
    private float[] wanted;
    private boolean paused;
    private boolean asking;
    /** The last code read, so a code held in view is reported once. */
    private String last;

    Scanner(RemotouchActivity activity) {
        this.activity = activity;
        lifecycle = new LifecycleRegistry(this);
        lifecycle.setCurrentState(Lifecycle.State.CREATED);
    }

    @NonNull
    @Override
    public Lifecycle getLifecycle() {
        return lifecycle;
    }

    void show(float x, float y, float width, float height) {
        wanted = new float[] {x, y, width, height};
        if (!activity.hasCamera()) {
            if (!asking) {
                asking = true;
                activity.askCamera();
            }
            return;
        }
        place();
    }

    void hide() {
        wanted = null;
        last = null;
        stop();
    }

    void pause() {
        paused = true;
        stop();
    }

    void resume() {
        paused = false;
        if (wanted != null && activity.hasCamera()) {
            place();
        }
    }

    void permissionResult(boolean granted) {
        asking = false;
        if (granted) {
            if (wanted != null) {
                place();
            }
        } else {
            RemotouchActivity.cameraDenied();
        }
    }

    private void place() {
        if (paused || wanted == null) {
            return;
        }
        float density = activity.getResources().getDisplayMetrics().density;
        int x = Math.round(wanted[0] * density);
        int y = Math.round(wanted[1] * density);
        int width = Math.round(wanted[2] * density);
        int height = Math.round(wanted[3] * density);
        if (popup == null) {
            popup = build(density);
        }
        if (popup.isShowing()) {
            popup.update(x, y, width, height);
        } else {
            popup.setWidth(width);
            popup.setHeight(height);
            popup.showAtLocation(activity.getWindow().getDecorView(), Gravity.NO_GRAVITY, x, y);
        }
        lifecycle.setCurrentState(Lifecycle.State.RESUMED);
    }

    private void stop() {
        if (popup != null && popup.isShowing()) {
            popup.dismiss();
        }
        lifecycle.setCurrentState(Lifecycle.State.CREATED);
    }

    private PopupWindow build(float density) {
        final float radius = CORNER_DP * density;
        PreviewView preview = new PreviewView(activity);
        // A TextureView: it is clipped to the rounded outline below,
        // which a SurfaceView would not be.
        preview.setImplementationMode(PreviewView.ImplementationMode.COMPATIBLE);
        preview.setScaleType(PreviewView.ScaleType.FILL_CENTER);
        preview.setOutlineProvider(new ViewOutlineProvider() {
            @Override
            public void getOutline(View view, Outline outline) {
                outline.setRoundRect(0, 0, view.getWidth(), view.getHeight(), radius);
            }
        });
        preview.setClipToOutline(true);

        reader = BarcodeScanning.getClient(new BarcodeScannerOptions.Builder()
                .setBarcodeFormats(Barcode.FORMAT_QR_CODE)
                .build());
        Executor main = activity.getMainExecutor();
        controller = new LifecycleCameraController(activity);
        controller.setCameraSelector(CameraSelector.DEFAULT_BACK_CAMERA);
        controller.setImageAnalysisAnalyzer(main, new MlKitAnalyzer(
                Collections.singletonList(reader),
                ImageAnalysis.COORDINATE_SYSTEM_ORIGINAL,
                main,
                result -> {
                    List<Barcode> codes = result.getValue(reader);
                    if (codes == null) {
                        return;
                    }
                    for (Barcode code : codes) {
                        String text = code.getRawValue();
                        if (text != null && !text.equals(last)) {
                            last = text;
                            RemotouchActivity.scanned(text);
                            return;
                        }
                    }
                }));
        controller.bindToLifecycle(this);
        preview.setController(controller);

        PopupWindow window = new PopupWindow(preview, 1, 1, false);
        // Taps go to the page underneath; the camera is only a picture.
        window.setTouchable(false);
        window.setClippingEnabled(false);
        window.setAnimationStyle(0);
        return window;
    }
}
