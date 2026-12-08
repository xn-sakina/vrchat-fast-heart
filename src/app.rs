use std::collections::VecDeque;
use std::rc::Rc;
use std::sync::{mpsc as std_mpsc, Arc, Mutex};
use std::time::Duration;

use gpui::{px, AppContext as _, Context, Entity, ScrollHandle, UniformListScrollHandle, Window};
use gpui_component::{
    input::{InputEvent, InputState},
    scroll::ScrollbarState,
    ContextModal as _,
};
use tokio::runtime::Runtime;
use tokio::sync::{mpsc, watch};
use tokio::task::{AbortHandle, JoinHandle};
use tokio_util::sync::CancellationToken;

use crate::ble::{self, BleCommand, ConnectedDevice, DiscoveredDevice};
use crate::chatbox::{ChatboxProgram, ChatboxSettings};
use crate::chatbox_editor::new_chatbox_input;
use crate::chatbox_script::Script;
use crate::chatbox_web_editor::WebCodeEditor;
use crate::config::{self, DraftSettings, Settings};
use crate::heart_chart::{HeartRateHistoryPoint, HEART_RATE_HISTORY_LIMIT};
use crate::heart_rate::HeartRateSnapshot;
use crate::http_reporter;
use crate::i18n::{self, Language};
use crate::keep_alive;
use crate::log_buffer::{LogBuffer, LogLevel};
use crate::osc;

const SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(3);
const BATCH_OSC_SEND_TIMEOUT: Duration = Duration::from_secs(5);
/// Poll background events and keep the dashboard chart moving when uncovered.
const UI_TICK: Duration = Duration::from_millis(16);
const EVENT_SEND_TIMEOUT: Duration = Duration::from_millis(250);

#[derive(Debug, Clone)]
pub enum BluetoothState {
    Unknown,
    Unavailable,
    PoweredOff,
    PoweredOn,
    Scanning,
    Error(String),
}

#[derive(Debug, Clone)]
pub enum DeviceState {
    None,
    Scanning,
    Connecting(String),
    Connected(ConnectedDevice),
    /// User-initiated disconnect in progress; carries the device id so the UI
    /// can keep showing the device while disabling the disconnect button.
    Disconnecting(ConnectedDevice),
    Unsupported(String, String),
    Disconnected(Option<String>),
}

#[derive(Debug, Clone)]
pub enum ReportState {
    Idle,
    Starting,
    Reporting,
    Stopping,
    Failed(String),
}

#[derive(Debug, Clone)]
pub enum HttpReceiverState {
    Disabled,
    Searching,
    Connected(u16),
    Warning(String),
}

#[derive(Debug, Clone)]
pub enum ConfigState {
    Clean,
    Dirty,
    Saving,
    Invalid(String),
}

#[derive(Debug, Clone)]
pub enum BatchOscFeedback {
    Sending,
    Success(usize),
    Error(String),
}

#[derive(Debug, Clone)]
pub enum AppEvent {
    BluetoothStateChanged(BluetoothState),
    DevicesUpdated(Vec<DiscoveredDevice>),
    DeviceConnecting(String),
    DeviceConnected(ConnectedDevice),
    DeviceUnsupported {
        device_id: String,
        reason: String,
    },
    DeviceDisconnected {
        device_id: Option<String>,
        reason: String,
        recoverable: bool,
    },
    HeartRateUpdated(HeartRateSnapshot),
    LastDeviceSaved {
        device_id: String,
        device_name: Option<String>,
    },
    ReportStarted,
    ReportSendFailed {
        error: String,
        failed_count: u8,
    },
    ReportStopped {
        reason: String,
        failed: bool,
        recoverable: bool,
    },
    HttpReceiverStateChanged {
        generation: u64,
        state: HttpReceiverState,
    },
    HttpReceiverSendFailed {
        generation: u64,
        port: u16,
        failed_count: u8,
    },
    ConfigSaved(Settings),
    ConfigSaveFailed(String),
    LanguageSaved(Language),
    LanguageSaveFailed(String),
    OscBatchSent {
        count: usize,
        target: String,
    },
    OscBatchSendFailed(String),
    Log(LogLevel, String),
}

enum PersistSuccess {
    Config(Settings),
    Language(Language),
    Silent,
}

struct PersistRequest {
    settings: Settings,
    success: PersistSuccess,
}

enum PendingWrite {
    Config(PersistRequest),
    Live(Arc<Mutex<Option<PersistRequest>>>),
}

struct SettingsWriter {
    queue: mpsc::Sender<PendingWrite>,
    pending_live: Option<Arc<Mutex<Option<PersistRequest>>>>,
}

impl SettingsWriter {
    fn submit(&mut self, mut request: PersistRequest) -> bool {
        if matches!(request.success, PersistSuccess::Config(_)) {
            if self.queue.try_send(PendingWrite::Config(request)).is_err() {
                return false;
            }
            self.pending_live = None;
            return true;
        }

        if let Some(pending) = &self.pending_live {
            let mut pending = pending.lock().expect("settings writer slot");
            if let Some(older) = pending.as_mut() {
                if matches!(request.success, PersistSuccess::Silent) {
                    std::mem::swap(&mut request.success, &mut older.success);
                }
                *older = request;
                return true;
            }
        }

        let pending = Arc::new(Mutex::new(Some(request)));
        if self
            .queue
            .try_send(PendingWrite::Live(pending.clone()))
            .is_err()
        {
            return false;
        }
        self.pending_live = Some(pending);
        true
    }
}

pub struct AppState {
    pub bluetooth: BluetoothState,
    pub device: DeviceState,
    pub report: ReportState,
    pub http_receiver: HttpReceiverState,
    pub config: ConfigState,
    pub settings: Settings,
    pub draft_settings: DraftSettings,
    pub devices: Vec<DiscoveredDevice>,
    pub latest_heart_rate: Option<HeartRateSnapshot>,
    pub heart_rate_history: VecDeque<HeartRateHistoryPoint>,
    pub resume_report_after_reconnect: bool,
    pub logs: LogBuffer,
    pub shutting_down: bool,
}

