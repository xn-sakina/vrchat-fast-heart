use std::borrow::Cow;

use anyhow::Result;
use gpui::{App, AppContext as _, Entity, Focusable as _, Window};
use gpui_component::{webview::WebView, ActiveTheme as _};
use tokio::sync::mpsc;
use wry::{http::Response, WebViewBuilder};

use crate::chatbox_script::SyntaxDiagnostic;

const BUNDLE: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/chatbox-editor/editor.js"));
const STYLE: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/chatbox-editor/editor.css"));
const EDITOR_WORKER: &[u8] =
    include_bytes!(concat!(env!("OUT_DIR"), "/chatbox-editor/editor.worker.js"));
const TYPESCRIPT_WORKER: &[u8] = include_bytes!(concat!(
    env!("OUT_DIR"),
    "/chatbox-editor/typescript.worker.js"
));
const EDITOR_ORIGIN: &str = "chatbox-editor://localhost";
const WINDOWS_EDITOR_ORIGIN: &str = "http://chatbox-editor.localhost";
const HTML: &str = r#"<!doctype html>
<meta charset="utf-8">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; script-src 'nonce-editor'; style-src 'self' 'unsafe-inline'; font-src data:; img-src data:; connect-src 'self'; worker-src blob:; base-uri 'none'; form-action 'none'">
<meta name="viewport" content="width=device-width, initial-scale=1">
<link rel="stylesheet" href="/editor.css">
<style>
  html, body, #editor { height: 100%; margin: 0; overflow: hidden; }
  body { font: 13px system-ui; color-scheme: light dark; }
</style>
<div id="editor"></div>
<script nonce="editor" type="application/json" id="settings">"#;

pub(crate) struct WebCodeEditor {
    pub(crate) view: Entity<WebView>,
    #[cfg(target_os = "macos")]
    _shortcuts: Option<macos::Shortcuts>,
}

impl WebCodeEditor {
    pub(crate) fn new(
        source: &str,
        enabled: bool,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<(Self, mpsc::Receiver<()>)> {
        let (ready, receive) = mpsc::channel(1);
        let color = gpui::Rgba::from(cx.theme().background);
        let channel = |value: f32| (value * 255.).round() as u8;
        let encoded = serde_json::json!({
            "code": source,
            "dark": cx.theme().is_dark(),
            "enabled": enabled,
        })
        .to_string()
        .replace('<', "\\u003c");
        let html = format!(
            "{HTML}{encoded}</script><script nonce=\"editor\" src=\"/editor.js\" defer></script>"
        )
        .into_bytes();
        let builder = WebViewBuilder::new()
            .with_url(format!("{EDITOR_ORIGIN}/"))
            .with_custom_protocol("chatbox-editor".into(), move |_, request| {
                let uri = request.uri();
                if request.method() != wry::http::Method::GET
                    || uri.query().is_some()
                    || !matches!(
                        (
                            uri.scheme_str(),
                            uri.authority().map(|authority| authority.as_str())
                        ),
                        (Some("chatbox-editor"), Some("localhost"))
                            | (Some("http"), Some("chatbox-editor.localhost"))
                    )
                {
                    return missing_asset();
                }
                let (mime, body) = match uri.path() {
                    "/" => ("text/html; charset=utf-8", Cow::Owned(html.clone())),
                    "/editor.css" => ("text/css", Cow::Borrowed(STYLE)),
                    "/editor.js" => ("text/javascript", Cow::Borrowed(BUNDLE)),
                    "/editor.worker.js" => ("text/javascript", Cow::Borrowed(EDITOR_WORKER)),
                    "/typescript.worker.js" => {
                        ("text/javascript", Cow::Borrowed(TYPESCRIPT_WORKER))
                    }
                    _ => return missing_asset(),
                };
                Response::builder()
                    .header("Content-Type", mime)
                    .body(body)
                    .unwrap()
            })
            .with_devtools(false)
            .with_visible(false)
            .with_focused(false)
            .with_background_color((channel(color.r), channel(color.g), channel(color.b), 255))
            .with_incognito(true)
            .with_hotkeys_zoom(false)
            .with_navigation_handler(|url| is_editor_url(&url))
            .with_new_window_req_handler(|_, _| wry::NewWindowResponse::Deny)
            .with_ipc_handler(move |request| {
                if request.body() == "ready" {
                    let _ = ready.try_send(());
                }
            });
        #[cfg(target_os = "windows")]
        let builder = {
            use wry::WebViewBuilderExtWindows as _;
            builder.with_browser_accelerator_keys(false)
        };
        let editor = builder.build_as_child(window)?;
        #[cfg(target_os = "macos")]
        let shortcuts = macos::Shortcuts::new(&editor);
        let view = cx.new(|cx| WebView::new(editor, window, cx));
        Ok((
            Self {
                view,
                #[cfg(target_os = "macos")]
                _shortcuts: shortcuts,
            },
            receive,
        ))
    }

    pub(crate) fn focus(&self, window: &mut Window, cx: &App) {
        let view = self.view.read(cx);
        view.focus_handle(cx).focus(window);
        let _ = view.focus();
        let _ = view.evaluate_script("window.chatboxEditor?.focus()");
    }

    pub(crate) fn set_enabled(&self, enabled: bool, cx: &App) {
        let _ = self.view.read(cx).evaluate_script(if enabled {
            "window.chatboxEditor?.setEnabled(true)"
        } else {
            "window.chatboxEditor?.setEnabled(false)"
        });
    }

    pub(crate) fn read_source(&self, cx: &App) -> Result<mpsc::Receiver<String>> {
        self.evaluate("window.chatboxEditor?.read()", cx)
    }

    fn evaluate(&self, script: &str, cx: &App) -> Result<mpsc::Receiver<String>> {
        let (send, receive) = mpsc::channel(1);
        self.view
            .read(cx)
            .evaluate_script_with_callback(script, move |json| {
                let _ = send.try_send(json);
            })?;
        Ok(receive)
    }

    pub(crate) fn show_syntax_error(
        &self,
        diagnostic: &SyntaxDiagnostic,
        cx: &App,
    ) -> Result<mpsc::Receiver<String>> {
        let argument = serde_json::to_string(diagnostic)?;
        self.evaluate(
            &format!("window.chatboxEditor?.showSyntaxError({argument})"),
            cx,
        )
    }
}

fn missing_asset() -> Response<Cow<'static, [u8]>> {
    Response::builder()
        .status(404)
        .body(Cow::Borrowed(&[] as &[u8]))
        .unwrap()
}

