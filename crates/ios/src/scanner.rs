//! The QR scanner (SPEC.md §9): `AVFoundation`'s camera in a `UIView`
//! laid over the Slint window, where the UI's finder is.
//!
//! The view covers the finder's rectangle exactly; the UI draws its
//! hint and buttons around it. Codes are read by
//! `AVCaptureMetadataOutput`, which calls its delegate on the main
//! queue — Slint's thread — so a read goes straight to
//! [`remote_ui::scanned`].
//!
//! The camera starts and stops on a serial queue of its own: Apple
//! asks for `startRunning` off the main thread, where it would block
//! the UI for a few hundred milliseconds.

use std::cell::RefCell;

use block2::RcBlock;
use dispatch2::{DispatchQueue, DispatchRetained};
use objc2::rc::Retained;
use objc2::runtime::{Bool, NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{define_class, msg_send, DefinedClass, MainThreadMarker, MainThreadOnly};
use objc2_av_foundation::{
    AVAuthorizationStatus, AVCaptureConnection, AVCaptureDevice, AVCaptureDeviceInput,
    AVCaptureMetadataOutput, AVCaptureMetadataOutputObjectsDelegate, AVCaptureSession,
    AVCaptureVideoPreviewLayer, AVLayerVideoGravityResizeAspectFill, AVMediaTypeVideo,
    AVMetadataMachineReadableCodeObject, AVMetadataObject, AVMetadataObjectTypeQRCode,
};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_foundation::NSArray;
use objc2_ui_kit::{UIInterfaceOrientation, UIView};

/// The finder's corner radius in the UI (`Theme.radius-xl`), so the
/// camera's corners match the frame drawn around it.
const CORNER_RADIUS: f64 = 24.0;

/// What a running scanner holds.
struct Running {
    session: Retained<AVCaptureSession>,
    view: Retained<UIView>,
    preview: Retained<AVCaptureVideoPreviewLayer>,
    // Kept alive: the output holds its delegate weakly.
    _delegate: Retained<QrDelegate>,
}

#[derive(Default)]
struct State {
    /// Where the UI wants the camera, while it wants it.
    wanted: Option<CGRect>,
    running: Option<Running>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
    /// One serial queue for every start and stop, so a stop never
    /// overtakes the start before it.
    static CAMERA_QUEUE: DispatchRetained<DispatchQueue> =
        DispatchQueue::new("dev.remotouch.camera", None);
}

fn camera_queue() -> DispatchRetained<DispatchQueue> {
    CAMERA_QUEUE.with(Clone::clone)
}

/// The scanner, owned by the host.
pub struct Scanner {
    mtm: MainThreadMarker,
}

impl Scanner {
    pub fn new(mtm: MainThreadMarker) -> Self {
        Self { mtm }
    }

    /// Show the camera in this rectangle (points, window coordinates).
    pub fn start(&self, x: f32, y: f32, width: f32, height: f32) {
        let rect = CGRect::new(
            CGPoint::new(f64::from(x), f64::from(y)),
            CGSize::new(f64::from(width), f64::from(height)),
        );
        let moved = STATE.with_borrow_mut(|state| {
            state.wanted = Some(rect);
            state
                .running
                .as_ref()
                .map(|running| (running.view.clone(), running.preview.clone()))
        });
        if let Some((view, preview)) = moved {
            // Already running: the finder moved or changed size (the
            // phone turned, the keyboard). Follow it, picture upright.
            view.setFrame(rect);
            preview.setFrame(view.bounds());
            upright(&preview);
            return;
        }

        let Some(video) = media_type_video() else {
            return;
        };
        // SAFETY: a valid media type.
        match unsafe { AVCaptureDevice::authorizationStatusForMediaType(video) } {
            AVAuthorizationStatus::Authorized => self.begin(),
            AVAuthorizationStatus::NotDetermined => {
                // The system asks; the answer comes on a queue of its
                // choosing, so it goes back to the main one.
                let block = RcBlock::new(|granted: Bool| {
                    let granted = granted.as_bool();
                    DispatchQueue::main().exec_async(move || {
                        let Some(mtm) = MainThreadMarker::new() else {
                            return;
                        };
                        if !granted {
                            remote_ui::camera_denied();
                        } else if STATE.with_borrow(|state| state.wanted.is_some()) {
                            // Still on the scan page.
                            Scanner::new(mtm).begin();
                        }
                    });
                });
                // SAFETY: a valid media type and a `'static` block.
                unsafe {
                    AVCaptureDevice::requestAccessForMediaType_completionHandler(video, &block);
                }
            }
            _ => remote_ui::camera_denied(),
        }
    }

    /// Hide the camera.
    #[expect(
        clippy::unused_self,
        reason = "a method like `start`, for the host's one handle"
    )]
    pub fn stop(&self) {
        let running = STATE.with_borrow_mut(|state| {
            state.wanted = None;
            state.running.take()
        });
        let Some(running) = running else {
            return;
        };
        running.view.removeFromSuperview();
        let session = SendSession(running.session);
        camera_queue().exec_async(move || {
            let session = session;
            // SAFETY: AVCaptureSession may be stopped from any thread;
            // Apple recommends a queue other than the main one.
            unsafe { session.0.stopRunning() };
        });
    }

    /// Build the session and the preview at the wanted rectangle.
    fn begin(&self) {
        let Some(rect) = STATE.with_borrow(|state| state.wanted) else {
            return;
        };
        let Some(window) = crate::insets::window() else {
            log::warn!("scanner: no window yet");
            return;
        };
        let Some(video) = media_type_video() else {
            return;
        };
        // SAFETY: a valid media type.
        let Some(device) = (unsafe { AVCaptureDevice::defaultDeviceWithMediaType(video) }) else {
            // The simulator has no camera; Paste link still works.
            log::warn!("scanner: no camera");
            return;
        };
        // SAFETY: a camera the system just handed out.
        let input = match unsafe { AVCaptureDeviceInput::deviceInputWithDevice_error(&device) } {
            Ok(input) => input,
            Err(e) => {
                log::warn!("scanner: camera input: {e:?}");
                remote_ui::camera_denied();
                return;
            }
        };

        // SAFETY: plain allocations of framework classes.
        let session = unsafe { AVCaptureSession::new() };
        // SAFETY: as above.
        let output = unsafe { AVCaptureMetadataOutput::new() };
        // SAFETY: the session is configured on this thread before it
        // runs; inputs and outputs are checked before they are added.
        unsafe {
            if !session.canAddInput(&input) || !session.canAddOutput(&output) {
                log::warn!("scanner: the camera cannot read codes");
                return;
            }
            session.addInput(&input);
            session.addOutput(&output);
        }

        let delegate = QrDelegate::new(self.mtm);
        // SAFETY: QR is among the output's available types once it is
        // in a session with a camera; the delegate is kept alive in
        // `Running` and called on the main queue.
        unsafe {
            let types = NSArray::from_slice(&[AVMetadataObjectTypeQRCode]);
            output.setMetadataObjectTypes(Some(&types));
            output.setMetadataObjectsDelegate_queue(
                Some(ProtocolObject::from_ref(&*delegate)),
                Some(DispatchQueue::main()),
            );
        }

        let view = UIView::initWithFrame(UIView::alloc(self.mtm), rect);
        view.setUserInteractionEnabled(false);
        let backing = view.layer();
        backing.setCornerRadius(CORNER_RADIUS);
        backing.setMasksToBounds(true);
        // SAFETY: a preview of the session just built.
        let preview = unsafe { AVCaptureVideoPreviewLayer::layerWithSession(&session) };
        // SAFETY: an immutable framework static.
        if let Some(fill) = unsafe { AVLayerVideoGravityResizeAspectFill } {
            // SAFETY: one of the gravities the layer documents.
            unsafe { preview.setVideoGravity(fill) };
        }
        preview.setFrame(view.bounds());
        upright(&preview);
        backing.addSublayer(&preview);
        window.addSubview(&view);

        let start = SendSession(session.clone());
        camera_queue().exec_async(move || {
            let start = start;
            // SAFETY: see `stop`.
            unsafe { start.0.startRunning() };
        });

        STATE.with_borrow_mut(|state| {
            state.running = Some(Running {
                session,
                view,
                preview,
                _delegate: delegate,
            });
        });
        log::info!("scanner: running");
    }
}