impl AppState {
    fn new(settings: Settings) -> Self {
        let draft_settings = DraftSettings::from(&settings);
        let mut logs = LogBuffer::new(600);
        match config::settings_path() {
            Ok(path) => logs.push(
                LogLevel::Info,
                i18n::tf(
                    settings.language,
                    i18n::keys::LOG_CONFIG_FILE,
                    &[("path", path.display().to_string())],
                ),
            ),
            Err(error) => logs.push(
                LogLevel::Warn,
                i18n::tf(
                    settings.language,
                    i18n::keys::LOG_CONFIG_PATH_FAILED,
                    &[("error", error.to_string())],
                ),
            ),
        }

        Self {
            bluetooth: BluetoothState::Unknown,
            device: DeviceState::None,
            report: ReportState::Idle,
            http_receiver: HttpReceiverState::Disabled,
            config: ConfigState::Clean,
            settings,
            draft_settings,
            devices: Vec::new(),
            latest_heart_rate: None,
            heart_rate_history: VecDeque::with_capacity(HEART_RATE_HISTORY_LIMIT),
            resume_report_after_reconnect: false,
            logs,
            shutting_down: false,
        }
    }
    fn push_heart_rate_history(&mut self, snapshot: &HeartRateSnapshot) {
        if self.heart_rate_history.len() >= HEART_RATE_HISTORY_LIMIT {
            self.heart_rate_history.pop_front();
        }
        self.heart_rate_history.push_back(HeartRateHistoryPoint {
            bpm: snapshot.bpm,
            received_at: snapshot.received_at,
        });
    }
}

pub struct FastHeartApp {
    runtime: Arc<Runtime>,
    pub(crate) state: AppState,
    event_rx: mpsc::Receiver<AppEvent>,
    event_tx: mpsc::Sender<AppEvent>,
    ble_cmd_tx: mpsc::Sender<BleCommand>,
    shutdown: CancellationToken,
    heart_rate_tx: watch::Sender<Option<HeartRateSnapshot>>,
    osc_debug_tx: watch::Sender<bool>,
    chatbox_tx: watch::Sender<Option<Arc<ChatboxProgram>>>,
    chatbox_script: Arc<Script>,
    report_cancel: Option<CancellationToken>,
    http_receiver_cancel: Option<CancellationToken>,
    http_receiver_generation: u64,
    ble_handle: Option<JoinHandle<()>>,
    keep_alive_handle: Option<JoinHandle<()>>,
    report_handle: Option<JoinHandle<()>>,
    http_receiver_handle: Option<JoinHandle<()>>,
    settings_writer: Option<SettingsWriter>,
    settings_writer_handle: Option<JoinHandle<()>>,
    retired_task_handles: Vec<JoinHandle<()>>,
    pub(crate) host_input: Entity<InputState>,
    pub(crate) port_input: Entity<InputState>,
    pub(crate) path_input: Entity<InputState>,
    pub(crate) batch_osc_input: Entity<InputState>,
    pub(crate) next_chatbox_input: Option<Entity<InputState>>,
    pub(crate) chatbox_web_editor: Option<Rc<WebCodeEditor>>,
    pub(crate) chatbox_validation_slot: Arc<tokio::sync::Mutex<()>>,
    pub(crate) batch_osc_feedback: Option<BatchOscFeedback>,
    pub(crate) batch_osc_sending: bool,
    pub(crate) main_scroll_handle: ScrollHandle,
    pub(crate) main_scrollbar_state: ScrollbarState,
    pub(crate) device_scroll_handle: ScrollHandle,
    pub(crate) device_scrollbar_state: ScrollbarState,
    pub(crate) log_scroll_handle: UniformListScrollHandle,
    pub(crate) log_scrollbar_state: ScrollbarState,
    pub(crate) log_should_scroll_to_bottom: bool,
    pending_user_connect_id: Option<String>,
    _subscriptions: Vec<gpui::Subscription>,
}

