//! The scene's background and foreground, seen from Rust.
//!
//! winit turns `UIKit`'s suspend and resume into its own events, but
//! Slint does not pass them on, so the host listens to the scene's
//! notifications itself (the app adopts the scene life cycle). They
//! arrive on the main queue, which is Slint's thread.
//!
//! In the background the remote lets go of every key and disconnects
//! (SPEC.md D10): a suspended app cannot release a held key later.

use std::ptr::NonNull;

use block2::RcBlock;
use objc2_foundation::{
    NSNotification, NSNotificationCenter, NSNotificationName, NSOperationQueue,
};
use objc2_ui_kit::{UISceneDidEnterBackgroundNotification, UISceneWillEnterForegroundNotification};

/// Register the observers, for the life of the process.
pub fn install() {
    let center = NSNotificationCenter::defaultCenter();
    let queue = NSOperationQueue::mainQueue();
    // SAFETY: the notification names are immutable framework statics.
    let (background, foreground) = unsafe {
        (
            UISceneDidEnterBackgroundNotification,
            UISceneWillEnterForegroundNotification,
        )
    };

    observe(&center, &queue, background, || {
        log::info!("lifecycle: background");
        remote_ui::background();
        log::logger().flush();
    });
    observe(&center, &queue, foreground, || {
        log::info!("lifecycle: foreground");
        remote_ui::foreground();
    });
}

/// Run `handler` on the main queue whenever `name` is posted.
fn observe(
    center: &NSNotificationCenter,
    queue: &NSOperationQueue,
    name: &NSNotificationName,
    handler: impl Fn() + 'static,
) {
    let block = RcBlock::new(move |_note: NonNull<NSNotification>| handler());
    // SAFETY: the block is `'static` and is only called on the main
    // queue, which is where the app state lives.
    let token = unsafe {
        center.addObserverForName_object_queue_usingBlock(Some(name), None, Some(queue), &block)
    };
    // Wanted for the whole process; dropping the token would only lose
    // the handle needed to remove it.
    std::mem::forget(token);
}
