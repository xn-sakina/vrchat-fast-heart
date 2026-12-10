use std::{
    borrow::Cow,
    cell::{Cell, RefCell},
    rc::Rc,
    time::{Duration, Instant},
};

#[cfg(target_os = "windows")]
use anyhow::Context as _;
use anyhow::Result;
use futures::{
    future::{select, Either, Shared},
    pin_mut, FutureExt as _,
};
use gpui::{App, AppContext as _, AsyncWindowContext, Entity, Focusable as _, Task, Window};
use gpui_component::{webview::WebView, ActiveTheme as _};
use tokio::sync::{mpsc, watch};
use wry::{
    http::{Response, StatusCode},
    WebViewBuilder,
};
#[cfg(target_os = "windows")]
use wry::{
    raw_window_handle::{HandleError, RawWindowHandle, Win32WindowHandle, WindowHandle},
    WebViewBuilderExtWindows as _,
};
#[cfg(compressed_editor_assets)]
use {flate2::bufread::GzDecoder, std::io::Read as _};

use super::{script::SyntaxDiagnostic, MAX_CODE_BYTES};

macro_rules! editor_asset {
    ($name:literal) => {{
        #[cfg(compressed_editor_assets)]
        let bytes = include_bytes!(concat!(env!("OUT_DIR"), "/chatbox-editor/", $name, ".gz"));
        #[cfg(not(compressed_editor_assets))]
        let bytes = include_bytes!(concat!(env!("OUT_DIR"), "/chatbox-editor/", $name));
        bytes as &'static [u8]
    }};
}
#[cfg(not(target_os = "windows"))]
const EDITOR_ORIGIN: &str = "chatbox-editor://localhost";
#[cfg(target_os = "windows")]
const IPC_ORIGIN: &str = "http://chatbox-editor.localhost";
#[cfg(not(target_os = "windows"))]
const IPC_ORIGIN: &str = EDITOR_ORIGIN;
const MAX_CLIPBOARD_BYTES: usize = MAX_CODE_BYTES;
const MAX_IPC_BYTES: usize = MAX_CLIPBOARD_BYTES * 6 + 256;
const CLIPBOARD_QUEUE_SIZE: usize = 8;
const IPC_REQUESTS_PER_SECOND: u8 = 32;
const MAX_SOURCE_REPLY_BYTES: usize = MAX_CODE_BYTES * 6 + 64;
const HTML: &str = r#"<meta name="viewport" content="width=device-width, initial-scale=1">
<link rel="stylesheet" href="/editor.css">
<style>
  html, body, #editor { height: 100%; margin: 0; overflow: hidden; }
  body { font: 13px system-ui; color-scheme: light dark; }
  #editor .margin-view-overlays .line-numbers { margin-left: 3px; }
</style>
<div id="editor"></div>
<script type="application/json" id="settings">"#;

struct ClipboardSession {
    id: u32,
    requests: mpsc::Sender<ClipboardRequest>,
}

pub(crate) type WebCodeEditorLoad = Shared<Task<Result<Rc<WebCodeEditor>, Rc<anyhow::Error>>>>;

#[cfg(target_os = "windows")]
struct Win32EditorParent(Win32WindowHandle);

#[cfg(target_os = "windows")]
impl wry::raw_window_handle::HasWindowHandle for Win32EditorParent {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        use windows::Win32::{Foundation::HWND, UI::WindowsAndMessaging::IsWindow};

        if unsafe { IsWindow(HWND(self.0.hwnd.get() as _)) }.as_bool() {
            // SAFETY: The HWND is valid on the current thread and Wry copies it before yielding.
            Ok(unsafe { WindowHandle::borrow_raw(RawWindowHandle::Win32(self.0)) })
        } else {
            Err(HandleError::Unavailable)
        }
    }
}

