//! Read the native window-control geometry on the AppKit main thread.

use objc2::rc::Retained;
use objc2_app_kit::{NSApplication, NSWindow, NSWindowButton};
use objc2_foundation::MainThreadMarker;
use serde::Serialize;
use tauri::WebviewWindow;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ToolbarMetrics {
    leading: f64,
    center: f64,
    height: f64,
}

fn metrics(window: &NSWindow) -> Option<ToolbarMetrics> {
    let content = window.contentView()?;
    let close = window.standardWindowButton(NSWindowButton::CloseButton)?;
    let zoom = window.standardWindowButton(NSWindowButton::ZoomButton)?;
    let center = content.bounds().max().y
        - content
            .convertRect_fromView(close.bounds(), Some(&close))
            .mid()
            .y;
    let leading = content
        .convertRect_fromView(zoom.bounds(), Some(&zoom))
        .max()
        .x
        + 16.0;
    Some(ToolbarMetrics {
        leading,
        center,
        height: (2.0 * center).clamp(24.0, 64.0),
    })
}

#[tauri::command]
pub(crate) async fn desktop_toolbar(window: WebviewWindow) -> Result<ToolbarMetrics, ()> {
    let pointer = window.ns_window().map_err(|_| ())? as usize;
    let (send, receive) = tokio::sync::oneshot::channel();
    window
        .run_on_main_thread(move || {
            let result = MainThreadMarker::new().and_then(|mtm| {
                NSApplication::sharedApplication(mtm)
                    .windows()
                    .iter()
                    .find(|candidate| Retained::as_ptr(candidate) as usize == pointer)
                    .and_then(|window| metrics(&window))
            });
            let _ = send.send(result);
        })
        .map_err(|_| ())?;
    receive.await.map_err(|_| ())?.ok_or(())
}
