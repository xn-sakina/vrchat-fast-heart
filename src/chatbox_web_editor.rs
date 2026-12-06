use std::borrow::Cow;

use anyhow::Result;
use gpui::{App, AppContext as _, Entity, Window};
use gpui_component::{webview::WebView, ActiveTheme as _};
use tokio::sync::mpsc;
use wry::{http::Response, WebViewBuilder};

use crate::chatbox_script::SyntaxDiagnostic;

const BUNDLE: &str = include_str!(concat!(env!("OUT_DIR"), "/chatbox-editor.js"));
const EDITOR_ORIGIN: &str = "chatbox-editor://localhost";
const WINDOWS_EDITOR_ORIGIN: &str = "http://chatbox-editor.localhost";
const HTML: &str = r#"<!doctype html>
<meta charset="utf-8">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; script-src 'nonce-editor'; style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'">
<meta name="viewport" content="width=device-width, initial-scale=1">
<style>
  html, body, #editor { height: 100%; margin: 0; overflow: hidden; }
  body { font: 13px system-ui; color-scheme: light dark; }
  .cm-editor.cm-chatbox-readonly { opacity: .6; }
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
        let html = format!("{HTML}{encoded}</script><script nonce=\"editor\">{BUNDLE}\n</script>")
            .into_bytes();
        let builder = WebViewBuilder::new()
            .with_url(format!("{EDITOR_ORIGIN}/"))
            .with_custom_protocol("chatbox-editor".into(), move |_, request| {
                if request.method() == wry::http::Method::GET
                    && is_editor_url(&request.uri().to_string())
                {
                    Response::builder()
                        .header("Content-Type", "text/html; charset=utf-8")
                        .body(Cow::Owned(html.clone()))
                        .unwrap()
                } else {
                    Response::builder()
                        .status(404)
                        .body(Cow::Borrowed(&[] as &[u8]))
                        .unwrap()
                }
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

    pub(crate) fn focus(&self, cx: &App) {
        let view = self.view.read(cx);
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
    use objc2::{rc::Retained, runtime::AnyObject, sel, MainThreadMarker};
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
                let Some(window) = key.window(mtm).or_else(|| app.keyWindow()) else {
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
                let Some(character) = key.charactersIgnoringModifiers() else {
                    return event.as_ptr();
                };
                // Child Wry views intentionally opt out of AppKit key equivalents.
                // Route only editor shortcuts while this view owns the responder.
                let action = match character.to_string().to_ascii_lowercase().as_str() {
                    "f" if !modifiers.contains(NSEventModifierFlags::Shift) => {
                        unsafe {
                            view.evaluateJavaScript_completionHandler(
                                ns_string!("window.chatboxEditor?.find()"),
                                None,
                            )
                        };
                        return ptr::null_mut();
                    }
                    "c" => sel!(copy:),
                    "v" if modifiers.contains(NSEventModifierFlags::Shift) => {
                        sel!(pasteAsPlainText:)
                    }
                    "v" => sel!(paste:),
                    "x" => sel!(cut:),
                    "a" => sel!(selectAll:),
                    _ => return event.as_ptr(),
                };
                // Restrict the action to WebKit. GPUI also registers these
                // selectors as menu handlers that require an NSMenuItem sender.
                let target: &AnyObject = if responder.respondsToSelector(action) {
                    &responder
                } else if view.respondsToSelector(action) {
                    &view
                } else {
                    return event.as_ptr();
                };
                if unsafe { app.sendAction_to_from(action, Some(target), Some(&view)) } {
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