impl FastHeartApp {
    pub fn new(
        window: &mut Window,
        cx: &mut Context<Self>,
        runtime: Arc<Runtime>,
        activation_rx: std_mpsc::Receiver<()>,
        shutdown_signal_rx: std_mpsc::Receiver<()>,
    ) -> Self {
        let (event_tx, event_rx) = mpsc::channel(512);
        // One explicit config save and one coalesced live write on each side of it.
        let (settings_save_tx, settings_save_rx) = mpsc::channel(3);
        let settings = match config::load_settings() {
            Ok(settings) => settings,
            Err(error) => {
                let _ = event_tx.try_send(AppEvent::Log(
                    LogLevel::Error,
                    i18n::tf(
                        Settings::default().language,
                        i18n::keys::LOG_CONFIG_LOAD_FAILED_DEFAULT,
                        &[("error", error.to_string())],
                    ),
                ));
                Settings::default()
            }
        };
        window.set_window_title(i18n::t(settings.language, i18n::keys::APP_TITLE));
        let mut state = AppState::new(settings.clone());
        let (heart_rate_tx, _heart_rate_rx) = watch::channel(None);
        let (osc_debug_tx, _osc_debug_rx) = watch::channel(false);
        let chatbox_script = Arc::new(settings.chatbox.script());
        let chatbox_program = ChatboxProgram::from_settings(&settings.chatbox, &chatbox_script);
        let (chatbox_tx, _) = watch::channel(chatbox_program);
        let shutdown = CancellationToken::new();

        let (ble_cmd_tx, ble_cmd_rx) = mpsc::channel(32);
        let ble_handle = runtime.spawn(ble::run_ble_manager(
            event_tx.clone(),
            ble_cmd_rx,
            heart_rate_tx.clone(),
            settings.clone(),
            shutdown.child_token(),
        ));
        let keep_alive_handle = runtime.spawn(keep_alive::run_keep_alive(
            event_tx.clone(),
            settings.language,
            shutdown.child_token(),
        ));
        let settings_writer_handle = runtime.spawn(run_settings_writer(
            settings_save_rx,
            event_tx.clone(),
            settings.clone(),
        ));
        let (http_receiver_cancel, http_receiver_handle) = if settings.http_receiver_enabled {
            let cancel = shutdown.child_token();
            state.http_receiver = HttpReceiverState::Searching;
            let handle = runtime.spawn(http_reporter::run(
                1,
                heart_rate_tx.subscribe(),
                event_tx.clone(),
                settings.language,
                cancel.clone(),
            ));
            (Some(cancel), Some(handle))
        } else {
            (None, None)
        };

        let host_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("127.0.0.1")
                .default_value(settings.osc_host.clone())
        });
        let port_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("9000")
                .default_value(settings.osc_port.to_string())
        });
        let path_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("/avatar/parameters/HeartRate")
                .default_value(settings.osc_path.clone())
        });
        let batch_osc_input = cx.new(|cx| {
            InputState::new(window, cx)
                .multi_line()
                .rows(9)
                .soft_wrap(false)
                .placeholder("{\n  \"/avatar/parameters/Example\": true\n}")
                .default_value(settings.debug_osc_json.clone())
        });
        let next_chatbox_input = Some(new_chatbox_input(&settings.chatbox.template, window, cx));
        let mut _subscriptions = vec![
            subscribe_input(cx, window, &host_input, |this, value| {
                this.state.draft_settings.osc_host = value;
            }),
            subscribe_input(cx, window, &port_input, |this, value| {
                this.state.draft_settings.osc_port = value;
            }),
            subscribe_input(cx, window, &path_input, |this, value| {
                this.state.draft_settings.osc_path = value;
            }),
        ];
        let subscribed_batch_osc_input = batch_osc_input.clone();
        _subscriptions.push(cx.subscribe_in(&batch_osc_input, window, {
            move |this, _, event: &InputEvent, _window, cx| {
                if matches!(event, InputEvent::Change) {
                    this.state.settings.debug_osc_json =
                        subscribed_batch_osc_input.read(cx).value().to_string();
                    if !this.batch_osc_sending && this.batch_osc_feedback.take().is_some() {
                        cx.notify();
                    }
                }
            }
        }));

        let _ = event_tx.try_send(AppEvent::Log(
            LogLevel::Info,
            i18n::t(settings.language, i18n::keys::LOG_APP_STARTED).to_owned(),
        ));
        let activation_rx = Arc::new(Mutex::new(activation_rx));
        let shutdown_signal_rx = Arc::new(Mutex::new(shutdown_signal_rx));
        let window_handle = window.window_handle();

        cx.spawn(async move |this, cx| loop {
            smol::Timer::after(UI_TICK).await;
            let activate_requested = drain_activation_requests(&activation_rx);
            let quit_requested = drain_signal_requests(&shutdown_signal_rx);
            let updated = cx.update_window(window_handle, |_, window, cx| {
                if activate_requested {
                    window.activate_window();
                }
                let modal_open = window.has_active_modal(cx);
                this.update(cx, |this, cx| {
                    if activate_requested {
                        this.push_log_key(LogLevel::Info, i18n::keys::LOG_DUPLICATE_LAUNCH_FOCUS);
                    }
                    let modal_changed = this.drain_events();
                    if quit_requested {
                        this.push_log_key(LogLevel::Info, i18n::keys::LOG_QUIT_SIGNAL_CLEANUP);
                        this.shutdown();
                        cx.quit();
                        return;
                    }
                    if !modal_open || modal_changed || activate_requested {
                        cx.notify();
                    }
                })
            });
            if !matches!(updated, Ok(Ok(()))) {
                break;
            }
        })
        .detach();

        let mut app = Self {
            runtime,
            state,
            event_rx,
            event_tx,
            ble_cmd_tx,
            shutdown,
            heart_rate_tx,
            osc_debug_tx,
            chatbox_tx,
            chatbox_script,
            report_cancel: None,
            http_receiver_cancel,
            http_receiver_generation: u64::from(settings.http_receiver_enabled),
            ble_handle: Some(ble_handle),
            keep_alive_handle: Some(keep_alive_handle),
            report_handle: None,
            http_receiver_handle,
            settings_writer: Some(SettingsWriter {
                queue: settings_save_tx,
                pending_live: None,
            }),
            settings_writer_handle: Some(settings_writer_handle),
            retired_task_handles: Vec::new(),
            host_input,
            port_input,
            path_input,
            batch_osc_input,
            next_chatbox_input,
            chatbox_web_editor: None,
            chatbox_validation_slot: Arc::default(),
            batch_osc_feedback: None,
            batch_osc_sending: false,
            main_scroll_handle: ScrollHandle::new(),
            main_scrollbar_state: ScrollbarState::default(),
            device_scroll_handle: ScrollHandle::new(),
            device_scrollbar_state: ScrollbarState::default(),
            log_scroll_handle: UniformListScrollHandle::new(),
            log_scrollbar_state: ScrollbarState::default(),
            log_should_scroll_to_bottom: true,
            pending_user_connect_id: None,
            _subscriptions,
        };
        app.recompute_config_state();
        app
    }

    // Keep processing events while a modal is open and redraw its affected controls.
    fn drain_events(&mut self) -> bool {
        let mut modal_changed = false;
        while let Ok(event) = self.event_rx.try_recv() {
            modal_changed |= matches!(
                event,
                AppEvent::OscBatchSent { .. }
                    | AppEvent::OscBatchSendFailed(_)
                    | AppEvent::ConfigSaved(_)
            );
            self.apply_event(event);
        }
        self.sync_script_failure() || modal_changed
    }

    fn sync_script_failure(&mut self) -> bool {
        let Some(error) = self.chatbox_script.failure() else {
            return false;
        };
        if self.state.settings.chatbox.script_failure() == Some(error) {
            return false;
        }
        let summary: String = error
            .lines()
            .next()
            .unwrap_or_default()
            .chars()
            .take(256)
            .collect();
        self.state
            .settings
            .chatbox
            .remember_script_failure(Some(error));
        self.persist_live_settings();
        self.push_log(
            LogLevel::Warn,
            i18n::tf(
                self.lang(),
                i18n::keys::CHATBOX_SEND_FAILED,
                &[("error", summary)],
            ),
        );
        true
    }

    fn apply_event(&mut self, event: AppEvent) {
        match event {
            AppEvent::BluetoothStateChanged(state) => {
                let bluetooth_unavailable = matches!(
                    state,
                    BluetoothState::Unknown
                        | BluetoothState::Unavailable
                        | BluetoothState::PoweredOff
                        | BluetoothState::Error(_)
                );
                self.state.bluetooth = state;
                if bluetooth_unavailable {
                    self.pending_user_connect_id = None;
                    self.pause_report_for_reconnect_key(
                        i18n::keys::LOG_BLUETOOTH_UNAVAILABLE_PAUSE_REPORT,
                    );
                    self.state.devices.clear();
                    if !matches!(self.state.device, DeviceState::Connected(_)) {
                        self.state.device = DeviceState::None;
                    }
                }
            }
            AppEvent::DevicesUpdated(devices) => {
                self.state.devices = devices;
                if self.bluetooth_is_available()
                    && matches!(self.state.device, DeviceState::None | DeviceState::Scanning)
                {
                    self.state.device = DeviceState::Scanning;
                }
            }
            AppEvent::DeviceConnecting(device_id) => {
                if self
                    .pending_user_connect_id
                    .as_ref()
                    .is_some_and(|target_id| target_id != &device_id)
                {
                    return;
                }

                if self.report_is_active() {
                    self.stop_report_if_running_key(i18n::keys::LOG_SWITCH_DEVICE_STOP_REPORT);
                }
                self.state.device = DeviceState::Connecting(device_id);
                self.state.latest_heart_rate = None;
                self.state.heart_rate_history.clear();
            }
            AppEvent::DeviceConnected(device) => {
                if self
                    .pending_user_connect_id
                    .as_ref()
                    .is_some_and(|target_id| target_id != &device.id)
                {
                    return;
                }

                self.push_log(
                    LogLevel::Info,
                    i18n::tf(
                        self.lang(),
                        i18n::keys::LOG_DEVICE_CONNECTED,
                        &[("device", device.display_name_with_language(self.lang()))],
                    ),
                );
                self.pending_user_connect_id = None;
                self.state.device = DeviceState::Connected(device);
                self.try_resume_report_after_reconnect();
            }
            AppEvent::DeviceUnsupported { device_id, reason } => {
                if self
                    .pending_user_connect_id
                    .as_ref()
                    .is_some_and(|target_id| target_id != &device_id)
                {
                    return;
                }

                self.push_log(LogLevel::Error, reason.clone());
                if self.pending_user_connect_id.as_deref() == Some(device_id.as_str()) {
                    self.pending_user_connect_id = None;
                }
                self.state.device = DeviceState::Unsupported(device_id, reason);
                self.state.latest_heart_rate = None;
                self.state.heart_rate_history.clear();
                self.state.resume_report_after_reconnect = false;
            }
            AppEvent::DeviceDisconnected {
                device_id,
                reason,
                recoverable,
            } => {
                if let (Some(target_id), Some(disconnected_id)) =
                    (&self.pending_user_connect_id, &device_id)
                {
                    if target_id != disconnected_id
                        && matches!(&self.state.device, DeviceState::Connecting(current) if current == target_id)
                    {
                        return;
                    }
                }

                if recoverable {
                    self.pause_report_for_reconnect_key(
                        i18n::keys::LOG_DEVICE_DISCONNECTED_PAUSE_REPORT,
                    );
                } else {
                    self.stop_report_if_running_key(
                        i18n::keys::LOG_DEVICE_DISCONNECTED_STOP_REPORT,
                    );
                    self.state.resume_report_after_reconnect = false;
                }
                self.push_log(LogLevel::Warn, reason);
                if self
                    .pending_user_connect_id
                    .as_ref()
                    .is_some_and(|target_id| device_id.as_ref() == Some(target_id))
                {
                    self.pending_user_connect_id = None;
                }
                self.state.device = DeviceState::Disconnected(device_id);
                self.state.latest_heart_rate = None;
                self.state.heart_rate_history.clear();
            }
            AppEvent::HeartRateUpdated(snapshot) => {
                self.state.latest_heart_rate = Some(snapshot.clone());
                self.state.push_heart_rate_history(&snapshot);
                self.try_resume_report_after_reconnect();
            }
            AppEvent::LastDeviceSaved {
                device_id,
                device_name,
            } => {
                self.state.settings.last_device_id = Some(device_id);
                self.state.settings.last_device_name = device_name;
                self.persist_live_settings();
            }
            AppEvent::ReportStarted => {
                self.state.report = ReportState::Reporting;
            }
            AppEvent::ReportSendFailed {
                error,
                failed_count,
            } => {
                self.push_log(
                    LogLevel::Warn,
                    i18n::tf(
                        self.lang(),
                        i18n::keys::LOG_OSC_SEND_FAILED,
                        &[("count", failed_count.to_string()), ("error", error)],
                    ),
                );
            }
            AppEvent::ReportStopped {
                reason,
                failed,
                recoverable,
            } => {
                self.report_cancel = None;
                self.report_handle = None;
                if !self.state.shutting_down {
                    self.send_ble_command_key(
                        BleCommand::SetScanningEnabled(true),
                        i18n::keys::LOG_RESUME_BLE_SCAN,
                    );
                }
                if failed {
                    if recoverable {
                        self.state.resume_report_after_reconnect = true;
                    }
                    self.state.report = ReportState::Failed(reason.clone());
                    self.push_log(LogLevel::Warn, reason);
                } else {
                    self.state.report = ReportState::Idle;
                    self.push_log(LogLevel::Info, reason);
                }
                self.try_resume_report_after_reconnect();
            }
            AppEvent::HttpReceiverStateChanged { generation, state } => {
                if !self.state.settings.http_receiver_enabled
                    || generation != self.http_receiver_generation
                {
                    return;
                }
                match &state {
                    HttpReceiverState::Connected(port) => self.push_log(
                        LogLevel::Info,
                        i18n::tf(
                            self.lang(),
                            i18n::keys::HTTP_CONNECTED,
                            &[("port", port.to_string())],
                        ),
                    ),
                    HttpReceiverState::Warning(message) => {
                        self.push_log(LogLevel::Warn, message.clone())
                    }
                    HttpReceiverState::Disabled | HttpReceiverState::Searching => {}
                }
                self.state.http_receiver = state;
            }
            AppEvent::HttpReceiverSendFailed {
                generation,
                port,
                failed_count,
            } => {
                if !self.state.settings.http_receiver_enabled
                    || generation != self.http_receiver_generation
                {
                    return;
                }
                self.push_log(
                    LogLevel::Warn,
                    i18n::tf(
                        self.lang(),
                        i18n::keys::HTTP_SEND_FAILED,
                        &[
                            ("port", port.to_string()),
                            ("count", failed_count.to_string()),
                        ],
                    ),
                );
            }
            AppEvent::ConfigSaved(mut settings) => {
                // Live choices are persisted independently and can change
                // while a config write is in flight. Never let an older config
                // snapshot roll those live choices back.
                settings.http_receiver_enabled = self.state.settings.http_receiver_enabled;
                settings.language = self.state.settings.language;
                settings.last_device_id = self.state.settings.last_device_id.clone();
                settings.last_device_name = self.state.settings.last_device_name.clone();
                settings.debug_osc_json = self.state.settings.debug_osc_json.clone();
                settings.chatbox = self.state.settings.chatbox.clone();
                let saved_draft = DraftSettings::from(&settings);
                self.state.settings = settings;
                if self.state.draft_settings == saved_draft {
                    self.state.draft_settings = saved_draft;
                    self.state.config = ConfigState::Clean;
                } else {
                    self.state.config = ConfigState::Clean;
                    self.recompute_config_state();
                }
                self.push_log_key(LogLevel::Info, i18n::keys::LOG_CONFIG_SAVED);
                self.try_resume_report_after_reconnect();
            }
            AppEvent::ConfigSaveFailed(error) => {
                self.state.config = ConfigState::Clean;
                self.recompute_config_state();
                self.push_log(
                    LogLevel::Error,
                    i18n::tf(
                        self.lang(),
                        i18n::keys::LOG_CONFIG_SAVE_FAILED,
                        &[("error", error)],
                    ),
                );
            }
            AppEvent::LanguageSaved(language) => {
                if self.state.settings.language == language {
                    self.push_log(
                        LogLevel::Info,
                        i18n::tf(
                            self.lang(),
                            i18n::keys::LOG_LANGUAGE_SAVED,
                            &[("language", language.log_label().to_owned())],
                        ),
                    );
                }
            }
            AppEvent::LanguageSaveFailed(error) => {
                self.push_log(
                    LogLevel::Error,
                    i18n::tf(
                        self.lang(),
                        i18n::keys::LOG_LANGUAGE_SAVE_FAILED,
                        &[("error", error)],
                    ),
                );
            }
            AppEvent::OscBatchSent { count, target } => {
                self.batch_osc_sending = false;
                self.batch_osc_feedback = Some(BatchOscFeedback::Success(count));
                self.push_log(
                    LogLevel::Info,
                    i18n::tf(
                        self.lang(),
                        i18n::keys::BATCH_OSC_SENT,
                        &[("count", count.to_string()), ("target", target)],
                    ),
                );
            }
            AppEvent::OscBatchSendFailed(error) => {
                self.batch_osc_sending = false;
                let message = i18n::tf(
                    self.lang(),
                    i18n::keys::BATCH_OSC_SEND_FAILED,
                    &[("error", error)],
                );
                self.batch_osc_feedback = Some(BatchOscFeedback::Error(message.clone()));
                self.push_log(LogLevel::Error, message);
            }
            AppEvent::Log(level, message) => {
                self.push_log(level, message);
            }
        }
    }

    pub(crate) fn recompute_config_state(&mut self) {
        if matches!(self.state.config, ConfigState::Saving) {
            return;
        }

        match self.state.draft_settings.validate(&self.state.settings) {
            Ok(_) if self.state.draft_settings.differs_from(&self.state.settings) => {
                self.state.config = ConfigState::Dirty;
            }
            Ok(_) => {
                self.state.config = ConfigState::Clean;
            }
            Err(error) => {
                self.state.config = ConfigState::Invalid(error);
            }
        }
    }

    pub(crate) fn save_config(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(self.state.config, ConfigState::Saving) {
            return;
        }
        self.state.config = ConfigState::Saving;
        match self.state.draft_settings.validate(&self.state.settings) {
            Ok(settings) => {
                self.sync_inputs_from_draft(window, cx);
                let request = PersistRequest {
                    settings: settings.clone(),
                    success: PersistSuccess::Config(settings),
                };
                if self
                    .settings_writer
                    .as_mut()
                    .is_none_or(|writer| !writer.submit(request))
                {
                    self.state.config = ConfigState::Clean;
                    self.push_log_key(LogLevel::Error, i18n::keys::LOG_CONFIG_WRITER_STOPPED);
                }
            }
            Err(error) => {
                self.state.config = ConfigState::Invalid(error.clone());
                self.push_log(LogLevel::Error, error);
            }
        }
    }

    pub(crate) fn cancel_config_changes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.state.draft_settings = DraftSettings::from(&self.state.settings);
        self.sync_inputs_from_draft(window, cx);
        self.state.config = ConfigState::Clean;
        self.push_log_key(LogLevel::Info, i18n::keys::LOG_CONFIG_CHANGES_CANCELLED);
    }

    pub(crate) fn set_language(
        &mut self,
        language: Language,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.state.settings.language == language {
            return;
        }

        self.state.settings.language = language;
        window.set_window_title(i18n::t(language, i18n::keys::APP_TITLE));
        self.push_log(
            LogLevel::Info,
            i18n::tf(
                self.lang(),
                i18n::keys::LOG_LANGUAGE_CHANGED,
                &[("language", language.log_label().to_owned())],
            ),
        );
        self.send_ble_command_key(
            BleCommand::SetLanguage(language),
            i18n::keys::LOG_SET_LANGUAGE,
        );

        let settings = self.state.settings.clone();
        if self.settings_writer.as_mut().is_none_or(|writer| {
            !writer.submit(PersistRequest {
                settings,
                success: PersistSuccess::Language(language),
            })
        }) {
            self.push_log_key(LogLevel::Error, i18n::keys::LOG_CONFIG_WRITER_STOPPED);
        }
        cx.notify();
    }

    fn sync_inputs_from_draft(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let draft = self.state.draft_settings.clone();
        self.host_input.update(cx, |input, cx| {
            input.set_value(draft.osc_host.clone(), window, cx);
        });
        self.port_input.update(cx, |input, cx| {
            input.set_value(draft.osc_port.clone(), window, cx);
        });
        self.path_input.update(cx, |input, cx| {
            input.set_value(draft.osc_path.clone(), window, cx);
        });
    }

    pub(crate) fn start_report(&mut self) {
        if !self.can_start_report() {
            return;
        }

        let Ok(settings) = self.state.draft_settings.validate(&self.state.settings) else {
            return;
        };

        let cancel = CancellationToken::new();
        self.report_cancel = Some(cancel.clone());
        self.state.resume_report_after_reconnect = false;
        self.state.report = ReportState::Starting;
        self.send_ble_command_key(
            BleCommand::SetScanningEnabled(false),
            i18n::keys::LOG_STOP_BLE_SCAN,
        );

        let handle = self.runtime.spawn(osc::run_reporter(
            settings,
            self.heart_rate_tx.subscribe(),
            self.osc_debug_tx.subscribe(),
            self.chatbox_tx.subscribe(),
            self.event_tx.clone(),
            cancel,
        ));
        self.report_handle = Some(handle);
    }

    pub(crate) fn save_chatbox(&mut self, mut settings: ChatboxSettings, compiled: Option<Script>) {
        let previous = &self.state.settings.chatbox;
        let code_changed = settings.code != previous.code;
        let code_active = settings.enabled && settings.code_mode;
        let was_active = previous.enabled && previous.code_mode;
        if code_changed || code_active != was_active {
            settings.remember_script_failure(if code_changed {
                None
            } else {
                self.chatbox_script.failure()
            });
            let script = if code_active && settings.paused_code.is_none() {
                compiled.unwrap_or_else(|| settings.script())
            } else {
                settings.script()
            };
            self.chatbox_script = Arc::new(script);
        }
        settings.remember_script_failure(self.chatbox_script.failure());
        if code_active != was_active
            || (code_active && code_changed)
            || (!code_active
                && (settings.enabled != previous.enabled || settings.template != previous.template))
        {
            let program = ChatboxProgram::from_settings(&settings, &self.chatbox_script);
            self.chatbox_tx.send_replace(program);
        }
        self.state.settings.chatbox = settings;
        self.persist_live_settings();
    }

    pub(crate) fn runtime_handle(&self) -> tokio::runtime::Handle {
        self.runtime.handle().clone()
    }

    pub(crate) fn chatbox_error(&self) -> Option<&str> {
        let settings = &self.state.settings.chatbox;
        if settings.enabled && settings.code_mode {
            self.chatbox_script.failure()
        } else {
            None
        }
    }

    pub(crate) fn send_osc_parameter_batch(&mut self, parameters: Vec<osc::OscParameter>) {
        if self.state.shutting_down || self.batch_osc_sending {
            return;
        }

        self.batch_osc_sending = true;
        self.batch_osc_feedback = Some(BatchOscFeedback::Sending);
        self.persist_live_settings();
        let host = self.state.settings.osc_host.clone();
        let port = self.state.settings.osc_port;
        let language = self.lang();
        let events = self.event_tx.clone();
        self.runtime.spawn(async move {
            let result = tokio::time::timeout(
                BATCH_OSC_SEND_TIMEOUT,
                osc::send_parameter_batch(host, port, parameters),
            )
            .await;
            let event = match result {
                Ok(Ok((count, target))) => AppEvent::OscBatchSent {
                    count,
                    target: target.to_string(),
                },
                Ok(Err(error)) => AppEvent::OscBatchSendFailed(error.to_string()),
                Err(_) => AppEvent::OscBatchSendFailed(
                    i18n::t(language, i18n::keys::BATCH_OSC_SEND_TIMEOUT).to_owned(),
                ),
            };
            send_event_with_timeout(&events, event).await;
        });
    }

    pub(crate) fn enter_osc_debug_mode(&mut self) {
        self.osc_debug_tx.send_replace(true);
    }

    pub(crate) fn leave_osc_debug_mode(&mut self) {
        self.osc_debug_tx.send_replace(false);
        self.persist_live_settings();
    }

    pub(crate) fn stop_report_if_running(&mut self, reason: &str) {
        self.state.resume_report_after_reconnect = false;
        self.cancel_report_if_running(reason);
    }

    fn pause_report_for_reconnect(&mut self, reason: &str) {
        if self.report_is_active() {
            self.state.resume_report_after_reconnect = true;
        }
        self.cancel_report_if_running(reason);
    }

    fn cancel_report_if_running(&mut self, reason: &str) {
        if let Some(cancel) = self.report_cancel.take() {
            cancel.cancel();
            self.state.report = ReportState::Stopping;
            self.push_log(LogLevel::Info, reason);
        }
    }

    fn try_resume_report_after_reconnect(&mut self) {
        if !self.state.resume_report_after_reconnect {
            return;
        }

        if !self.can_start_report() {
            return;
        }

        self.push_log_key(
            LogLevel::Info,
            i18n::keys::LOG_HEART_RATE_RESTORED_RESUME_REPORT,
        );
        self.start_report();
    }

    fn report_is_active(&self) -> bool {
        matches!(
            self.state.report,
            ReportState::Starting | ReportState::Reporting
        )
    }

    pub(crate) fn can_start_report(&self) -> bool {
        matches!(self.state.config, ConfigState::Clean)
            && matches!(self.state.device, DeviceState::Connected(_))
            && matches!(
                self.state.report,
                ReportState::Idle | ReportState::Failed(_)
            )
            && self
                .state
                .latest_heart_rate
                .as_ref()
                .is_some_and(HeartRateSnapshot::is_fresh)
    }

    pub(crate) fn toggle_http_receiver_enabled(&mut self) {
        let enabled = !self.state.settings.http_receiver_enabled;
        self.state.settings.http_receiver_enabled = enabled;
        self.persist_live_settings();
        if enabled {
            self.start_http_receiver_reporter();
        } else {
            self.stop_http_receiver_reporter();
        }
    }

    fn start_http_receiver_reporter(&mut self) {
        if self.http_receiver_handle.is_some() || self.state.shutting_down {
            return;
        }
        let cancel = self.shutdown.child_token();
        self.http_receiver_generation = self.http_receiver_generation.wrapping_add(1);
        let generation = self.http_receiver_generation;
        let handle = self.runtime.spawn(http_reporter::run(
            generation,
            self.heart_rate_tx.subscribe(),
            self.event_tx.clone(),
            self.lang(),
            cancel.clone(),
        ));
        self.http_receiver_cancel = Some(cancel);
        self.http_receiver_handle = Some(handle);
        self.state.http_receiver = HttpReceiverState::Searching;
        self.push_log_key(LogLevel::Info, i18n::keys::HTTP_ENABLED);
    }

    fn stop_http_receiver_reporter(&mut self) {
        self.http_receiver_generation = self.http_receiver_generation.wrapping_add(1);
        if let Some(cancel) = self.http_receiver_cancel.take() {
            cancel.cancel();
        }
        if let Some(handle) = self.http_receiver_handle.take() {
            self.retired_task_handles
                .retain(|retired| !retired.is_finished());
            let cleanup = self.runtime.spawn(async move {
                let abort = handle.abort_handle();
                if tokio::time::timeout(SHUTDOWN_TIMEOUT, handle)
                    .await
                    .is_err()
                {
                    abort.abort();
                }
            });
            self.retired_task_handles.push(cleanup);
        }
        self.state.http_receiver = HttpReceiverState::Disabled;
        self.push_log_key(LogLevel::Info, i18n::keys::HTTP_DISABLED);
    }

    fn persist_live_settings(&mut self) {
        let request = PersistRequest {
            settings: self.state.settings.clone(),
            success: PersistSuccess::Silent,
        };
        if self
            .settings_writer
            .as_mut()
            .is_none_or(|writer| !writer.submit(request))
        {
            self.push_log_key(LogLevel::Error, i18n::keys::LOG_CONFIG_WRITER_STOPPED);
        }
    }

    pub(crate) fn report_locks_ui(&self) -> bool {
        matches!(
            self.state.report,
            ReportState::Starting | ReportState::Reporting | ReportState::Stopping
        )
    }

    pub(crate) fn bluetooth_is_available(&self) -> bool {
        matches!(
            self.state.bluetooth,
            BluetoothState::PoweredOn | BluetoothState::Scanning
        )
    }

    pub(crate) fn report_button_label(&self) -> &'static str {
        match self.state.report {
            ReportState::Starting => i18n::t(self.lang(), i18n::keys::UI_REPORT_CANCEL_START),
            ReportState::Reporting => i18n::t(self.lang(), i18n::keys::UI_REPORT_CANCEL_SEND),
            ReportState::Stopping => i18n::t(self.lang(), i18n::keys::UI_REPORT_CANCELLING),
            _ if !matches!(self.state.config, ConfigState::Clean) => {
                i18n::t(self.lang(), i18n::keys::UI_REPORT_SAVE_CONFIG_FIRST)
            }
            _ if self
                .state
                .latest_heart_rate
                .as_ref()
                .is_none_or(|snapshot| !snapshot.is_fresh()) =>
            {
                i18n::t(self.lang(), i18n::keys::UI_REPORT_WAIT_HEART_RATE)
            }
            _ => i18n::t(self.lang(), i18n::keys::UI_REPORT_SEND),
        }
    }

    fn shutdown(&mut self) {
        if self.state.shutting_down {
            return;
        }
        self.state.shutting_down = true;
        self.osc_debug_tx.send_replace(false);
        self.persist_live_settings();
        self.stop_report_if_running_key(i18n::keys::LOG_APP_EXITING_STOP_REPORT);
        if let Some(cancel) = self.http_receiver_cancel.take() {
            cancel.cancel();
        }
        self.send_ble_command_key(BleCommand::Shutdown, i18n::keys::LOG_SHUTDOWN_BLE_MANAGER);
        self.shutdown.cancel();
        // Closing the only sender lets the serialized writer drain all queued
        // settings snapshots and then finish normally.
        self.settings_writer.take();
        self.push_log_key(LogLevel::Info, i18n::keys::LOG_APP_EXITING);
        self.wait_for_shutdown_tasks();
    }

    fn wait_for_shutdown_tasks(&mut self) {
        let mut handles = Vec::new();

        if let Some(handle) = self.report_handle.take() {
            handles.push(handle);
        }
        if let Some(handle) = self.http_receiver_handle.take() {
            handles.push(handle);
        }
        if let Some(handle) = self.ble_handle.take() {
            handles.push(handle);
        }
        if let Some(handle) = self.keep_alive_handle.take() {
            handles.push(handle);
        }
        if let Some(handle) = self.settings_writer_handle.take() {
            handles.push(handle);
        }
        handles.append(&mut self.retired_task_handles);

        if handles.is_empty() {
            return;
        }

        let abort_handles: Vec<AbortHandle> =
            handles.iter().map(JoinHandle::abort_handle).collect();
        let completed = self.runtime.block_on(async move {
            tokio::time::timeout(SHUTDOWN_TIMEOUT, async move {
                for handle in handles {
                    let _ = handle.await;
                }
            })
            .await
            .is_ok()
        });

        if !completed {
            for handle in abort_handles {
                handle.abort();
            }
            self.push_log(
                LogLevel::Warn,
                i18n::t(self.lang(), i18n::keys::LOG_SHUTDOWN_TASKS_TIMEOUT),
            );
        }
    }

    pub(crate) fn send_ble_command(&mut self, command: BleCommand, action: &str) {
        let previous_device = self.state.device.clone();
        let previous_latest_heart_rate = self.state.latest_heart_rate.clone();
        let previous_heart_rate_history = self.state.heart_rate_history.clone();
        let previous_pending_user_connect_id = self.pending_user_connect_id.clone();

        match &command {
            BleCommand::Connect(device_id) => {
                if matches!(
                    &self.state.device,
                    DeviceState::Connected(device) if device.id == *device_id
                ) || matches!(
                    &self.state.device,
                    DeviceState::Connecting(current_id) if current_id == device_id
                ) {
                    return;
                }

                if self.report_is_active() {
                    self.stop_report_if_running_key(i18n::keys::LOG_SWITCH_DEVICE_STOP_REPORT);
                }
                self.pending_user_connect_id = Some(device_id.clone());
                self.state.device = DeviceState::Connecting(device_id.clone());
                self.state.latest_heart_rate = None;
                self.state.heart_rate_history.clear();
            }
            BleCommand::Disconnect => {
                if let DeviceState::Connected(device) = &self.state.device {
                    self.state.device = DeviceState::Disconnecting(device.clone());
                }
            }
            BleCommand::SetScanningEnabled(_)
            | BleCommand::SetLanguage(_)
            | BleCommand::Shutdown => {}
        }

        if let Err(error) = self.ble_cmd_tx.try_send(command) {
            self.state.device = previous_device;
            self.state.latest_heart_rate = previous_latest_heart_rate;
            self.state.heart_rate_history = previous_heart_rate_history;
            self.pending_user_connect_id = previous_pending_user_connect_id;
            self.push_log(
                LogLevel::Warn,
                i18n::tf(
                    self.lang(),
                    i18n::keys::LOG_COMMAND_FAILED,
                    &[("action", action.to_owned()), ("error", error.to_string())],
                ),
            );
        }
    }

    pub(crate) fn lang(&self) -> Language {
        self.state.settings.language
    }

    fn push_log_key(&mut self, level: LogLevel, key: &str) {
        self.push_log(level, i18n::t(self.lang(), key));
    }

    pub(crate) fn send_ble_command_key(&mut self, command: BleCommand, action_key: &str) {
        self.send_ble_command(command, i18n::t(self.lang(), action_key));
    }

    pub(crate) fn stop_report_if_running_key(&mut self, reason_key: &str) {
        let reason = i18n::t(self.lang(), reason_key).to_owned();
        self.stop_report_if_running(&reason);
    }

    fn pause_report_for_reconnect_key(&mut self, reason_key: &str) {
        let reason = i18n::t(self.lang(), reason_key).to_owned();
        self.pause_report_for_reconnect(&reason);
    }

    fn push_log(&mut self, level: LogLevel, message: impl Into<String>) {
        let should_follow = self.log_should_scroll_to_bottom || self.log_is_at_bottom();
        self.state.logs.push(level, message);
        if should_follow {
            self.log_should_scroll_to_bottom = true;
        }
    }

    fn log_is_at_bottom(&self) -> bool {
        let scroll = self.log_scroll_handle.0.borrow();
        let max_offset = scroll.base_handle.max_offset();
        if max_offset.height <= px(1.) {
            return true;
        }

        (scroll.base_handle.offset().y + max_offset.height).abs() <= px(8.)
    }
}