#[cfg(target_os = "windows")]
fn webview2_data_dir() -> Result<std::path::PathBuf> {
    let local_app_data = std::env::var_os("LOCALAPPDATA")
        .map(std::path::PathBuf::from)
        .filter(|path| path.is_absolute())
        .context("LOCALAPPDATA does not identify an absolute directory")?;
    let directory = local_app_data
        .join(crate::config::APP_NAME)
        .join("WebView2");
    std::fs::create_dir_all(&directory).with_context(|| {
        format!(
            "Could not create the WebView2 data directory {}",
            directory.display()
        )
    })?;
    Ok(directory)
}

pub(crate) struct WebCodeEditor {
    view: Entity<WebView>,
    ready: watch::Receiver<bool>,
    next_session: Cell<u32>,
    clipboard: Rc<RefCell<Option<ClipboardSession>>>,
}

pub(crate) struct WebEditorSession {
    host: Rc<WebCodeEditor>,
    id: u32,
    _clipboard_task: Task<()>,
}

impl WebCodeEditor {
    pub(crate) fn runtime_available() -> bool {
        #[cfg(target_os = "windows")]
        {
            match wry::webview_version() {
                Ok(version) => !version.trim().is_empty(),
                Err(error) => {
                    tracing::debug!(%error, "Could not detect the WebView2 Runtime");
                    false
                }
            }
        }

        #[cfg(not(target_os = "windows"))]
        true
    }

    pub(crate) fn load(window: &Window, cx: &App) -> WebCodeEditorLoad {
        let color = gpui::Rgba::from(cx.theme().background);
        window
            .spawn(cx, async move |cx| {
                Self::new(color, cx).await.map(Rc::new).map_err(Rc::new)
            })
            .shared()
    }

