//! In-app updates with Sparkle.
//!
//! Sparkle.framework is embedded only in the packaged app (see
//! `script/bundle-macos.sh`), so it is loaded at runtime: `cargo run` and
//! tests have no updater and nothing to link. The feed URL and the public key
//! that verifies updates live in the app's Info.plist.

#[cfg(target_os = "macos")]
mod imp {
    use std::cell::RefCell;

    use objc2::msg_send;
    use objc2::rc::{Allocated, Retained};
    use objc2::runtime::{AnyClass, AnyObject, Bool};
    use objc2_foundation::{NSBundle, NSString};

    thread_local! {
        /// The `SPUStandardUpdaterController`, kept alive for the whole run.
        static CONTROLLER: RefCell<Option<Retained<AnyObject>>> = const { RefCell::new(None) };
    }

    /// Load the embedded Sparkle and start its scheduled update checks.
    /// Returns false outside a packaged app.
    pub fn start() -> bool {
        let main = NSBundle::mainBundle();
        let Some(frameworks) = main.privateFrameworksPath() else {
            return false;
        };
        let path = NSString::from_str(&format!("{frameworks}/Sparkle.framework"));
        let Some(sparkle) = NSBundle::bundleWithPath(&path) else {
            return false;
        };
        // SAFETY: loads the framework we embedded and signed with the app.
        if !unsafe { sparkle.load() } {
            return false;
        }
        let Some(class) = AnyClass::get(c"SPUStandardUpdaterController") else {
            return false;
        };
        let none: *mut AnyObject = std::ptr::null_mut();
        // SAFETY: -[SPUStandardUpdaterController initWithStartingUpdater:
        // updaterDelegate:userDriverDelegate:] with no delegates.
        let controller: Retained<AnyObject> = unsafe {
            let allocated: Allocated<AnyObject> = msg_send![class, alloc];
            msg_send![
                allocated,
                initWithStartingUpdater: Bool::YES,
                updaterDelegate: none,
                userDriverDelegate: none
            ]
        };
        CONTROLLER.with(|slot| *slot.borrow_mut() = Some(controller));
        true
    }

    /// Show Sparkle's "Check for Updates" flow.
    pub fn check_for_updates() {
        CONTROLLER.with(|slot| {
            if let Some(controller) = slot.borrow().as_ref() {
                let sender: *mut AnyObject = std::ptr::null_mut();
                // SAFETY: -[SPUStandardUpdaterController checkForUpdates:].
                let _: () = unsafe { msg_send![controller, checkForUpdates: sender] };
            }
        });
    }
}

#[cfg(not(target_os = "macos"))]
mod imp {
    pub fn start() -> bool {
        false
    }

    pub fn check_for_updates() {}
}

pub use imp::{check_for_updates, start};