/// Turn the camera's picture to match the screen: the back camera's
/// sensor lies on its side, so upright is 90°, and each way the phone
/// lies is a half turn from the other.
fn upright(preview: &AVCaptureVideoPreviewLayer) {
    let Some(window) = crate::insets::window() else {
        return;
    };
    let Some(scene) = window.windowScene() else {
        return;
    };
    let angle = match scene.effectiveGeometry().interfaceOrientation() {
        UIInterfaceOrientation::LandscapeRight => 0.0,
        UIInterfaceOrientation::LandscapeLeft => 180.0,
        UIInterfaceOrientation::PortraitUpsideDown => 270.0,
        _ => 90.0,
    };
    // SAFETY: the preview's own connection, on the main thread; the
    // angle is set only where the connection says it can be.
    unsafe {
        if let Some(connection) = preview.connection()
            && connection.isVideoRotationAngleSupported(angle)
        {
            connection.setVideoRotationAngle(angle);
        }
    }
}

fn media_type_video() -> Option<&'static objc2_av_foundation::AVMediaType> {
    // SAFETY: an immutable framework static.
    let video = unsafe { AVMediaTypeVideo };
    if video.is_none() {
        log::warn!("scanner: AVFoundation has no video media type");
    }
    video
}

/// A session handed to the camera queue.
struct SendSession(Retained<AVCaptureSession>);

// SAFETY: AVCaptureSession is documented as safe to start and stop from
// a background queue; nothing else is done with it there.
unsafe impl Send for SendSession {}

/// The last code read, so a code held in view is reported once rather
/// than at the camera's frame rate.
#[derive(Default)]
struct DelegateIvars {
    last: RefCell<Option<String>>,
}

define_class!(
    // SAFETY: NSObject may be subclassed; this class has no `Drop` and
    // only implements the delegate method below.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = DelegateIvars]
    struct QrDelegate;

    unsafe impl NSObjectProtocol for QrDelegate {}

    unsafe impl AVCaptureMetadataOutputObjectsDelegate for QrDelegate {
        #[unsafe(method(captureOutput:didOutputMetadataObjects:fromConnection:))]
        fn did_output(
            &self,
            _output: &AVCaptureMetadataOutput,
            objects: &NSArray<AVMetadataObject>,
            _connection: &AVCaptureConnection,
        ) {
            for object in objects {
                let Ok(code) = object.downcast::<AVMetadataMachineReadableCodeObject>() else {
                    continue;
                };
                // SAFETY: a code object AVFoundation just produced.
                let Some(text) = (unsafe { code.stringValue() }) else {
                    continue;
                };
                let text = text.to_string();
                let mut last = self.ivars().last.borrow_mut();
                if last.as_deref() == Some(text.as_str()) {
                    continue;
                }
                *last = Some(text.clone());
                drop(last);
                remote_ui::scanned(&text);
                return;
            }
        }
    }
);

impl QrDelegate {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(DelegateIvars::default());
        // SAFETY: NSObject's designated initialiser.
        unsafe { msg_send![super(this), init] }
    }
}
