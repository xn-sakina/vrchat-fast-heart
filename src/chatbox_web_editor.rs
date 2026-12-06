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
        #[cfg(target_os = "macos")]
        let clipboard = macos::Clipboard::default();
        #[cfg(target_os = "macos")]
        let clipboard_handler = clipboard.clone();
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
                if request.body() == "ready" {
                    let _ = ready.try_send(());
                    return;
                }
                #[cfg(target_os = "macos")]
                if is_editor_url(&request.uri().to_string()) {
                    clipboard_handler.handle(request.body());
                }
            });
        #[cfg(target_os = "windows")]
        let builder = {
            use wry::WebViewBuilderExtWindows as _;
            builder.with_browser_accelerator_keys(false)
        };
        let editor = builder.build_as_child(window)?;
        #[cfg(target_os = "macos")]
        clipboard.attach(&editor);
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
        focus: bool,
        cx: &App,
    ) -> Result<mpsc::Receiver<String>> {
        let argument = serde_json::to_string(diagnostic)?;
        self.evaluate(
            &format!("window.chatboxEditor?.showSyntaxError({argument}, {focus})"),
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
    use std::{cell::OnceCell, ptr, ptr::NonNull, rc::Rc};

    use block2::RcBlock;
    use objc2::{
        class, msg_send,
        rc::{Retained, Weak},
        runtime::{AnyObject, Bool},
        MainThreadMarker,
    };
    use objc2_app_kit::{
        NSApplication, NSEvent, NSEventMask, NSEventModifierFlags, NSEventType, NSPasteboard,
        NSPasteboardTypeString, NSView,
    };
    use objc2_foundation::{ns_string, NSString};
    use objc2_web_kit::WKWebView;
    use wry::WebViewExtMacOS as _;

    #[derive(Default, Clone)]
    pub(super) struct Clipboard(Rc<OnceCell<Weak<WKWebView>>>);

    #[derive(serde::Deserialize)]
    #[serde(tag = "type", rename_all = "lowercase")]
    enum ClipboardRequest {
        Copy { text: String },
        Cut { text: String, id: u32 },
        Paste,
    }

    impl Clipboard {
        pub(super) fn attach(&self, editor: &wry::WebView) {
            let _ = self.0.set(Weak::new(&editor.webview()));
        }

        pub(super) fn handle(&self, message: &str) {
            let Some(view) = self.0.get().and_then(Weak::load) else {
                return;
            };
            if !has_keyboard_focus(&view) {
                return;
            }
            let Ok(request) = serde_json::from_str(message) else {
                return;
            };
            let board = NSPasteboard::generalPasteboard();
            // The trusted editor document requests a transfer only in response
            // to AppKit shortcuts. The sandboxed OSC script has no IPC access.
            let format = unsafe { NSPasteboardTypeString };
            match request {
                ClipboardRequest::Copy { text } => {
                    write_clipboard(&board, format, &text);
                }
                ClipboardRequest::Cut { text, id } => {
                    let written = write_clipboard(&board, format, &text);
                    evaluate(
                        &view,
                        &NSString::from_str(&format!(
                            "window.chatboxEditor?.completeCut({id}, {written})"
                        )),
                    );
                }
                ClipboardRequest::Paste => {
                    if let Some(text) = board.stringForType(format) {
                        if let Ok(text) = serde_json::to_string(&text.to_string()) {
                            evaluate(
                                &view,
                                &NSString::from_str(&format!(
                                    "window.chatboxEditor?.pasteFromSystem({text})"
                                )),
                            );
                        }
                    }
                }
            }
        }
    }

    fn write_clipboard(board: &NSPasteboard, format: &NSString, text: &str) -> bool {
        if text.is_empty() {
            return false;
        }
        board.clearContents();
        board.setString_forType(&NSString::from_str(text), format)
    }

    fn has_keyboard_focus(view: &WKWebView) -> bool {
        !view.isHiddenOrHasHiddenAncestor()
            && view
                .window()
                .and_then(|window| window.firstResponder())
                .and_then(|responder| responder.downcast::<NSView>().ok())
                .is_some_and(|responder| responder.isDescendantOf(view))
    }

    fn evaluate(view: &WKWebView, script: &NSString) {
        // This is always called on the AppKit main thread.
        unsafe { view.evaluateJavaScript_completionHandler(script, None) };
    }

    fn normalized_arrow(event: &NSEvent, window_number: isize) -> Option<Retained<NSEvent>> {
        // Carbon-era input sources can report arrow keystrokes as literal
        // FS/GS/RS/US. WebKit treats that payload as text. When available, the
        // original virtual key identifies the direction regardless of the IME.
        let legacy = |value: &NSString| {
            if value.length() != 1 {
                return None;
            }
            let ch = value.characterAtIndex(0);
            (0x1c..=0x1f).contains(&ch).then(|| usize::from(ch - 0x1c))
        };
        let index = event.characters().as_deref().and_then(legacy).or_else(|| {
            event
                .charactersIgnoringModifiers()
                .as_deref()
                .and_then(legacy)
        })?;
        let arrows = [
            (123, ns_string!("\u{f702}")),
            (124, ns_string!("\u{f703}")),
            (126, ns_string!("\u{f700}")),
            (125, ns_string!("\u{f701}")),
        ];
        let (key_code, character) = match arrows.iter().find(|(code, _)| *code == event.keyCode()) {
            Some(&arrow) => arrow,
            None if event
                .modifierFlags()
                .contains(NSEventModifierFlags::Control) =>
            {
                return None
            }
            None => arrows[index],
        };
        NSEvent::keyEventWithType_location_modifierFlags_timestamp_windowNumber_context_characters_charactersIgnoringModifiers_isARepeat_keyCode(
            NSEventType::KeyDown,
            event.locationInWindow(),
            event.modifierFlags() | NSEventModifierFlags::Function | NSEventModifierFlags::NumericPad,
            event.timestamp(),
            window_number,
            None,
            character,
            character,
            event.isARepeat(),
            key_code,
        )
    }

    pub(super) struct Shortcuts(Retained<AnyObject>);

    impl Shortcuts {
        pub(super) fn new(editor: &wry::WebView) -> Option<Self> {
            let view = editor.webview();
            let handler = RcBlock::new(move |event: NonNull<NSEvent>| {
                // AppKit keeps this event alive until the monitor returns.
                let key = unsafe { event.as_ref() };
                if !has_keyboard_focus(&view) {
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
                if let Some(normalized) = normalized_arrow(key, window.windowNumber()) {
                    // Dispatch the replacement once to the web view's existing
                    // responder. Do not let the original insert its payload.
                    if let Some(responder) = window.firstResponder() {
                        responder.keyDown(&normalized);
                        return ptr::null_mut();
                    }
                }
                let modifiers = key.modifierFlags();
                if !modifiers.contains(NSEventModifierFlags::Command)
                    || modifiers
                        .intersects(NSEventModifierFlags::Control | NSEventModifierFlags::Option)
                {
                    return event.as_ptr();
                }
                let shifted = modifiers.contains(NSEventModifierFlags::Shift);
                let character = key
                    .charactersIgnoringModifiers()
                    .map(|value| value.to_string());
                let command = match character.as_deref() {
                    Some("f" | "F") if !shifted => Some(ns_string!("window.chatboxEditor?.find()")),
                    Some("c" | "C") if !shifted => {
                        Some(ns_string!("window.chatboxEditor?.clipboard('copy')"))
                    }
                    Some("x" | "X") if !shifted => {
                        Some(ns_string!("window.chatboxEditor?.clipboard('cut')"))
                    }
                    Some("v" | "V") => Some(ns_string!("window.chatboxEditor?.clipboard('paste')")),
                    _ => None,
                };
                if let Some(command) = command {
                    evaluate(&view, command);
                    return ptr::null_mut();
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