    async fn new(color: gpui::Rgba, cx: &mut AsyncWindowContext) -> Result<Self> {
        let (ready, receive) = watch::channel(false);
        let channel = |value: f32| (value * 255.).round() as u8;
        let active_clipboard = Rc::new(RefCell::new(None::<ClipboardSession>));
        let clipboard = active_clipboard.clone();
        let ipc_token = uuid::Uuid::new_v4().to_string();
        let nonce = uuid::Uuid::new_v4().to_string();
        let ipc_budget = Cell::new((Instant::now(), 0));
        let encoded = serde_json::json!({
            "maxCodeBytes": MAX_CODE_BYTES,
            "macOS": cfg!(target_os = "macos"),
            "ipcToken": &ipc_token,
            "maxClipboardBytes": MAX_CLIPBOARD_BYTES,
            "clipboardQueueSize": CLIPBOARD_QUEUE_SIZE,
        })
        .to_string()
        .replace('<', "\\u003c");
        let html = format!(
            r#"<!doctype html>
<meta charset="utf-8">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; script-src 'nonce-{nonce}' 'wasm-unsafe-eval'; style-src 'self' 'unsafe-inline'; font-src data:; img-src data:; worker-src 'self'; frame-src 'none'; base-uri 'none'; form-action 'none'">
{HTML}{encoded}</script><script nonce="{nonce}" src="/editor.js" defer></script>"#
        )
        .into_bytes();
        #[cfg(target_os = "windows")]
        let mut web_context = wry::WebContext::new(Some(
            cx.background_executor()
                .spawn(async { webview2_data_dir() })
                .await?,
        ));
        #[cfg(target_os = "windows")]
        let builder = WebViewBuilder::new_with_web_context(&mut web_context);
        #[cfg(not(target_os = "windows"))]
        let builder = WebViewBuilder::new();
        #[cfg(not(target_os = "windows"))]
        let builder = builder.with_url(format!("{EDITOR_ORIGIN}/"));
        let builder = builder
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
                    return asset_error(StatusCode::NOT_FOUND);
                }
                editor_response(uri.path(), &html)
            })
            .with_devtools(false)
            .with_visible(false)
            .with_focused(false)
            .with_background_color((channel(color.r), channel(color.g), channel(color.b), 255))
            .with_incognito(true)
            .with_hotkeys_zoom(false)
            .with_navigation_handler(|url| is_editor_url(&url))
            .with_new_window_req_handler(|_, _| wry::NewWindowResponse::Deny)
            .with_download_started_handler(|_, _| false)
            .with_ipc_handler(move |request| {
                if !is_editor_url(&request.uri().to_string()) || !admit_request(&ipc_budget) {
                    return;
                }
                match parse_editor_request(request.body(), &ipc_token) {
                    Some(EditorRequest::Ready) => {
                        ready.send_replace(true);
                    }
                    Some(EditorRequest::Clipboard { session, operation }) => {
                        if let Some(active) =
                            clipboard.borrow().as_ref().filter(|s| s.id == session)
                        {
                            let _ = active.requests.try_send(operation);
                        }
                    }
                    _ => {}
                }
            });
        #[cfg(target_os = "windows")]
        let view = {
            use wry::raw_window_handle::HasWindowHandle;

            let parent =
                cx.update(
                    |window, _| match HasWindowHandle::window_handle(window)?.as_raw() {
                        RawWindowHandle::Win32(handle) => Ok(Win32EditorParent(handle)),
                        _ => Err(HandleError::NotSupported),
                    },
                )??;
            // Wry can pump Win32 messages while initializing IPC. Release GPUI's
            // window and app borrows before creating WebView2.
            let editor = builder
                .with_browser_accelerator_keys(false)
                .build_as_child_async(&parent)
                .await?;
            cx.update(|window, cx| cx.new(|cx| WebView::new(editor, window, cx)))?
        };
        #[cfg(not(target_os = "windows"))]
        let view = cx.update(|window, cx| {
            let editor = builder.build_as_child(window)?;
            Ok::<_, wry::Error>(cx.new(|cx| WebView::new(editor, window, cx)))
        })??;
        Ok(Self {
            view,
            ready: receive,
            next_session: Cell::new(0),
            clipboard: active_clipboard,
        })
    }

    #[cfg(target_os = "windows")]
    pub(crate) fn present(&self, bounds: gpui::Bounds<gpui::Pixels>, cx: &App) -> Result<()> {
        use wry::dpi::{LogicalPosition, LogicalSize};

        let view = self.view.read(cx);
        view.set_bounds(wry::Rect {
            size: LogicalSize::new(f64::from(bounds.size.width), f64::from(bounds.size.height))
                .into(),
            position: LogicalPosition::new(f64::from(bounds.origin.x), f64::from(bounds.origin.y))
                .into(),
        })?;
        // WebView2 can stay blank if it first navigates while hidden.
        view.set_visible(true)?;
        if !*self.ready.borrow() {
            wry::WebView::load_url(view, &format!("{IPC_ORIGIN}/"))?;
        }
        Ok(())
    }

    pub(crate) fn hide(&self, cx: &mut App) {
        self.view.update(cx, |view, _| view.hide());
    }

    pub(crate) async fn wait_until_ready(
        &self,
        retry: bool,
        cx: &mut AsyncWindowContext,
    ) -> Result<()> {
        let mut ready = self.ready.clone();
        if *ready.borrow() {
            return Ok(());
        }
        if retry {
            cx.update(|_, cx| self.view.read(cx).reload())??;
        }
        let timeout = cx.background_executor().timer(Duration::from_secs(5));
        let receive = ready.wait_for(|ready| *ready);
        pin_mut!(receive);
        match select(receive, timeout).await {
            Either::Left((result, _)) => {
                result?;
            }
            Either::Right(_) => anyhow::bail!("JavaScript editor did not become ready"),
        }
        Ok(())
    }

    pub(crate) fn start(
        self: &Rc<Self>,
        source: &str,
        enabled: bool,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<WebEditorSession> {
        anyhow::ensure!(self.clipboard.borrow().is_none(), "OSC editor already open");
        let id = self.next_session.get().wrapping_add(1);
        self.next_session.set(id);
        let too_long = source.len() > MAX_CODE_BYTES;
        let mut end = source.len().min(MAX_CODE_BYTES);
        while !source.is_char_boundary(end) {
            end -= 1;
        }
        let arguments = serde_json::json!({
            "id": id,
            "code": &source[..end],
            "tooLong": too_long,
            "enabled": enabled,
            "dark": cx.theme().is_dark(),
        });
        let (requests, mut receive) = mpsc::channel(CLIPBOARD_QUEUE_SIZE);
        self.view
            .read(cx)
            .evaluate_script(&format!("window.chatboxEditor?.open({arguments})"))?;
        *self.clipboard.borrow_mut() = Some(ClipboardSession { id, requests });

        let weak_view = self.view.downgrade();
        let window = window.window_handle();
        let clipboard_task = cx.spawn(async move |cx| {
            while let Some(request) = receive.recv().await {
                let Ok(true) = window.update(cx, |_, window, cx| {
                    let Some(view) = weak_view.upgrade() else {
                        return false;
                    };
                    let view = view.read(cx);
                    let allowed = window.is_window_active()
                        && view.visible()
                        && editor_has_focus(view, window, cx);
                    handle_clipboard(request, id, view, allowed, cx);
                    true
                }) else {
                    break;
                };
            }
        });
        Ok(WebEditorSession {
            host: self.clone(),
            id,
            _clipboard_task: clipboard_task,
        })
    }
}