impl Drop for FastHeartApp {
    fn drop(&mut self) {
        self.shutdown();
    }
}

async fn run_settings_writer(
    mut requests: mpsc::Receiver<PendingWrite>,
    events: mpsc::Sender<AppEvent>,
    mut persisted_settings: Settings,
) {
    while let Some(pending) = requests.recv().await {
        let mut request = match pending {
            PendingWrite::Config(request) => request,
            PendingWrite::Live(slot) => slot
                .lock()
                .expect("settings writer slot")
                .take()
                .expect("queued settings write"),
        };
        // Live settings queued during a target save carry the old target until
        // the UI receives ConfigSaved. Preserve the target already on disk.
        if !matches!(request.success, PersistSuccess::Config(_)) {
            request
                .settings
                .osc_host
                .clone_from(&persisted_settings.osc_host);
            request.settings.osc_port = persisted_settings.osc_port;
            request
                .settings
                .osc_path
                .clone_from(&persisted_settings.osc_path);
            request.settings.report_interval_secs = persisted_settings.report_interval_secs;
        }
        let language = request.settings.language;
        let settings = request.settings.clone();
        let result = tokio::task::spawn_blocking(move || config::save_settings(&settings)).await;
        if matches!(result, Ok(Ok(()))) {
            persisted_settings = request.settings;
        }
        match result {
            Ok(Ok(())) => match request.success {
                PersistSuccess::Config(settings) => {
                    send_event_with_timeout(&events, AppEvent::ConfigSaved(settings)).await;
                }
                PersistSuccess::Language(language) => {
                    send_event_with_timeout(&events, AppEvent::LanguageSaved(language)).await;
                }
                PersistSuccess::Silent => {}
            },
            Ok(Err(error)) => {
                let message = error.to_string();
                let event = match request.success {
                    PersistSuccess::Config(_) => AppEvent::ConfigSaveFailed(message),
                    PersistSuccess::Language(_) => AppEvent::LanguageSaveFailed(message),
                    PersistSuccess::Silent => AppEvent::Log(
                        LogLevel::Error,
                        i18n::tf(
                            language,
                            i18n::keys::LOG_CONFIG_SAVE_FAILED,
                            &[("error", message)],
                        ),
                    ),
                };
                send_event_with_timeout(&events, event).await;
            }
            Err(error) => {
                let message = i18n::tf(
                    language,
                    i18n::keys::LOG_CONFIG_SAVE_TASK_FAILED,
                    &[("error", error.to_string())],
                );
                let event = match request.success {
                    PersistSuccess::Config(_) => AppEvent::ConfigSaveFailed(message),
                    PersistSuccess::Language(_) => AppEvent::LanguageSaveFailed(message),
                    PersistSuccess::Silent => AppEvent::Log(LogLevel::Error, message),
                };
                send_event_with_timeout(&events, event).await;
            }
        }
    }
}

