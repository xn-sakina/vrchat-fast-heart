use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};

use anyhow::{ensure, Result};
use gpui::{App, AppContext as _, Entity, Window};
use gpui_component::{webview::WebView, ActiveTheme as _};
use tokio::sync::mpsc;
use wry::{PageLoadEvent, WebViewBuilder};

const BUNDLE: &str = include_str!("../assets/chatbox-editor/editor.bundle.js");
const HTML: &str = r#"<!doctype html>
<meta charset="utf-8">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; script-src 'nonce-editor'; style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'">
<meta name="viewport" content="width=device-width, initial-scale=1">
<style>
  html, body, #editor { height: 100%; margin: 0; overflow: hidden; }
  body { font: 13px system-ui; color-scheme: light dark; }
  .cm-editor[inert] { opacity: .6; }
</style>
<div id="editor"></div>
<script nonce="editor" type="application/json" id="settings">"#;

pub(crate) struct WebCodeEditor {
    pub(crate) view: Entity<WebView>,
    ready: Arc<AtomicBool>,
}

impl WebCodeEditor {
    pub(crate) fn new(
        source: &str,
        enabled: bool,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<Self> {
        let ready = Arc::new(AtomicBool::new(false));
        let ready_on_load = Arc::clone(&ready);
        let encoded = serde_json::json!({
            "code": source,
            "dark": cx.theme().is_dark(),
            "enabled": enabled,
        })
        .to_string()
        .replace('<', "\\u003c");
        let html = format!("{HTML}{encoded}</script><script nonce=\"editor\">{BUNDLE}\n</script>");
        let builder = WebViewBuilder::new()
            .with_html(html)
            .with_devtools(false)
            .with_transparent(true)
            .with_incognito(true)
            .with_hotkeys_zoom(false)
            .with_navigation_handler(|url| url == "about:blank")
            .with_new_window_req_handler(|_, _| wry::NewWindowResponse::Deny)
            .with_on_page_load_handler(move |event, _| {
                ready_on_load.store(matches!(event, PageLoadEvent::Finished), Ordering::Release);
            });
        #[cfg(target_os = "windows")]
        let builder = {
            use wry::WebViewBuilderExtWindows as _;
            builder.with_browser_accelerator_keys(false)
        };
        let editor = builder.build_as_child(window)?;
        let view = cx.new(|cx| WebView::new(editor, window, cx));
        Ok(Self { view, ready })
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
        ensure!(
            self.ready.load(Ordering::Acquire),
            "Editor is still loading"
        );
        let (send, receive) = mpsc::channel(1);
        self.view.read(cx).evaluate_script_with_callback(
            "window.chatboxEditor?.read()",
            move |json| {
                let _ = send.try_send(json);
            },
        )?;
        Ok(receive)
    }
}
