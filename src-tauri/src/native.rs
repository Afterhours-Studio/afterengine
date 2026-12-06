//! macOS-specific bits through the Objective-C runtime: keep WKWebView rendering when the
//! window is covered, and capture the app window.

use tauri::AppHandle;
#[cfg(target_os = "macos")]
use tauri::Manager;

/// Keeps the game running (requestAnimationFrame, timers) when the window is covered by
/// other windows, so a script or agent can drive it while you work elsewhere.
pub fn keep_alive_when_occluded(app: &AppHandle) {
    #[cfg(not(target_os = "macos"))]
    let _ = app;
    #[cfg(target_os = "macos")]
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.with_webview(|wv| unsafe {
            use objc2::runtime::AnyObject;
            use objc2::{msg_send, sel};
            let wk = wv.inner() as *mut AnyObject;
            let responds: bool =
                msg_send![wk, respondsToSelector: sel!(_setWindowOcclusionDetectionEnabled:)];
            if responds {
                let _: () = msg_send![wk, _setWindowOcclusionDetectionEnabled: false];
            }
        });
    }
}

#[cfg(target_os = "macos")]
mod cg {
    use objc2::encode::{Encode, Encoding, RefEncode};
    use std::ffi::c_void;

    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct CGPoint {
        pub x: f64,
        pub y: f64,
    }
    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct CGSize {
        pub w: f64,
        pub h: f64,
    }
    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct CGRect {
        pub origin: CGPoint,
        pub size: CGSize,
    }

    #[repr(C)]
    pub struct CGImage {
        _p: [u8; 0],
    }
    unsafe impl RefEncode for CGImage {
        const ENCODING_REF: Encoding = Encoding::Pointer(&Encoding::Struct("CGImage", &[]));
    }
    // Only used behind pointers.
    unsafe impl Encode for CGPoint {
        const ENCODING: Encoding = Encoding::Struct("CGPoint", &[f64::ENCODING, f64::ENCODING]);
    }

    #[link(name = "CoreGraphics", kind = "framework")]
    extern "C" {
        pub fn CGWindowListCreateImage(
            rect: CGRect,
            list_option: u32,
            window_id: u32,
            image_option: u32,
        ) -> *mut CGImage;
        pub fn CGImageRelease(img: *mut CGImage);
        pub fn CGImageGetWidth(img: *mut CGImage) -> usize;
    }
    pub const NULL_RECT: CGRect = CGRect {
        origin: CGPoint {
            x: f64::INFINITY,
            y: f64::INFINITY,
        },
        size: CGSize { w: 0.0, h: 0.0 },
    };
    pub const INCLUDING_WINDOW: u32 = 1 << 3;
    pub const BOUNDS_IGNORE_FRAMING: u32 = 1 << 0;
    pub const BEST_RESOLUTION: u32 = 1 << 3;
    #[allow(dead_code)]
    pub type Void = c_void;
}

/// PNG of the whole window as the window server draws it (traffic lights, vibrancy, game).
/// Capturing our own window needs no Screen Recording permission. Falls back to a WebKit
/// snapshot (no traffic lights, transparent sidebar) when the window server refuses.
pub async fn capture_window_png(app: &AppHandle) -> Result<(Vec<u8>, &'static str), String> {
    #[cfg(target_os = "macos")]
    {
        let w = app.get_webview_window("main").ok_or("no main window")?;
        let (tx, rx) = tokio::sync::oneshot::channel::<Option<Vec<u8>>>();
        w.run_on_main_thread({
            let w = w.clone();
            move || {
                let png = (|| unsafe {
                    use objc2::runtime::AnyObject;
                    use objc2::{class, msg_send};
                    let ns = w.ns_window().ok()? as *mut AnyObject;
                    let num: isize = msg_send![ns, windowNumber];
                    let img = cg::CGWindowListCreateImage(
                        cg::NULL_RECT,
                        cg::INCLUDING_WINDOW,
                        num as u32,
                        cg::BOUNDS_IGNORE_FRAMING | cg::BEST_RESOLUTION,
                    );
                    if img.is_null() || cg::CGImageGetWidth(img) == 0 {
                        return None;
                    }
                    let rep: *mut AnyObject = msg_send![class!(NSBitmapImageRep), alloc];
                    let rep: *mut AnyObject = msg_send![rep, initWithCGImage: img];
                    cg::CGImageRelease(img);
                    if rep.is_null() {
                        return None;
                    }
                    let props: *mut AnyObject = msg_send![class!(NSDictionary), dictionary];
                    // NSBitmapImageFileTypePNG = 4
                    let data: *mut AnyObject =
                        msg_send![rep, representationUsingType: 4usize, properties: props];
                    let out = if data.is_null() {
                        None
                    } else {
                        let len: usize = msg_send![data, length];
                        let ptr: *const u8 = msg_send![data, bytes];
                        Some(std::slice::from_raw_parts(ptr, len).to_vec())
                    };
                    let _: () = msg_send![rep, release];
                    out
                })();
                let _ = tx.send(png);
            }
        })
        .map_err(|e| e.to_string())?;
        if let Ok(Some(png)) = rx.await {
            return Ok((png, "window"));
        }
        use tauri::Emitter;
        let _ = app.emit("capture-mode", true);
        tokio::time::sleep(std::time::Duration::from_millis(150)).await;
        let tiff = snapshot_webview_tiff(app).await;
        let _ = app.emit("capture-mode", false);
        Ok((tiff?, "webview-tiff"))
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = app;
        Err("window capture is macOS-only for now".into())
    }
}

/// Snapshot of the web content only, as TIFF bytes.
#[cfg(target_os = "macos")]
async fn snapshot_webview_tiff(app: &AppHandle) -> Result<Vec<u8>, String> {
    let w = app.get_webview_window("main").ok_or("no main window")?;
    let (tx, rx) = tokio::sync::oneshot::channel::<Result<Vec<u8>, String>>();
    let tx = std::sync::Mutex::new(Some(tx));
    w.with_webview(move |wv| unsafe {
        use block2::RcBlock;
        use objc2::msg_send;
        use objc2::runtime::AnyObject;
        let wk = wv.inner() as *mut AnyObject;
        let block = RcBlock::new(move |img: *mut AnyObject, _err: *mut AnyObject| {
            let res = if img.is_null() {
                Err("snapshot failed".to_string())
            } else {
                let data: *mut AnyObject = msg_send![img, TIFFRepresentation];
                if data.is_null() {
                    Err("snapshot has no TIFF data".to_string())
                } else {
                    let len: usize = msg_send![data, length];
                    let ptr: *const u8 = msg_send![data, bytes];
                    Ok(std::slice::from_raw_parts(ptr, len).to_vec())
                }
            };
            if let Some(tx) = tx.lock().unwrap().take() {
                let _ = tx.send(res);
            }
        });
        let _: () = msg_send![wk, takeSnapshotWithConfiguration: std::ptr::null_mut::<AnyObject>(), completionHandler: &*block];
    })
    .map_err(|e| e.to_string())?;
    tokio::time::timeout(std::time::Duration::from_secs(10), rx)
        .await
        .map_err(|_| "snapshot timed out".to_string())?
        .map_err(|_| "snapshot dropped".to_string())?
}
