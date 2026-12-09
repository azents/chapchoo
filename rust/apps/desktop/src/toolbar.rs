//! Main-thread AppKit materials for the upper band of the desktop window.

use std::cell::RefCell;

use objc2::{MainThreadOnly, define_class, extern_methods, rc::Retained, runtime::AnyClass};
use objc2_app_kit::{
    NSApplication, NSAutoresizingMaskOptions, NSColor, NSGlassEffectView, NSImage, NSImageView,
    NSView, NSVisualEffectBlendingMode, NSVisualEffectMaterial, NSVisualEffectState,
    NSVisualEffectView, NSWindow, NSWindowButton, NSWindowOrderingMode, NSWorkspace,
};
use objc2_foundation::{MainThreadMarker, NSPoint, NSRect, NSSize, ns_string};
use serde::{Deserialize, Serialize};
use tauri::WebviewWindow;

define_class!(
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    struct ToolbarDecoration;

    impl ToolbarDecoration {
        #[unsafe(method(hitTest:))]
        fn hit_test(&self, _point: NSPoint) -> *mut NSView {
            std::ptr::null_mut()
        }
    }
);

impl ToolbarDecoration {
    extern_methods!(
        #[unsafe(method(new))]
        #[unsafe(method_family = new)]
        fn new(mtm: MainThreadMarker) -> Retained<Self>;
    );
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct ToolbarStyle {
    navigation_width: f64,
    navigation_opacity: f64,
    canvas_color: [f64; 3],
    navigation_color: [f64; 3],
    control_color: [f64; 3],
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ToolbarMetrics {
    leading: f64,
    center: f64,
    height: f64,
}

struct Toolbar {
    root: Retained<ToolbarDecoration>,
    material: Retained<NSView>,
    cover: Retained<NSView>,
    icon: Retained<NSImageView>,
}

thread_local! {
    static TOOLBAR: RefCell<Option<Toolbar>> = const { RefCell::new(None) };
}

fn rect(x: f64, y: f64, width: f64, height: f64) -> NSRect {
    NSRect::new(NSPoint::new(x, y), NSSize::new(width, height))
}

fn color(rgb: [f64; 3]) -> Retained<NSColor> {
    let [red, green, blue] = rgb.map(|value| value.clamp(0.0, 1.0));
    NSColor::colorWithSRGBRed_green_blue_alpha(red, green, blue, 1.0)
}

impl Toolbar {
    fn new(mtm: MainThreadMarker, content: &NSView) -> Self {
        let root = ToolbarDecoration::new(mtm);
        root.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewMinYMargin,
        );
        let material = if AnyClass::get(c"NSGlassEffectView").is_some() {
            let glass = NSGlassEffectView::new(mtm);
            glass.setCornerRadius(0.0);
            glass.into_super()
        } else {
            let blur = NSVisualEffectView::new(mtm);
            blur.setMaterial(NSVisualEffectMaterial::HeaderView);
            blur.setBlendingMode(NSVisualEffectBlendingMode::WithinWindow);
            blur.setState(NSVisualEffectState::FollowsWindowActiveState);
            blur.into_super()
        };
        material.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable);
        root.addSubview(&material);
        let cover = NSView::new(mtm);
        cover.setWantsLayer(true);
        root.addSubview(&cover);
        let icon = NSImageView::new(mtm);
        if let Some(image) = NSImage::imageWithSystemSymbolName_accessibilityDescription(
            ns_string!("sidebar.left"),
            None,
        ) {
            icon.setImage(Some(&image));
        }
        root.addSubview(&icon);
        content.addSubview_positioned_relativeTo(&root, NSWindowOrderingMode::Above, None);
        Self {
            root,
            material,
            cover,
            icon,
        }
    }

    fn update(
        &self,
        content: &NSView,
        window: &NSWindow,
        style: &ToolbarStyle,
    ) -> Option<ToolbarMetrics> {
        let close = window.standardWindowButton(NSWindowButton::CloseButton)?;
        let zoom = window.standardWindowButton(NSWindowButton::ZoomButton)?;
        let center = content
            .convertRect_fromView(close.bounds(), Some(&close))
            .mid()
            .y;
        let leading = content
            .convertRect_fromView(zoom.bounds(), Some(&zoom))
            .max()
            .x
            + 16.0;

        let bounds = content.bounds();
        let center_from_top = bounds.max().y - center;
        let height = (2.0 * center_from_top).clamp(24.0, 64.0);
        let y = bounds.max().y - height;
        let width = bounds.size.width;
        self.root.setFrame(rect(bounds.origin.x, y, width, height));
        let reduce_transparency =
            NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceTransparency();
        self.root.setWantsLayer(reduce_transparency);
        if reduce_transparency && let Some(layer) = self.root.layer() {
            layer.setBackgroundColor(Some(&color(style.canvas_color).CGColor()));
        }
        self.material.setHidden(reduce_transparency);
        self.material.setFrame(self.root.bounds());
        self.cover.setFrame(rect(
            0.0,
            0.0,
            style.navigation_width.clamp(0.0, width),
            height,
        ));
        if let Some(layer) = self.cover.layer() {
            layer.setBackgroundColor(Some(&color(style.navigation_color).CGColor()));
        }
        self.cover
            .setAlphaValue(style.navigation_opacity.clamp(0.0, 1.0));
        self.icon
            .setFrame(rect(leading + 5.0, center - y - 9.0, 18.0, 18.0));
        self.icon
            .setContentTintColor(Some(&color(style.control_color)));
        Some(ToolbarMetrics {
            leading,
            center: center_from_top,
            height,
        })
    }
}

#[tauri::command]
pub(crate) async fn desktop_toolbar(
    window: WebviewWindow,
    style: ToolbarStyle,
) -> Result<ToolbarMetrics, ()> {
    let pointer = window.ns_window().map_err(|_| ())? as usize;
    let (send, receive) = tokio::sync::oneshot::channel();
    window
        .run_on_main_thread(move || {
            let result = MainThreadMarker::new().and_then(|mtm| {
                let app = NSApplication::sharedApplication(mtm);
                let windows = app.windows();
                let window = windows
                    .iter()
                    .find(|candidate| Retained::as_ptr(candidate) as usize == pointer)?;
                let content = window.contentView()?;
                TOOLBAR.with_borrow_mut(|toolbar| {
                    let bar = toolbar.get_or_insert_with(|| Toolbar::new(mtm, &content));
                    bar.update(&content, &window, &style)
                })
            });
            let _ = send.send(result);
        })
        .map_err(|_| ())?;
    receive.await.map_err(|_| ())?.ok_or(())
}
