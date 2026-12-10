#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod ble;
mod bpm_value;
mod chatbox;
mod config;
mod gui;
mod heart_chart;
mod heart_rate;
mod http_reporter;
mod i18n;
mod keep_alive;
mod log_buffer;
mod osc;
mod single_instance;

use std::borrow::Cow;
use std::sync::{mpsc as std_mpsc, Arc};
use std::time::Duration;

use anyhow::Context as _;
use gpui::{
    div, point, px, size, AnyView, AppContext as _, Application, AssetSource, Context, Entity,
    IntoElement, ParentElement as _, Render, SharedString, Styled as _, TitlebarOptions, Window,
    WindowBackgroundAppearance, WindowBounds, WindowOptions,
};
use gpui_component::{scroll::ScrollbarShow, Root, Theme, ThemeMode};
use tokio::runtime::Runtime;
use tracing_subscriber::{fmt, EnvFilter};

const RUNTIME_SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(2);
const APP_ICON_SVG: &[u8] = include_bytes!("../assets/app-icon.svg");
const DEBUG_ICON_SVG: &[u8] = include_bytes!("../assets/icons/square-terminal.svg");
const CHATBOX_ICON_SVG: &[u8] = include_bytes!("../assets/icons/message-square.svg");
const LOADER_ICON_SVG: &[u8] = include_bytes!("../assets/icons/loader-circle.svg");

struct AppAssets;

impl AssetSource for AppAssets {
    fn load(&self, path: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
        Ok(match path {
            "app-icon.svg" => Some(Cow::Borrowed(APP_ICON_SVG)),
            "icons/square-terminal.svg" => Some(Cow::Borrowed(DEBUG_ICON_SVG)),
            "icons/message-square.svg" => Some(Cow::Borrowed(CHATBOX_ICON_SVG)),
            "icons/loader-circle.svg" => Some(Cow::Borrowed(LOADER_ICON_SVG)),
            _ => None,
        })
    }

    fn list(&self, path: &str) -> gpui::Result<Vec<SharedString>> {
        Ok(if path.is_empty() {
            vec![
                SharedString::from("app-icon.svg"),
                SharedString::from("icons/square-terminal.svg"),
                SharedString::from("icons/message-square.svg"),
                SharedString::from("icons/loader-circle.svg"),
            ]
        } else {
            Vec::new()
        })
    }
}

struct AppRoot {
    view: Entity<app::FastHeartApp>,
}

impl Render for AppRoot {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let modal_layer = Root::render_modal_layer(window, cx);
        let dashboard_style = div().size_full().style().clone();

        div()
            .relative()
            .size_full()
            .child(AnyView::from(self.view.clone()).cached(dashboard_style))
            .children(modal_layer)
    }
}

fn main() -> anyhow::Result<()> {
    // GPUI 0.2 draws its DirectComposition target above child HWNDs, covering
    // the embedded WebView2. Use GPUI's HWND swap chain until zed#66368 is available.
    #[cfg(target_os = "windows")]
    std::env::set_var("GPUI_DISABLE_DIRECT_COMPOSITION", "1");

    init_logging();

    let mut primary_instance = match single_instance::acquire().context(i18n::t(
        i18n::default_language(),
        i18n::keys::STARTUP_SINGLE_INSTANCE_FAILED,
    ))? {
        single_instance::InstanceStatus::Primary(instance) => instance,
        single_instance::InstanceStatus::Existing => return Ok(()),
    };
    let activation_rx = primary_instance.take_activation_rx();

    let runtime = Arc::new(Runtime::new().context(i18n::t(
        i18n::default_language(),
        i18n::keys::STARTUP_RUNTIME_FAILED,
    ))?);
    let shutdown_signal_rx = spawn_shutdown_signal_listener(&runtime);
    let gpui_app = Application::new().with_assets(AppAssets);
    let app_runtime = Arc::clone(&runtime);

    gpui_app.run(move |cx| {
        gpui_component::init(cx);
        chatbox::prepare_highlighting();

        let window_height = cx
            .primary_display()
            .map_or(gui::PREFERRED_WINDOW_HEIGHT, |display| {
                // Display bounds include the system bars, so leave room for them.
                gui::PREFERRED_WINDOW_HEIGHT.min(display.bounds().size.height - px(64.))
            });
        let window_options = WindowOptions {
            window_bounds: Some(WindowBounds::centered(size(px(980.), window_height), cx)),
            titlebar: Some(TitlebarOptions {
                appears_transparent: true,
                traffic_light_position: Some(point(px(16.), px(16.))),
                ..Default::default()
            }),
            window_background: WindowBackgroundAppearance::Opaque,
            ..Default::default()
        };
        let runtime = Arc::clone(&app_runtime);

        cx.open_window(window_options, |window, cx| {
            window.activate_window();
            window.set_window_title(i18n::t(i18n::default_language(), i18n::keys::APP_TITLE));
            window.on_window_should_close(cx, |_, cx| {
                cx.quit();
                true
            });
            Theme::change(ThemeMode::Light, Some(window), cx);
            Theme::global_mut(cx).scrollbar_show = ScrollbarShow::Always;
            let view = cx.new(|cx| {
                app::FastHeartApp::new(window, cx, runtime, activation_rx, shutdown_signal_rx)
            });
            let app_root = cx.new(|_| AppRoot { view });
            cx.new(|cx| Root::new(app_root.into(), window, cx))
        })
        .unwrap_or_else(|error| {
            panic!(
                "{}: {error}",
                i18n::t(
                    i18n::default_language(),
                    i18n::keys::STARTUP_OPEN_WINDOW_FAILED,
                )
            )
        });

        #[cfg(all(target_os = "macos", debug_assertions))]
        if std::env::var("VRCHAT_FAST_HEART_DEV_RUN").as_deref() == Ok("1") {
            cx.activate(true);
        }
    });

    if let Ok(runtime) = Arc::try_unwrap(runtime) {
        runtime.shutdown_timeout(RUNTIME_SHUTDOWN_TIMEOUT);
    }

    Ok(())
}

fn spawn_shutdown_signal_listener(runtime: &Runtime) -> std_mpsc::Receiver<()> {
    let (shutdown_tx, shutdown_rx) = std_mpsc::channel();
    runtime.spawn(async move {
        wait_for_shutdown_signal().await;
        let _ = shutdown_tx.send(());
    });
    shutdown_rx
}

#[cfg(unix)]
async fn wait_for_shutdown_signal() {
    match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
        Ok(mut terminate) => {
            tokio::select! {
                _ = tokio::signal::ctrl_c() => {}
                _ = terminate.recv() => {}
            }
        }
        Err(_) => {
            let _ = tokio::signal::ctrl_c().await;
        }
    }
}

#[cfg(not(unix))]
async fn wait_for_shutdown_signal() {
    let _ = tokio::signal::ctrl_c().await;
}

fn init_logging() {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("warn"));
    let _ = fmt().with_env_filter(filter).try_init();
}