fn is_editor_url(url: &str) -> bool {
    matches!(
        url.trim_end_matches('/'),
        EDITOR_ORIGIN | WINDOWS_EDITOR_ORIGIN
    )
}

#[cfg(target_os = "macos")]
mod macos {
    use std::{ptr, ptr::NonNull};

    use block2::RcBlock;
    use objc2::{
        class, msg_send,
        rc::Retained,
        runtime::{AnyObject, Bool},
        sel, MainThreadMarker,
    };
    use objc2_app_kit::{NSApplication, NSEvent, NSEventMask, NSEventModifierFlags, NSView};
    use objc2_foundation::{ns_string, NSObjectProtocol};
    use wry::WebViewExtMacOS as _;

    pub(super) struct Shortcuts(Retained<AnyObject>);

    impl Shortcuts {
        pub(super) fn new(editor: &wry::WebView) -> Option<Self> {
            let view = editor.webview();
            let handler = RcBlock::new(move |event: NonNull<NSEvent>| {
                // AppKit keeps this event alive until the monitor returns.
                let key = unsafe { event.as_ref() };
                let modifiers = key.modifierFlags();
                if !modifiers.contains(NSEventModifierFlags::Command)
                    || modifiers
                        .intersects(NSEventModifierFlags::Control | NSEventModifierFlags::Option)
                    || view.isHiddenOrHasHiddenAncestor()
                {
                    return event.as_ptr();
                }
                let Some(mtm) = MainThreadMarker::new() else {
                    return event.as_ptr();
                };
                let app = NSApplication::sharedApplication(mtm);
                let Some(window) = key
                    .window(mtm)
                    .or_else(|| app.keyWindow())
                    .filter(|window| view.window().as_deref() == Some(window))
                else {
                    return event.as_ptr();
                };
                let Some(responder) = window
                    .firstResponder()
                    .and_then(|r| r.downcast::<NSView>().ok())
                else {
                    return event.as_ptr();
                };
                if !responder.isDescendantOf(&view) {
                    return event.as_ptr();
                }
                let shifted = modifiers.contains(NSEventModifierFlags::Shift);
                let character = key
                    .charactersIgnoringModifiers()
                    .map(|value| value.to_string());
                let action = match character.as_deref() {
                    Some("f" | "F") if !shifted => {
                        unsafe {
                            view.evaluateJavaScript_completionHandler(
                                ns_string!("window.chatboxEditor?.find()"),
                                None,
                            )
                        };
                        return ptr::null_mut();
                    }
                    Some("c" | "C") if !shifted => Some(sel!(copy:)),
                    Some("x" | "X") if !shifted => Some(sel!(cut:)),
                    Some("v" | "V") if shifted => Some(sel!(pasteAsPlainText:)),
                    Some("v" | "V") => Some(sel!(paste:)),
                    _ => None,
                };
                if let Some(action) = action {
                    // These commands must use the native pasteboard. Monaco's
                    // textarea then receives WebKit's trusted copy/paste event.
                    let target: &AnyObject = if responder.respondsToSelector(action) {
                        &responder
                    } else {
                        &view
                    };
                    if unsafe { app.sendAction_to_from(action, Some(target), Some(&view)) } {
                        return ptr::null_mut();
                    }
                }
                // Wry turns off key equivalents for child views. Ask WebKit
                // directly before GPUI's window or the app menu sees them.
                let handled: Bool = unsafe {
                    msg_send![super(&*view, class!(WKWebView)), performKeyEquivalent: key]
                };
                if handled.as_bool() {
                    ptr::null_mut()
                } else {
                    event.as_ptr()
                }
            });
            // The monitor returns either the same live event or null.
            unsafe {
                NSEvent::addLocalMonitorForEventsMatchingMask_handler(
                    NSEventMask::KeyDown,
                    &handler,
                )
            }
            .map(Self)
        }
    }

    impl Drop for Shortcuts {
        fn drop(&mut self) {
            // This token came from AppKit's local monitor registration.
            unsafe { NSEvent::removeMonitor(&self.0) };
        }
    }
}