impl WebEditorSession {
    pub(crate) fn view(&self) -> &Entity<WebView> {
        &self.host.view
    }

    pub(crate) fn close(self, cx: &mut App) {
        self.revoke_clipboard();
        self.view().update(cx, |view, _| {
            view.hide();
            let _ = view.evaluate_script(&format!("window.chatboxEditor?.close({})", self.id));
        });
    }

    fn revoke_clipboard(&self) {
        let mut clipboard = self.host.clipboard.borrow_mut();
        if clipboard
            .as_ref()
            .is_some_and(|session| session.id == self.id)
        {
            clipboard.take();
        }
    }

    pub(crate) fn focus(&self, window: &mut Window, cx: &App) {
        let view = self.view().read(cx);
        view.focus_handle(cx).focus(window);
        let _ = view.focus();
        let _ = view.evaluate_script(&format!("window.chatboxEditor?.focus({})", self.id));
    }

    pub(crate) fn set_enabled(&self, enabled: bool, cx: &App) {
        let _ = self.view().read(cx).evaluate_script(&format!(
            "window.chatboxEditor?.setEnabled({}, {enabled})",
            self.id
        ));
    }

    pub(crate) fn read_source(&self, cx: &App) -> Result<mpsc::Receiver<String>> {
        self.evaluate(&format!("window.chatboxEditor?.read({})", self.id), cx)
    }

    fn evaluate(&self, script: &str, cx: &App) -> Result<mpsc::Receiver<String>> {
        let (send, receive) = mpsc::channel(1);
        self.view()
            .read(cx)
            .evaluate_script_with_callback(script, move |json| {
                if json.len() <= MAX_SOURCE_REPLY_BYTES {
                    let _ = send.try_send(json);
                }
            })?;
        Ok(receive)
    }

    pub(crate) fn show_syntax_error(&self, diagnostic: &SyntaxDiagnostic, cx: &App) -> Result<()> {
        let argument = serde_json::to_string(diagnostic)?;
        self.view().read(cx).evaluate_script(&format!(
            "window.chatboxEditor?.showSyntaxError({}, {argument})",
            self.id
        ))?;
        Ok(())
    }
}

impl Drop for WebEditorSession {
    fn drop(&mut self) {
        self.revoke_clipboard();
    }
}

fn editor_response(path: &str, html: &[u8]) -> Response<Cow<'static, [u8]>> {
    let (mime, body) = match path {
        "/" => ("text/html; charset=utf-8", Cow::Owned(html.to_vec())),
        _ => {
            let (mime, asset) = match path {
                "/editor.css" => ("text/css", editor_asset!("editor.css")),
                "/editor.js" => ("text/javascript", editor_asset!("editor.js")),
                "/editor.worker.js" => ("text/javascript", editor_asset!("editor.worker.js")),
                "/typescript.worker.js" => {
                    ("text/javascript", editor_asset!("typescript.worker.js"))
                }
                _ => return asset_error(StatusCode::NOT_FOUND),
            };
            #[cfg(compressed_editor_assets)]
            let body = {
                let mut decoded = Vec::new();
                if let Err(error) = GzDecoder::new(asset).read_to_end(&mut decoded) {
                    tracing::error!(%path, %error, "Could not decompress chatbox editor asset");
                    return asset_error(StatusCode::INTERNAL_SERVER_ERROR);
                }
                Cow::Owned(decoded)
            };
            #[cfg(not(compressed_editor_assets))]
            let body = Cow::Borrowed(asset);
            (mime, body)
        }
    };
    Response::builder()
        .header("Content-Type", mime)
        .header("Cache-Control", "no-store")
        .header("X-Content-Type-Options", "nosniff")
        .header("Referrer-Policy", "no-referrer")
        .header(
            "Permissions-Policy",
            "clipboard-read=(), clipboard-write=(), camera=(), microphone=(), geolocation=()",
        )
        .body(body)
        .unwrap()
}