async fn send_event_with_timeout(events: &mpsc::Sender<AppEvent>, event: AppEvent) {
    match events.try_send(event) {
        Ok(()) => {}
        Err(mpsc::error::TrySendError::Full(event)) => {
            let _ = tokio::time::timeout(EVENT_SEND_TIMEOUT, events.send(event)).await;
        }
        Err(mpsc::error::TrySendError::Closed(_)) => {}
    }
}

fn drain_activation_requests(activation_rx: &Mutex<std_mpsc::Receiver<()>>) -> bool {
    let Ok(activation_rx) = activation_rx.lock() else {
        return false;
    };

    let mut requested = false;
    while activation_rx.try_recv().is_ok() {
        requested = true;
    }
    requested
}

fn drain_signal_requests(shutdown_signal_rx: &Mutex<std_mpsc::Receiver<()>>) -> bool {
    let Ok(shutdown_signal_rx) = shutdown_signal_rx.lock() else {
        return false;
    };

    let mut requested = false;
    while shutdown_signal_rx.try_recv().is_ok() {
        requested = true;
    }
    requested
}

fn subscribe_input(
    cx: &mut Context<FastHeartApp>,
    window: &mut Window,
    input: &Entity<InputState>,
    apply: impl Fn(&mut FastHeartApp, String) + 'static,
) -> gpui::Subscription {
    cx.subscribe_in(input, window, {
        let input = input.clone();
        move |this, _, ev: &InputEvent, _window, cx| {
            if matches!(ev, InputEvent::Change) {
                let value = input.read(cx).value().to_string();
                apply(this, value);
                this.recompute_config_state();
                cx.notify();
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chart_history_keeps_only_the_latest_points() {
        let mut state = AppState::new(Settings::default());
        for bpm in 1..=10_000 {
            state.push_heart_rate_history(&HeartRateSnapshot::new(bpm));
        }
        let expected = (10_001 - HEART_RATE_HISTORY_LIMIT as u16)..=10_000;
        assert!(state
            .heart_rate_history
            .iter()
            .map(|point| point.bpm)
            .eq(expected));
    }

    #[test]
    fn settings_writer_coalesces_live_saves_without_reordering_config() {
        let (queue, mut pending) = mpsc::channel(3);
        let mut writer = SettingsWriter {
            queue,
            pending_live: None,
        };
        let request = |code: String, success| {
            let mut settings = Settings::default();
            settings.chatbox.code = code;
            PersistRequest { settings, success }
        };
        assert!(writer.submit(request("before".into(), PersistSuccess::Silent)));
        let config = Settings::default();
        assert!(writer.submit(request("config".into(), PersistSuccess::Config(config))));
        let language = Settings::default().language;
        assert!(writer.submit(request(
            "language".into(),
            PersistSuccess::Language(language)
        )));
        for revision in 1..=1_000 {
            assert!(writer.submit(request(revision.to_string(), PersistSuccess::Silent)));
        }

        let take_live = |message| match message {
            PendingWrite::Live(slot) => slot.lock().unwrap().take().unwrap(),
            _ => panic!("expected live settings"),
        };
        let first = take_live(pending.try_recv().unwrap());
        assert_eq!(first.settings.chatbox.code, "before");
        assert!(matches!(pending.try_recv(), Ok(PendingWrite::Config(_))));
        let last = take_live(pending.try_recv().unwrap());
        assert_eq!(last.settings.chatbox.code, "1000");
        assert!(matches!(last.success, PersistSuccess::Language(saved) if saved == language));
        assert!(pending.try_recv().is_err());

        assert!(writer.submit(request("after".into(), PersistSuccess::Silent)));
        assert_eq!(
            take_live(pending.try_recv().unwrap()).settings.chatbox.code,
            "after"
        );
    }
}
