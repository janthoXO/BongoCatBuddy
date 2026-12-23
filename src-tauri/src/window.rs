//! What the overlay and the menu panel share.

use tauri::WebviewWindow;

/// macOS only shows another app's window over a fullscreen app if it is a non-activating
/// NSPanel that is a fullscreen auxiliary. So swap the window's class to an NSPanel subclass
/// (what tauri-nspanel does). `visibleOnAllWorkspaces` alone covers normal desktops only.
#[cfg(target_os = "macos")]
pub fn over_fullscreen(w: &WebviewWindow) {
    use std::sync::OnceLock;

    use objc2::runtime::{AnyClass, AnyObject, Bool, ClassBuilder, Sel};
    use objc2::{ClassType, sel};
    use objc2_app_kit::{NSPanel, NSWindow, NSWindowCollectionBehavior as B, NSWindowStyleMask};

    static CLASS: OnceLock<&'static AnyClass> = OnceLock::new();
    extern "C" fn yes(_: &AnyObject, _: Sel) -> Bool {
        Bool::YES
    }
    let class = CLASS.get_or_init(|| {
        let mut b = ClassBuilder::new(c"BongoCatBuddyPanel", NSPanel::class()).unwrap();
        // borderless panels can't take focus by default; the menu needs it (hides on blur)
        unsafe { b.add_method(sel!(canBecomeKeyWindow), yes as extern "C" fn(_, _) -> _) };
        // tao's window class has one pointer-sized ivar; the swap needs equal instance sizes
        b.add_ivar::<usize>(c"_tao_pad");
        b.register()
    });
    let Ok(p) = w.ns_window() else { return };
    let ns = unsafe { &*(p as *const NSWindow) };
    unsafe { AnyObject::set_class(ns.as_ref(), class) };
    ns.setStyleMask(ns.styleMask() | NSWindowStyleMask::NonactivatingPanel);
    ns.setCollectionBehavior(ns.collectionBehavior() | B::CanJoinAllSpaces | B::FullScreenAuxiliary);
}

#[cfg(not(target_os = "macos"))]
pub fn over_fullscreen(_w: &WebviewWindow) {}
