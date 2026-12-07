use std::borrow::Cow;

use anyhow::Result;
use gpui::{App, AppContext as _, Entity, Focusable as _, Task, Window};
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
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; script-src 'nonce-editor'; style-src 'self' 'unsafe-inline'; font-src data:; img-src data:; worker-src 'self'; frame-src 'none'; base-uri 'none'; form-action 'none'">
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
    _clipboard_task: Task<()>,
    #[cfg(target_os = "macos")]
    _keyboard_monitor: Option<macos::KeyboardMonitor>,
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
        let (clipboard, mut clipboard_requests) = mpsc::unbounded_channel();
        let encoded = serde_json::json!({
            "code": source,
            "dark": cx.theme().is_dark(),
            "enabled": enabled,
            "macOS": cfg!(target_os = "macos"),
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
                if !is_editor_url(&request.uri().to_string()) {
                    return;
                }
                if request.body() == "ready" {
                    let _ = ready.try_send(());
                } else if let Ok(request) = serde_json::from_str(request.body()) {
                    let _ = clipboard.send(request);
                }
            });
        #[cfg(target_os = "windows")]
        let builder = {
            use wry::WebViewBuilderExtWindows as _;
            builder.with_browser_accelerator_keys(false)
        };
        let editor = builder.build_as_child(window)?;
        #[cfg(target_os = "macos")]
        let keyboard_monitor = macos::KeyboardMonitor::new(&editor);
        let view = cx.new(|cx| WebView::new(editor, window, cx));
        let weak_view = view.downgrade();
        let clipboard_task = cx.spawn(async move |cx| {
            while let Some(request) = clipboard_requests.recv().await {
                let Ok(true) = cx.update(|cx| {
                    let Some(view) = weak_view.upgrade() else {
                        return false;
                    };
                    handle_clipboard(request, view.read(cx), cx);
                    true
                }) else {
                    break;
                };
            }
        });
        Ok((
            Self {
                view,
                _clipboard_task: clipboard_task,
                #[cfg(target_os = "macos")]
                _keyboard_monitor: keyboard_monitor,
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

    pub(crate) fn show_syntax_error(&self, diagnostic: &SyntaxDiagnostic, cx: &App) -> Result<()> {
        let argument = serde_json::to_string(diagnostic)?;
        self.view.read(cx).evaluate_script(&format!(
            "window.chatboxEditor?.showSyntaxError({argument})"
        ))?;
        Ok(())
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

#[derive(serde::Deserialize)]
#[serde(tag = "type", rename_all = "lowercase", deny_unknown_fields)]
enum ClipboardRequest {
    Copy { text: String },
    Cut { text: String, id: u32 },
    Paste { id: u32 },
}

fn handle_clipboard(request: ClipboardRequest, view: &WebView, cx: &App) {
    // IPC is restricted to the editor document. The OSC script executes in its own VM.
    let (id, result) = match request {
        ClipboardRequest::Copy { text } => {
            if view.visible() {
                write_clipboard(&text, cx);
            }
            return;
        }
        ClipboardRequest::Cut { text, id } => {
            let written = view.visible() && write_clipboard(&text, cx);
            (id, serde_json::json!(written))
        }
        ClipboardRequest::Paste { id } => {
            let text = if view.visible() {
                read_clipboard(cx)
            } else {
                None
            };
            (id, serde_json::json!(text))
        }
    };
    let _ = view.evaluate_script(&format!(
        "window.chatboxEditor?.completeClipboard({id}, {result})"
    ));
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
fn write_clipboard(text: &str, _: &App) -> bool {
    match arboard::Clipboard::new().and_then(|mut clipboard| clipboard.set_text(text)) {
        Ok(()) => true,
        Err(error) => {
            tracing::warn!(%error, "Could not write OSC editor text to the system clipboard");
            false
        }
    }
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
fn read_clipboard(_: &App) -> Option<String> {
    arboard::Clipboard::new()
        .and_then(|mut clipboard| clipboard.get_text())
        .ok()
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn write_clipboard(text: &str, cx: &App) -> bool {
    cx.write_to_clipboard(gpui::ClipboardItem::new_string(text.to_owned()));
    true
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn read_clipboard(cx: &App) -> Option<String> {
    cx.read_from_clipboard()?.text()
}

#[cfg(target_os = "macos")]
mod macos {
    use std::ptr::NonNull;

    use block2::RcBlock;
    use objc2::{rc::Retained, runtime::AnyObject, MainThreadMarker};
    use objc2_app_kit::{NSApplication, NSEvent, NSEventMask, NSEventModifierFlags, NSView};
    use objc2_foundation::ns_string;
    use objc2_web_kit::WKWebView;
    use wry::WebViewExtMacOS as _;

    fn has_keyboard_focus(view: &WKWebView) -> bool {
        let content: &NSView = view;
        !view.isHiddenOrHasHiddenAncestor()
            && view
                .window()
                .and_then(|window| window.firstResponder())
                .and_then(|responder| responder.downcast::<NSView>().ok())
                .is_some_and(|responder| &*responder == content || responder.isDescendantOf(view))
    }

    fn normalize_arrow(event: &NSEvent, window_number: isize) -> Option<Retained<NSEvent>> {
        let character = match event.keyCode() {
            123 => ns_string!("\u{f702}"),
            124 => ns_string!("\u{f703}"),
            125 => ns_string!("\u{f701}"),
            126 => ns_string!("\u{f700}"),
            _ => return None,
        };
        let navigation = NSEventModifierFlags::Function | NSEventModifierFlags::NumericPad;
        let modifiers = event.modifierFlags();
        if modifiers.contains(navigation)
            && event.characters().as_deref() == Some(character)
            && event.charactersIgnoringModifiers().as_deref() == Some(character)
        {
            return None;
        }

        // Hand AppKit a single navigation event at its original dispatch point.
        NSEvent::keyEventWithType_location_modifierFlags_timestamp_windowNumber_context_characters_charactersIgnoringModifiers_isARepeat_keyCode(
            event.r#type(),
            event.locationInWindow(),
            modifiers | navigation,
            event.timestamp(),
            window_number,
            None,
            character,
            character,
            event.isARepeat(),
            event.keyCode(),
        )
    }

    pub(super) struct KeyboardMonitor(Retained<AnyObject>);

    impl KeyboardMonitor {
        pub(super) fn new(editor: &wry::WebView) -> Option<Self> {
            let view = editor.webview();
            let handler = RcBlock::new(move |event: NonNull<NSEvent>| {
                // AppKit keeps this event alive until the monitor returns.
                let key = unsafe { event.as_ref() };
                if !matches!(key.keyCode(), 123..=126) || !has_keyboard_focus(&view) {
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
                normalize_arrow(key, window.windowNumber())
                    .map_or(event.as_ptr(), Retained::autorelease_ptr)
            });
            // AppKit owns dispatch, including for a replacement event.
            unsafe {
                NSEvent::addLocalMonitorForEventsMatchingMask_handler(
                    NSEventMask::KeyDown | NSEventMask::KeyUp,
                    &handler,
                )
            }
            .map(Self)
        }
    }

    impl Drop for KeyboardMonitor {
        fn drop(&mut self) {
            // This token came from AppKit's local monitor registration.
            unsafe { NSEvent::removeMonitor(&self.0) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clipboard_ipc_accepts_only_its_document_and_request_schema() {
        assert!(is_editor_url("chatbox-editor://localhost/"));
        assert!(is_editor_url("http://chatbox-editor.localhost/"));
        assert!(!is_editor_url("https://example.com/"));
        assert!(!is_editor_url("chatbox-editor://localhost/editor.js"));
        assert!(matches!(
            serde_json::from_str(r#"{"type":"paste","id":1}"#),
            Ok(ClipboardRequest::Paste { id: 1 })
        ));
        assert!(serde_json::from_str::<ClipboardRequest>(
            r#"{"type":"paste","id":1,"extra":true}"#
        )
        .is_err());
        assert!(serde_json::from_str::<ClipboardRequest>(r#"{"type":"unknown"}"#).is_err());
    }
}