fn asset_error(status: StatusCode) -> Response<Cow<'static, [u8]>> {
    Response::builder()
        .status(status)
        .body(Cow::Borrowed(&[] as &[u8]))
        .unwrap()
}

fn is_editor_url(url: &str) -> bool {
    url.strip_suffix('/').unwrap_or(url) == IPC_ORIGIN
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct EditorMessage {
    token: String,
    request: EditorRequest,
}

#[derive(serde::Deserialize)]
#[serde(tag = "type", rename_all = "lowercase", deny_unknown_fields)]
enum EditorRequest {
    Ready,
    Clipboard {
        session: u32,
        operation: ClipboardRequest,
    },
}

#[derive(serde::Deserialize)]
#[serde(tag = "type", rename_all = "lowercase", deny_unknown_fields)]
enum ClipboardRequest {
    Copy { text: String },
    Cut { text: String, id: u32 },
    Paste { id: u32 },
}

fn parse_editor_request(body: &str, token: &str) -> Option<EditorRequest> {
    if body.len() > MAX_IPC_BYTES {
        return None;
    }
    let message: EditorMessage = serde_json::from_str(body).ok()?;
    if message.token != token {
        return None;
    }
    match &message.request {
        EditorRequest::Clipboard {
            operation: ClipboardRequest::Copy { text } | ClipboardRequest::Cut { text, .. },
            ..
        } if text.is_empty() || text.len() > MAX_CLIPBOARD_BYTES => None,
        _ => Some(message.request),
    }
}

fn admit_request(budget: &Cell<(Instant, u8)>) -> bool {
    let (mut start, mut count) = budget.get();
    if start.elapsed() >= Duration::from_secs(1) {
        start = Instant::now();
        count = 0;
    }
    if count >= IPC_REQUESTS_PER_SECOND {
        return false;
    }
    budget.set((start, count + 1));
    true
}

fn handle_clipboard(
    request: ClipboardRequest,
    session: u32,
    view: &WebView,
    allowed: bool,
    cx: &App,
) {
    let (id, result) = match request {
        ClipboardRequest::Copy { text } => {
            if allowed {
                write_clipboard(&text, cx);
            }
            return;
        }
        ClipboardRequest::Cut { text, id } => {
            let written = allowed && write_clipboard(&text, cx);
            (id, serde_json::json!(written))
        }
        ClipboardRequest::Paste { id } => {
            let text = allowed
                .then(|| read_clipboard(cx))
                .flatten()
                .filter(|text| text.len() <= MAX_CLIPBOARD_BYTES);
            (id, serde_json::json!(text))
        }
    };
    // The function and argument positions are fixed. Clipboard bytes only
    // appear inside the JSON string produced by serde_json.
    let _ = view.evaluate_script(&format!(
        "window.chatboxEditor?.completeClipboard({session}, {id}, {result})"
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
fn editor_has_focus(view: &WebView, _: &Window, _: &App) -> bool {
    use objc2_app_kit::NSView;
    use wry::WebViewExtMacOS as _;

    let view = view.webview();
    let content: &NSView = &view;
    !view.isHiddenOrHasHiddenAncestor()
        && view
            .window()
            .and_then(|window| window.firstResponder())
            .and_then(|responder| responder.downcast::<NSView>().ok())
            .is_some_and(|responder| &*responder == content || responder.isDescendantOf(content))
}

#[cfg(target_os = "windows")]
fn editor_has_focus(view: &WebView, _: &Window, _: &App) -> bool {
    use windows::Win32::{
        Foundation::HWND,
        UI::WindowsAndMessaging::{GetGUIThreadInfo, IsChild, GUITHREADINFO},
    };
    use wry::WebViewExtWindows as _;

    let mut parent = Default::default();
    if unsafe { view.controller().ParentWindow(&mut parent) }.is_err() {
        return false;
    }
    let parent = HWND(parent.0);
    // The focused child can belong to WebView2's foreground GUI thread.
    let mut gui = GUITHREADINFO {
        cbSize: std::mem::size_of::<GUITHREADINFO>() as u32,
        ..Default::default()
    };
    if unsafe { GetGUIThreadInfo(0, &mut gui) }.is_err() {
        return false;
    }
    let focus = gui.hwndFocus;
    !parent.0.is_null()
        && !focus.0.is_null()
        && (parent == focus || unsafe { IsChild(parent, focus) }.as_bool())
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn editor_has_focus(view: &WebView, window: &Window, cx: &App) -> bool {
    view.focus_handle(cx).is_focused(window)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offline_editor_serves_styles_scripts_and_workers() {
        for (path, mime, expected) in [
            ("/editor.css", "text/css", ".monaco-editor"),
            ("/editor.js", "text/javascript", "chatboxEditor"),
            ("/editor.worker.js", "text/javascript", "computeDiff"),
            (
                "/typescript.worker.js",
                "text/javascript",
                "getSyntacticDiagnostics",
            ),
        ] {
            let response = editor_response(path, &[]);
            assert_eq!(response.status(), StatusCode::OK, "{path}");
            assert_eq!(response.headers()["Content-Type"], mime, "{path}");
            assert_eq!(
                matches!(response.body(), Cow::Owned(_)),
                cfg!(compressed_editor_assets),
                "{path}"
            );
            let body = std::str::from_utf8(response.body()).unwrap();
            assert!(body.contains(expected), "{path}");
        }
    }

    #[test]
    fn clipboard_messages_require_their_document_token_and_schema() {
        let root = format!("{IPC_ORIGIN}/");
        assert!(is_editor_url(&root));
        assert!(!is_editor_url("https://example.com/"));
        assert!(!is_editor_url(&format!("{root}editor.js")));
        assert!(!is_editor_url(&format!("{root}?ignored=1")));

        let paste = r#"{"token":"test","request":{"type":"clipboard","session":1,"operation":{"type":"paste","id":1}}}"#;
        assert!(matches!(
            parse_editor_request(paste, "test"),
            Some(EditorRequest::Clipboard {
                session: 1,
                operation: ClipboardRequest::Paste { id: 1 }
            })
        ));
        assert!(parse_editor_request(paste, "another-editor").is_none());
        assert!(parse_editor_request(
            &paste.replace(r#""id":1"#, r#""id":1,"extra":true"#),
            "test"
        )
        .is_none());
        assert!(
            parse_editor_request(&paste.replace(r#""paste""#, r#""unknown""#), "test").is_none()
        );
    }

    #[test]
    fn clipboard_limits_decoded_text_and_rejects_requests_over_budget() {
        let message = serde_json::json!({
            "token": "test",
            "request": { "type": "clipboard", "session": 1, "operation": {
                "type": "copy", "text": "x".repeat(MAX_CLIPBOARD_BYTES + 1)
            }}
        });
        assert!(parse_editor_request(&message.to_string(), "test").is_none());
        assert!(parse_editor_request(&" ".repeat(MAX_IPC_BYTES + 1), "test").is_none());

        let budget = Cell::new((Instant::now(), IPC_REQUESTS_PER_SECOND));
        assert!(!admit_request(&budget));
        budget.set((
            Instant::now() - Duration::from_secs(2),
            IPC_REQUESTS_PER_SECOND,
        ));
        assert!(admit_request(&budget));
    }
}
