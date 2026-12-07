use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Language {
    En,
    Zh,
}

impl Language {
    pub fn short_label(self) -> &'static str {
        match self {
            Self::En => "EN",
            Self::Zh => "中文",
        }
    }

    pub fn log_label(self) -> &'static str {
        match self {
            Self::En => "English",
            Self::Zh => "中文",
        }
    }
}

pub const LANGUAGE_OPTIONS: [Language; 2] = [Language::En, Language::Zh];

pub mod keys {
    pub const APP_TITLE: &str = "app.title";
    pub const COMMON_UNKNOWN_BLE_DEVICE: &str = "common.unknown_ble_device";
    pub const LOG_CONFIG_FILE: &str = "log.config_file";
    pub const LOG_CONFIG_PATH_FAILED: &str = "log.config_path_failed";
    pub const LOG_CONFIG_LOAD_FAILED_DEFAULT: &str = "log.config_load_failed_default";
    pub const LOG_APP_STARTED: &str = "log.app_started";
    pub const LOG_DUPLICATE_LAUNCH_FOCUS: &str = "log.duplicate_launch_focus";
    pub const LOG_QUIT_SIGNAL_CLEANUP: &str = "log.quit_signal_cleanup";
    pub const LOG_BLUETOOTH_UNAVAILABLE_PAUSE_REPORT: &str =
        "log.bluetooth_unavailable_pause_report";
    pub const LOG_SWITCH_DEVICE_STOP_REPORT: &str = "log.switch_device_stop_report";
    pub const LOG_DEVICE_CONNECTED: &str = "log.device_connected";
    pub const LOG_DEVICE_DISCONNECTED_PAUSE_REPORT: &str = "log.device_disconnected_pause_report";
    pub const LOG_DEVICE_DISCONNECTED_STOP_REPORT: &str = "log.device_disconnected_stop_report";
    pub const LOG_OSC_SEND_FAILED: &str = "log.osc_send_failed";
    pub const BATCH_OSC_SENT: &str = "batch_osc.sent";
    pub const BATCH_OSC_SEND_FAILED: &str = "batch_osc.send_failed";
    pub const BATCH_OSC_SEND_TIMEOUT: &str = "batch_osc.send_timeout";
    pub const BATCH_OSC_INVALID_JSON: &str = "batch_osc.invalid_json";
    pub const BATCH_OSC_OBJECT_REQUIRED: &str = "batch_osc.object_required";
    pub const BATCH_OSC_EMPTY: &str = "batch_osc.empty";
    pub const BATCH_OSC_NUMBER_OUT_OF_RANGE: &str = "batch_osc.number_out_of_range";
    pub const BATCH_OSC_UNSUPPORTED_VALUE: &str = "batch_osc.unsupported_value";
    pub const LOG_RESUME_BLE_SCAN: &str = "log.resume_ble_scan";
    pub const LOG_CONFIG_SAVED: &str = "log.config_saved";
    pub const LOG_CONFIG_SAVE_FAILED: &str = "log.config_save_failed";
    pub const LOG_LANGUAGE_SAVED: &str = "log.language_saved";
    pub const LOG_LANGUAGE_SAVE_FAILED: &str = "log.language_save_failed";
    pub const LOG_CONFIG_SAVE_TASK_FAILED: &str = "log.config_save_task_failed";
    pub const LOG_CONFIG_WRITER_STOPPED: &str = "log.config_writer_stopped";
    pub const LOG_CONFIG_CHANGES_CANCELLED: &str = "log.config_changes_cancelled";
    pub const LOG_LANGUAGE_CHANGED: &str = "log.language_changed";
    pub const LOG_LANGUAGE_SAVE_TASK_FAILED: &str = "log.language_save_task_failed";
    pub const LOG_SET_LANGUAGE: &str = "log.set_language";
    pub const LOG_STOP_BLE_SCAN: &str = "log.stop_ble_scan";
    pub const LOG_HEART_RATE_RESTORED_RESUME_REPORT: &str = "log.heart_rate_restored_resume_report";
    pub const LOG_APP_EXITING_STOP_REPORT: &str = "log.app_exiting_stop_report";
    pub const LOG_SHUTDOWN_BLE_MANAGER: &str = "log.shutdown_ble_manager";
    pub const LOG_APP_EXITING: &str = "log.app_exiting";
    pub const LOG_SHUTDOWN_TASKS_TIMEOUT: &str = "log.shutdown_tasks_timeout";
    pub const LOG_COMMAND_FAILED: &str = "log.command_failed";
    pub const HTTP_ENABLED: &str = "http.enabled";
    pub const HTTP_DISABLED: &str = "http.disabled";
    pub const HTTP_CONNECTED: &str = "http.connected";
    pub const HTTP_SEND_FAILED: &str = "http.send_failed";
    pub const HTTP_WAITING_WARNING: &str = "http.waiting_warning";
    pub const STARTUP_SINGLE_INSTANCE_FAILED: &str = "startup.single_instance_failed";
    pub const STARTUP_RUNTIME_FAILED: &str = "startup.runtime_failed";
    pub const STARTUP_OPEN_WINDOW_FAILED: &str = "startup.open_window_failed";
    pub const UI_DEVICE: &str = "ui.device";
    pub const UI_DISCONNECT: &str = "ui.disconnect";
    pub const UI_DISCONNECTING: &str = "ui.disconnecting";
    pub const UI_DISCOVERED_DEVICES: &str = "ui.discovered_devices";
    pub const UI_BLUETOOTH_ERROR: &str = "ui.bluetooth_error";
    pub const UI_BLUETOOTH_UNKNOWN: &str = "ui.bluetooth_unknown";
    pub const UI_BLUETOOTH_UNKNOWN_DETAIL: &str = "ui.bluetooth_unknown_detail";
    pub const UI_BLUETOOTH_UNAVAILABLE: &str = "ui.bluetooth_unavailable";
    pub const UI_BLUETOOTH_UNAVAILABLE_DETAIL: &str = "ui.bluetooth_unavailable_detail";
    pub const UI_DEVICE_NONE: &str = "ui.device_none";
    pub const UI_DEVICE_NONE_DETAIL: &str = "ui.device_none_detail";
    pub const UI_DEVICE_SCANNING: &str = "ui.device_scanning";
    pub const UI_DEVICE_SCANNING_DETAIL: &str = "ui.device_scanning_detail";
    pub const UI_DEVICE_CONNECTING: &str = "ui.device_connecting";
    pub const UI_DEVICE_CONNECTED: &str = "ui.device_connected";
    pub const UI_DEVICE_DISCONNECTING: &str = "ui.device_disconnecting";
    pub const UI_DEVICE_DISCONNECTED: &str = "ui.device_disconnected";
    pub const UI_BLUETOOTH_UNAVAILABLE_NO_SEARCH: &str = "ui.bluetooth_unavailable_no_search";
    pub const UI_NO_DEVICES: &str = "ui.no_devices";
    pub const UI_LOCK_EXITING: &str = "ui.lock_exiting";
    pub const UI_LOCK_DISCONNECTING: &str = "ui.lock_disconnecting";
    pub const UI_LOCK_REPORTING: &str = "ui.lock_reporting";
    pub const UI_HEART_RATE: &str = "ui.heart_rate";
    pub const UI_RECENT_HEART_RATE: &str = "ui.recent_heart_rate";
    pub const UI_POINTS: &str = "ui.points";
    pub const UI_REPORT_INTERVAL: &str = "ui.report_interval";
    pub const UI_SAVE_CONFIG: &str = "ui.save_config";
    pub const UI_CANCEL_CHANGES: &str = "ui.cancel_changes";
    pub const UI_OSC_CONFIG: &str = "ui.osc_config";
    pub const UI_BATCH_OSC_HINT: &str = "ui.batch_osc_hint";
    pub const UI_BATCH_OSC_TITLE: &str = "ui.batch_osc_title";
    pub const UI_BATCH_OSC_DESCRIPTION: &str = "ui.batch_osc_description";
    pub const UI_BATCH_OSC_SEND: &str = "ui.batch_osc_send";
    pub const UI_BATCH_OSC_CLOSE: &str = "ui.batch_osc_close";
    pub const UI_BATCH_OSC_SENDING: &str = "ui.batch_osc_sending";
    pub const UI_BATCH_OSC_SUCCESS: &str = "ui.batch_osc_success";
    pub const CHATBOX_HINT: &str = "chatbox.hint";
    pub const CHATBOX_ENABLED_HINT: &str = "chatbox.enabled_hint";
    pub const CHATBOX_TITLE: &str = "chatbox.title";
    pub const CHATBOX_DESCRIPTION: &str = "chatbox.description";
    pub const CHATBOX_CODE_DESCRIPTION: &str = "chatbox.code_description";
    pub const CHATBOX_ENABLE: &str = "chatbox.enable";
    pub const CHATBOX_TEXT: &str = "chatbox.text";
    pub const CHATBOX_TEXT_MODE: &str = "chatbox.text_mode";
    pub const CHATBOX_CODE_MODE: &str = "chatbox.code_mode";
    pub const CHATBOX_PREVIEW: &str = "chatbox.preview";
    pub const CHATBOX_PREVIEW_EMPTY: &str = "chatbox.preview_empty";
    pub const CHATBOX_CODE_EMPTY: &str = "chatbox.code_empty";
    pub const CHATBOX_CODE_READ_FAILED: &str = "chatbox.code_read_failed";
    pub const CHATBOX_CODE_LOAD_FAILED: &str = "chatbox.code_load_failed";
    pub const CHATBOX_CODE_RETRY: &str = "chatbox.code_retry";
    pub const CHATBOX_CODE_TOO_LONG: &str = "chatbox.code_too_long";
    pub const CHATBOX_CODE_SYNTAX_ERROR: &str = "chatbox.code_syntax_error";
    pub const CHATBOX_CODE_VALIDATION_FAILED: &str = "chatbox.code_validation_failed";
    pub const CHATBOX_CODE_RUNTIME_HINT: &str = "chatbox.code_runtime_hint";
    pub const CHATBOX_CODE_RUNTIME_ERROR: &str = "chatbox.code_runtime_error";
    pub const CHATBOX_CANCEL: &str = "chatbox.cancel";
    pub const CHATBOX_SAVE: &str = "chatbox.save";
    pub const CHATBOX_EMPTY: &str = "chatbox.empty";
    pub const CHATBOX_TOO_LONG: &str = "chatbox.too_long";
    pub const CHATBOX_UNAVAILABLE_VARIABLE: &str = "chatbox.unavailable_variable";
    pub const CHATBOX_SEND_FAILED: &str = "chatbox.send_failed";
    pub const UI_LOGS: &str = "ui.logs";
    pub const UI_VERSION: &str = "ui.version";
    pub const UI_BPM: &str = "ui.bpm";
    pub const UI_CONFIG_HOST: &str = "ui.config_host";
    pub const UI_CONFIG_PORT: &str = "ui.config_port";
    pub const UI_CONFIG_PATH: &str = "ui.config_path";
    pub const UI_WAITING_HEART_RATE_DATA: &str = "ui.waiting_heart_rate_data";
    pub const UI_SIGNAL_STRONG: &str = "ui.signal_strong";
    pub const UI_SIGNAL_MEDIUM: &str = "ui.signal_medium";
    pub const UI_SIGNAL_WEAK: &str = "ui.signal_weak";
    pub const UI_SIGNAL_VERY_WEAK: &str = "ui.signal_very_weak";
    pub const UI_CONFIG_CLEAN: &str = "ui.config_clean";
    pub const UI_CONFIG_DIRTY: &str = "ui.config_dirty";
    pub const UI_CONFIG_SAVING: &str = "ui.config_saving";
    pub const UI_CONFIG_INVALID: &str = "ui.config_invalid";
    pub const UI_REPORT_IDLE: &str = "ui.report_idle";
    pub const UI_REPORT_STARTING: &str = "ui.report_starting";
    pub const UI_REPORT_REPORTING: &str = "ui.report_reporting";
    pub const UI_REPORT_STOPPING: &str = "ui.report_stopping";
    pub const UI_REPORT_FAILED: &str = "ui.report_failed";
    pub const UI_REPORT_CANCEL_START: &str = "ui.report_cancel_start";
    pub const UI_REPORT_CANCEL_SEND: &str = "ui.report_cancel_send";
    pub const UI_REPORT_CANCELLING: &str = "ui.report_cancelling";
    pub const UI_REPORT_SAVE_CONFIG_FIRST: &str = "ui.report_save_config_first";
    pub const UI_REPORT_WAIT_HEART_RATE: &str = "ui.report_wait_heart_rate";
    pub const UI_REPORT_SEND: &str = "ui.report_send";
    pub const UI_APP_INTEGRATION: &str = "ui.app_integration";
    pub const UI_APP_INTEGRATION_ENABLE_HINT: &str = "ui.app_integration_enable_hint";
    pub const UI_APP_INTEGRATION_DISABLE_HINT: &str = "ui.app_integration_disable_hint";
    pub const UI_APP_INTEGRATION_STATUS_DISABLED: &str = "ui.app_integration_status_disabled";
    pub const UI_APP_INTEGRATION_STATUS_SEARCHING: &str = "ui.app_integration_status_searching";
    pub const UI_APP_INTEGRATION_STATUS_CONNECTED: &str = "ui.app_integration_status_connected";
    pub const VALIDATION_OSC_HOST_EMPTY: &str = "validation.osc_host_empty";
    pub const VALIDATION_OSC_PORT_INVALID: &str = "validation.osc_port_invalid";
    pub const VALIDATION_REPORT_INTERVAL_INVALID: &str = "validation.report_interval_invalid";
    pub const VALIDATION_OSC_PATH_EMPTY: &str = "validation.osc_path_empty";
    pub const VALIDATION_OSC_PATH_SLASH: &str = "validation.osc_path_slash";
    pub const VALIDATION_OSC_PATH_SPACES: &str = "validation.osc_path_spaces";
    pub const VALIDATION_OSC_PATH_TRAILING_SLASH: &str = "validation.osc_path_trailing_slash";
    pub const VALIDATION_OSC_PATH_INVALID_CHARS: &str = "validation.osc_path_invalid_chars";
    pub const CONFIG_READ_FAILED: &str = "config.read_failed";
    pub const CONFIG_PARSE_FAILED: &str = "config.parse_failed";
    pub const CONFIG_CREATE_DIR_FAILED: &str = "config.create_dir_failed";
    pub const CONFIG_SERIALIZE_FAILED: &str = "config.serialize_failed";
    pub const CONFIG_WRITE_TMP_FAILED: &str = "config.write_tmp_failed";
    pub const CONFIG_REPLACE_FAILED: &str = "config.replace_failed";
    pub const CONFIG_RESOLVE_DIR_FAILED: &str = "config.resolve_dir_failed";
    pub const REPORT_USER_CANCELLED: &str = "report.user_cancelled";
    pub const REPORT_STARTED: &str = "report.started";
    pub const REPORT_WAITING_FRESH_HEART_RATE: &str = "report.waiting_fresh_heart_rate";
    pub const REPORT_STALE_HEART_RATE: &str = "report.stale_heart_rate";
    pub const REPORT_SUCCESS: &str = "report.success";
    pub const REPORT_FAILED_TOO_MANY: &str = "report.failed_too_many";
    pub const REPORT_RESOLVE_FAILED: &str = "report.resolve_failed";
    pub const BLE_USER_DISCONNECT_SUPPRESS_AUTO: &str = "ble.user_disconnect_suppress_auto";
    pub const BLE_USER_DISCONNECT: &str = "ble.user_disconnect";
    pub const BLE_DETECT_FAILED: &str = "ble.detect_failed";
    pub const BLE_STATE_DETECT_FAILED: &str = "ble.state_detect_failed";
    pub const BLE_STATE_DETECT_FAILED_DISCONNECT: &str = "ble.state_detect_failed_disconnect";
    pub const BLE_UNAVAILABLE_SCAN_FAILED: &str = "ble.unavailable_scan_failed";
    pub const BLE_UNAVAILABLE_CANNOT_SCAN: &str = "ble.unavailable_cannot_scan";
    pub const BLE_UNAVAILABLE_DISCONNECTED: &str = "ble.unavailable_disconnected";
    pub const BLE_SCAN_TIMEOUT_STATE: &str = "ble.scan_timeout_state";
    pub const BLE_SCAN_TIMEOUT_LOG: &str = "ble.scan_timeout_log";
    pub const BLE_SCAN_TIMEOUT_DISCONNECT: &str = "ble.scan_timeout_disconnect";
    pub const BLE_UNAVAILABLE_REFRESH_FAILED: &str = "ble.unavailable_refresh_failed";
    pub const BLE_UNAVAILABLE_REFRESH: &str = "ble.unavailable_refresh";
    pub const BLE_MANAGER_INIT_FAILED: &str = "ble.manager_init_failed";
    pub const BLE_MANAGER_INIT_TIMEOUT: &str = "ble.manager_init_timeout";
    pub const BLE_ADAPTER_READ_FAILED: &str = "ble.adapter_read_failed";
    pub const BLE_ADAPTER_READ_TIMEOUT: &str = "ble.adapter_read_timeout";
    pub const BLE_NO_ADAPTER: &str = "ble.no_adapter";
    pub const BLE_ADAPTER_LISTEN_FAILED: &str = "ble.adapter_listen_failed";
    pub const BLE_ADAPTER_LISTEN_TIMEOUT: &str = "ble.adapter_listen_timeout";
    pub const BLE_ADAPTER_STATE_READ_FAILED: &str = "ble.adapter_state_read_failed";
    pub const BLE_ADAPTER_STATE_READ_TIMEOUT: &str = "ble.adapter_state_read_timeout";
    pub const BLE_POWERED_ON: &str = "ble.powered_on";
    pub const BLE_POWERED_OFF_SCAN_STOPPED: &str = "ble.powered_off_scan_stopped";
    pub const BLE_POWERED_OFF_DISCONNECTED: &str = "ble.powered_off_disconnected";
    pub const BLE_UNKNOWN_SCAN_PAUSED: &str = "ble.unknown_scan_paused";
    pub const BLE_UNKNOWN_CONNECT_PAUSED: &str = "ble.unknown_connect_paused";
    pub const BLE_PERIPHERALS_READ_TIMEOUT: &str = "ble.peripherals_read_timeout";
    pub const BLE_AUTO_CONNECT_FOUND: &str = "ble.auto_connect_found";
    pub const BLE_AUTO_CONNECT_SEARCHING: &str = "ble.auto_connect_searching";
    pub const BLE_NAME_FALLBACK: &str = "ble.name_fallback";
    pub const BLE_SCANNING_STOPPED: &str = "ble.scanning_stopped";
    pub const BLE_SCANNING_RESUMED: &str = "ble.scanning_resumed";
    pub const BLE_DETECT_CONNECT_FAILED: &str = "ble.detect_connect_failed";
    pub const BLE_POWERED_OFF_CONNECT_CANCELLED: &str = "ble.powered_off_connect_cancelled";
    pub const BLE_STATE_CONNECT_FAILED: &str = "ble.state_connect_failed";
    pub const BLE_DEVICE_NOT_IN_SCAN: &str = "ble.device_not_in_scan";
    pub const BLE_SWITCHING_DEVICE: &str = "ble.switching_device";
    pub const BLE_CONNECTING_DEVICE: &str = "ble.connecting_device";
    pub const BLE_AUTO_MODE: &str = "ble.auto_mode";
    pub const BLE_CONNECTION_TIMEOUT: &str = "ble.connection_timeout";
    pub const BLE_CONNECTION_CANCELLED: &str = "ble.connection_cancelled";
    pub const BLE_CONNECTION_CANCELLED_DEVICE: &str = "ble.connection_cancelled_device";
    pub const BLE_AUTO_CONNECT_SUPPRESSED: &str = "ble.auto_connect_suppressed";
    pub const BLE_LAST_DEVICE_SAVED: &str = "ble.last_device_saved";
    pub const BLE_LAST_DEVICE_SAVE_FAILED: &str = "ble.last_device_save_failed";
    pub const BLE_LAST_DEVICE_SAVE_TASK_FAILED: &str = "ble.last_device_save_task_failed";
    pub const BLE_DISCONNECTED_CURRENT: &str = "ble.disconnected_current";
    pub const BLE_CANCELLED_CONNECTION_ATTEMPT: &str = "ble.cancelled_connection_attempt";
    pub const BLE_APP_EXIT_DISCONNECTED: &str = "ble.app_exit_disconnected";
    pub const BLE_CONNECT_FAILED: &str = "ble.connect_failed";
    pub const BLE_READ_SERVICES_FAILED: &str = "ble.read_services_failed";
    pub const BLE_UNSUPPORTED_SERVICE: &str = "ble.unsupported_service";
    pub const BLE_MISSING_MEASUREMENT: &str = "ble.missing_measurement";
    pub const BLE_NOTIFICATIONS_FAILED: &str = "ble.notifications_failed";
    pub const BLE_MEASUREMENT_SUBSCRIBE_FAILED: &str = "ble.measurement_subscribe_failed";
    pub const BLE_FIRST_HEART_RATE_TIMEOUT: &str = "ble.first_heart_rate_timeout";
    pub const BLE_NOTIFICATION_STOPPED: &str = "ble.notification_stopped";
    pub const BLE_NOTIFICATION_STREAM_ENDED: &str = "ble.notification_stream_ended";
    pub const KEEP_ALIVE_MACOS_ENABLED: &str = "keep_alive.macos_enabled";
    pub const KEEP_ALIVE_MACOS_FAILED: &str = "keep_alive.macos_failed";
    pub const KEEP_ALIVE_WINDOWS_FAILED: &str = "keep_alive.windows_failed";
    pub const KEEP_ALIVE_WINDOWS_ENABLED: &str = "keep_alive.windows_enabled";
}

pub fn t(language: Language, key: &str) -> &str {
    match language {
        Language::En => english_text(key),
        Language::Zh => chinese_text(key),
    }
    .unwrap_or(key)
}

pub fn tf(language: Language, key: &str, values: &[(&str, String)]) -> String {
    let mut output = t(language, key).to_owned();
    for (name, value) in values {
        output = output.replace(&format!("{{{name}}}"), value);
    }
    output
}

pub fn is_report_success_message(message: &str) -> bool {
    [Language::En, Language::Zh].iter().any(|language| {
        let template = t(*language, keys::REPORT_SUCCESS);
        template
            .split_once("{bpm}")
            .map_or(message == template, |(prefix, _)| {
                message.starts_with(prefix)
            })
    })
}

pub fn default_language() -> Language {
    let locale = sys_locale::get_locale()
        .or_else(|| std::env::var("LANG").ok())
        .unwrap_or_default();

    if locale.to_ascii_lowercase().starts_with("zh") {
        Language::Zh
    } else {
        Language::En
    }
}

fn english_text(key: &str) -> Option<&'static str> {
    match key {
        keys::APP_TITLE => Some("VRChat Fast Heart"),
        keys::COMMON_UNKNOWN_BLE_DEVICE => Some("Unknown BLE Device"),
        keys::LOG_CONFIG_FILE => Some("Config file: {path}."),
        keys::LOG_CONFIG_PATH_FAILED => Some("Could not resolve config file path: {error}"),
        keys::LOG_CONFIG_LOAD_FAILED_DEFAULT => {
            Some("Failed to read config, using default settings: {error}")
        }
        keys::LOG_APP_STARTED => Some("App started."),
        keys::LOG_DUPLICATE_LAUNCH_FOCUS => Some("Duplicate launch request detected, focused current window."),
        keys::LOG_QUIT_SIGNAL_CLEANUP => Some("Quit signal received, cleaning up background tasks."),
        keys::LOG_BLUETOOTH_UNAVAILABLE_PAUSE_REPORT => {
            Some("Bluetooth is unavailable. Reporting is paused and will resume automatically after recovery.")
        }
        keys::LOG_SWITCH_DEVICE_STOP_REPORT => Some("Switching device, stopped reporting."),
        keys::LOG_DEVICE_CONNECTED => Some("Connected device: {device}."),
        keys::LOG_DEVICE_DISCONNECTED_PAUSE_REPORT => {
            Some("Device disconnected. Reporting is paused and will resume automatically after reconnect.")
        }
        keys::LOG_DEVICE_DISCONNECTED_STOP_REPORT => Some("Device disconnected, stopped reporting."),
        keys::LOG_OSC_SEND_FAILED => Some("OSC send failed {count}/10: {error}"),
        keys::BATCH_OSC_SENT => Some("Sent {count} OSC parameters to {target}."),
        keys::BATCH_OSC_SEND_FAILED => Some("Failed to send OSC parameter batch: {error}"),
        keys::BATCH_OSC_SEND_TIMEOUT => Some("The OSC parameter batch timed out after 5 seconds."),
        keys::BATCH_OSC_INVALID_JSON => Some("Invalid JSON: {error}"),
        keys::BATCH_OSC_OBJECT_REQUIRED => Some("The JSON root must be an object of OSC paths and values."),
        keys::BATCH_OSC_EMPTY => Some("Add at least one OSC parameter."),
        keys::BATCH_OSC_NUMBER_OUT_OF_RANGE => Some("The number at {path} is outside the supported OSC range."),
        keys::BATCH_OSC_UNSUPPORTED_VALUE => Some("The value at {path} must be a boolean, 32-bit integer, or decimal number."),
        keys::LOG_RESUME_BLE_SCAN => Some("Resume Bluetooth scan"),
        keys::LOG_CONFIG_SAVED => Some("Config saved."),
        keys::LOG_CONFIG_SAVE_FAILED => Some("Failed to save config: {error}"),
        keys::LOG_LANGUAGE_SAVED => Some("Language saved: {language}."),
        keys::LOG_LANGUAGE_SAVE_FAILED => Some("Failed to save language setting: {error}"),
        keys::LOG_CONFIG_SAVE_TASK_FAILED => Some("Config save task failed: {error}"),
        keys::LOG_CONFIG_WRITER_STOPPED => Some("Settings writer is no longer available."),
        keys::LOG_CONFIG_CHANGES_CANCELLED => Some("Canceled unsaved config changes."),
        keys::LOG_LANGUAGE_CHANGED => Some("Language changed to: {language}."),
        keys::LOG_LANGUAGE_SAVE_TASK_FAILED => Some("Language setting save task failed: {error}"),
        keys::LOG_SET_LANGUAGE => Some("Set language"),
        keys::LOG_STOP_BLE_SCAN => Some("Stop Bluetooth scan"),
        keys::LOG_HEART_RATE_RESTORED_RESUME_REPORT => {
            Some("Device heart rate recovered. Resuming OSC reporting automatically.")
        }
        keys::LOG_APP_EXITING_STOP_REPORT => Some("App is exiting, stopped reporting."),
        keys::LOG_SHUTDOWN_BLE_MANAGER => Some("Shut down Bluetooth manager"),
        keys::LOG_APP_EXITING => Some("Exiting app."),
        keys::LOG_SHUTDOWN_TASKS_TIMEOUT => {
            Some("Some background tasks did not finish before the shutdown timeout; continuing exit.")
        }
        keys::LOG_COMMAND_FAILED => Some("{action} failed: {error}"),
        keys::HTTP_ENABLED => Some("Sharing with local apps enabled; looking for a compatible app on this computer."),
        keys::HTTP_DISABLED => Some("Sharing with local apps disabled."),
        keys::HTTP_CONNECTED => Some("Heart rate is being shared with a local app on port {port}."),
        keys::HTTP_SEND_FAILED => Some("Could not reach the local app on port {port} ({count}/3)."),
        keys::HTTP_WAITING_WARNING => Some("No compatible local app is ready yet. Start one or enable heart-rate receiving there; searching will continue."),
        keys::STARTUP_SINGLE_INSTANCE_FAILED => Some("failed to acquire single instance guard"),
        keys::STARTUP_RUNTIME_FAILED => Some("failed to start async runtime"),
        keys::STARTUP_OPEN_WINDOW_FAILED => Some("failed to open main window"),

        keys::UI_DEVICE => Some("Device"),
        keys::UI_DISCONNECT => Some("Disconnect"),
        keys::UI_DISCONNECTING => Some("Disconnecting..."),
        keys::UI_DISCOVERED_DEVICES => Some("Discovered devices"),
        keys::UI_BLUETOOTH_ERROR => Some("Bluetooth error"),
        keys::UI_BLUETOOTH_UNKNOWN => Some("Bluetooth status unknown"),
        keys::UI_BLUETOOTH_UNKNOWN_DETAIL => Some("Waiting for the system Bluetooth availability state."),
        keys::UI_BLUETOOTH_UNAVAILABLE => Some("Bluetooth unavailable or off"),
        keys::UI_BLUETOOTH_UNAVAILABLE_DETAIL => Some("Turn on Bluetooth and try again."),
        keys::UI_DEVICE_NONE => Some("No device connected"),
        keys::UI_DEVICE_NONE_DETAIL => Some("Turn on Bluetooth and select a device below."),
        keys::UI_DEVICE_SCANNING => Some("Searching for devices..."),
        keys::UI_DEVICE_SCANNING_DETAIL => Some("Put the heart-rate device in connectable mode."),
        keys::UI_DEVICE_CONNECTING => Some("Connecting/switching device..."),
        keys::UI_DEVICE_CONNECTED => Some("Connected"),
        keys::UI_DEVICE_DISCONNECTING => Some("Disconnecting device..."),
        keys::UI_DEVICE_DISCONNECTED => Some("Device disconnected"),
        keys::UI_BLUETOOTH_UNAVAILABLE_NO_SEARCH => Some("Bluetooth is unavailable or off. Cannot search for devices."),
        keys::UI_NO_DEVICES => {
            Some("No devices found. Make sure Bluetooth is on and the heart-rate device is connectable.")
        }
        keys::UI_LOCK_EXITING => Some("App is exiting. Device list is temporarily unavailable"),
        keys::UI_LOCK_DISCONNECTING => Some("Disconnecting device. Cannot switch devices until it finishes"),
        keys::UI_LOCK_REPORTING => Some("Reporting stopped scanning and device switching is disabled"),
        keys::UI_HEART_RATE => Some("Heart Rate"),
        keys::UI_RECENT_HEART_RATE => Some("Recent heart-rate trend"),
        keys::UI_POINTS => Some("{current}/{limit} points"),
        keys::UI_REPORT_INTERVAL => Some("Report interval"),
        keys::UI_SAVE_CONFIG => Some("Save Config"),
        keys::UI_CANCEL_CHANGES => Some("Cancel Changes"),
        keys::UI_OSC_CONFIG => Some("OSC Config"),
        keys::UI_BATCH_OSC_HINT => Some("Send OSC parameters for debugging."),
        keys::UI_BATCH_OSC_TITLE => Some("Batch OSC Parameters"),
        keys::UI_BATCH_OSC_DESCRIPTION => Some("Send to {target}"),
        keys::UI_BATCH_OSC_SEND => Some("Send"),
        keys::UI_BATCH_OSC_CLOSE => Some("Close"),
        keys::UI_BATCH_OSC_SENDING => Some("Sending..."),
        keys::UI_BATCH_OSC_SUCCESS => Some("Sent successfully ({count} parameters)."),
        keys::CHATBOX_HINT => Some("Send additional OSC messages with heart rate"),
        keys::CHATBOX_ENABLED_HINT => Some("Additional OSC messages are enabled for heart-rate reporting"),
        keys::CHATBOX_TITLE => Some("Configure Additional OSC Messages"),
        keys::CHATBOX_DESCRIPTION => Some("When enabled, this text is sent to in-game chat while reporting heart rate."),
        keys::CHATBOX_CODE_DESCRIPTION => Some("The script runs at the heart-rate reporting interval and can send additional OSC messages."),
        keys::CHATBOX_ENABLE => Some("Send additional OSC messages"),
        keys::CHATBOX_TEXT => Some("Chat text"),
        keys::CHATBOX_TEXT_MODE => Some("Text mode"),
        keys::CHATBOX_CODE_MODE => Some("Code mode"),
        keys::CHATBOX_PREVIEW => Some("In-game preview"),
        keys::CHATBOX_PREVIEW_EMPTY => Some("Enter text to preview your message."),
        keys::CHATBOX_CODE_EMPTY => Some("Enter JavaScript before saving."),
        keys::CHATBOX_CODE_READ_FAILED => Some("Could not read the editor. Try saving again."),
        keys::CHATBOX_CODE_LOAD_FAILED => Some("Could not load the JavaScript editor."),
        keys::CHATBOX_CODE_RETRY => Some("Retry"),
        keys::CHATBOX_CODE_TOO_LONG => Some("JavaScript source exceeds 32 KiB."),
        keys::CHATBOX_CODE_SYNTAX_ERROR => Some("Fix the syntax error before saving."),
        keys::CHATBOX_CODE_VALIDATION_FAILED => Some("Could not validate the script. Try saving again."),
        keys::CHATBOX_CODE_RUNTIME_HINT => Some("Script paused after an error. Edit and save the code to resume."),
        keys::CHATBOX_CODE_RUNTIME_ERROR => Some("Runtime error. Edit and save the code to resume."),
        keys::CHATBOX_CANCEL => Some("Cancel"),
        keys::CHATBOX_SAVE => Some("Save"),
        keys::CHATBOX_EMPTY => Some("Enter a message before saving."),
        keys::CHATBOX_TOO_LONG => Some("The message exceeds the character limit."),
        keys::CHATBOX_UNAVAILABLE_VARIABLE => Some("Some variables are unavailable. Please check them."),
        keys::CHATBOX_SEND_FAILED => Some("Additional OSC messages failed: {error}"),
        keys::UI_LOGS => Some("Logs"),
        keys::UI_VERSION => Some("Version {version}"),
        keys::UI_BPM => Some("BPM"),
        keys::UI_CONFIG_HOST => Some("Host"),
        keys::UI_CONFIG_PORT => Some("Port"),
        keys::UI_CONFIG_PATH => Some("Path"),
        keys::UI_WAITING_HEART_RATE_DATA => Some("Waiting for heart-rate data"),
        keys::UI_SIGNAL_STRONG => Some("Signal Strong"),
        keys::UI_SIGNAL_MEDIUM => Some("Signal Medium"),
        keys::UI_SIGNAL_WEAK => Some("Signal Weak"),
        keys::UI_SIGNAL_VERY_WEAK => Some("Signal Very Weak"),
        keys::UI_CONFIG_CLEAN => Some("Saved"),
        keys::UI_CONFIG_DIRTY => Some("Unsaved"),
        keys::UI_CONFIG_SAVING => Some("Saving"),
        keys::UI_CONFIG_INVALID => Some("Invalid config"),
        keys::UI_REPORT_IDLE => Some("Not reporting"),
        keys::UI_REPORT_STARTING => Some("Starting"),
        keys::UI_REPORT_REPORTING => Some("Reporting"),
        keys::UI_REPORT_STOPPING => Some("Stopping"),
        keys::UI_REPORT_FAILED => Some("Failed"),
        keys::UI_REPORT_CANCEL_START => Some("Cancel"),
        keys::UI_REPORT_CANCEL_SEND => Some("Stop OSC"),
        keys::UI_REPORT_CANCELLING => Some("Stopping..."),
        keys::UI_REPORT_SAVE_CONFIG_FIRST => Some("Save Config First"),
        keys::UI_REPORT_WAIT_HEART_RATE => Some("Waiting Heart Rate"),
        keys::UI_REPORT_SEND => Some("Start OSC"),
        keys::UI_APP_INTEGRATION => Some("Sync to other apps"),
        keys::UI_APP_INTEGRATION_ENABLE_HINT => {
            Some("Turn on heart-rate reporting to other apps.")
        }
        keys::UI_APP_INTEGRATION_DISABLE_HINT => {
            Some("Turn off heart-rate reporting to other apps.")
        }
        keys::UI_APP_INTEGRATION_STATUS_DISABLED => {
            Some("Heart-rate reporting to other apps is off.")
        }
        keys::UI_APP_INTEGRATION_STATUS_SEARCHING => {
            Some("Reporting is on and looking for a compatible receiving app.")
        }
        keys::UI_APP_INTEGRATION_STATUS_CONNECTED => {
            Some("Connected to a receiving app and reporting heart rate on port {port}.")
        }

        keys::VALIDATION_OSC_HOST_EMPTY => Some("OSC host cannot be empty."),
        keys::VALIDATION_OSC_PORT_INVALID => Some("OSC port must be an integer from 1 to 65535."),
        keys::VALIDATION_REPORT_INTERVAL_INVALID => Some("Report interval must be 1s, 2s, 3s, or 5s."),
        keys::VALIDATION_OSC_PATH_EMPTY => Some("OSC path cannot be empty."),
        keys::VALIDATION_OSC_PATH_SLASH => Some("OSC path must start with /."),
        keys::VALIDATION_OSC_PATH_SPACES => Some("OSC path cannot contain spaces."),
        keys::VALIDATION_OSC_PATH_TRAILING_SLASH => Some("OSC path cannot end with /."),
        keys::VALIDATION_OSC_PATH_INVALID_CHARS => Some("OSC path contains unsupported address characters."),

        keys::CONFIG_READ_FAILED => Some("failed to read settings file {path}"),
        keys::CONFIG_PARSE_FAILED => Some("failed to parse settings file {path}"),
        keys::CONFIG_CREATE_DIR_FAILED => Some("failed to create config directory {path}"),
        keys::CONFIG_SERIALIZE_FAILED => Some("failed to serialize settings"),
        keys::CONFIG_WRITE_TMP_FAILED => Some("failed to write temporary settings file {path}"),
        keys::CONFIG_REPLACE_FAILED => Some("failed to replace settings file {path}"),
        keys::CONFIG_RESOLVE_DIR_FAILED => Some("failed to resolve user config directory"),

        keys::REPORT_USER_CANCELLED => Some("User canceled reporting."),
        keys::REPORT_STARTED => Some("Started reporting heart rate to {target} {path}, interval {interval}s."),
        keys::REPORT_WAITING_FRESH_HEART_RATE => Some("Waiting for fresh heart rate, skipped this OSC send."),
        keys::REPORT_STALE_HEART_RATE => Some("Heart-rate data is stale. Check the device connection."),
        keys::REPORT_SUCCESS => Some("OSC report succeeded: {bpm} BPM."),
        keys::REPORT_FAILED_TOO_MANY => Some("OSC failed to send 10 times in a row, stopped reporting."),
        keys::REPORT_RESOLVE_FAILED => Some("Could not resolve OSC target address: {target}"),

        keys::BLE_USER_DISCONNECT_SUPPRESS_AUTO => {
            Some("User disconnected the device. Auto-connect to the last device is disabled for this run.")
        }
        keys::BLE_USER_DISCONNECT => Some("User disconnected device."),
        keys::BLE_DETECT_FAILED => Some("Bluetooth detection failed: {error}"),
        keys::BLE_STATE_DETECT_FAILED => Some("Bluetooth state detection failed: {error}"),
        keys::BLE_STATE_DETECT_FAILED_DISCONNECT => Some("Bluetooth state detection failed, disconnected device."),
        keys::BLE_UNAVAILABLE_SCAN_FAILED => Some("Bluetooth is unavailable or off. Cannot scan: {error}"),
        keys::BLE_UNAVAILABLE_CANNOT_SCAN => Some("Bluetooth is unavailable or off. Cannot scan."),
        keys::BLE_UNAVAILABLE_DISCONNECTED => Some("Bluetooth is unavailable or off, disconnected device."),
        keys::BLE_SCAN_TIMEOUT_STATE => Some("Bluetooth device scan timed out"),
        keys::BLE_SCAN_TIMEOUT_LOG => Some("Bluetooth device scan timed out."),
        keys::BLE_SCAN_TIMEOUT_DISCONNECT => Some("Bluetooth device scan timed out, disconnected device."),
        keys::BLE_UNAVAILABLE_REFRESH_FAILED => Some("Bluetooth is unavailable or off. Could not refresh device list: {error}"),
        keys::BLE_UNAVAILABLE_REFRESH => Some("Bluetooth is unavailable or off. Could not refresh device list."),
        keys::BLE_MANAGER_INIT_FAILED => Some("Could not initialize BLE manager"),
        keys::BLE_MANAGER_INIT_TIMEOUT => Some("BLE manager initialization timed out"),
        keys::BLE_ADAPTER_READ_FAILED => Some("Could not read BLE adapter"),
        keys::BLE_ADAPTER_READ_TIMEOUT => Some("BLE adapter read timed out"),
        keys::BLE_NO_ADAPTER => Some("This computer has no available BLE adapter"),
        keys::BLE_ADAPTER_LISTEN_FAILED => Some("Could not listen to BLE adapter state"),
        keys::BLE_ADAPTER_LISTEN_TIMEOUT => Some("BLE adapter state listener timed out"),
        keys::BLE_ADAPTER_STATE_READ_FAILED => Some("Could not read BLE adapter state"),
        keys::BLE_ADAPTER_STATE_READ_TIMEOUT => Some("BLE adapter state read timed out"),
        keys::BLE_POWERED_ON => Some("Bluetooth is on, searching for devices."),
        keys::BLE_POWERED_OFF_SCAN_STOPPED => Some("System Bluetooth is off, stopped scanning."),
        keys::BLE_POWERED_OFF_DISCONNECTED => Some("System Bluetooth is off, disconnected device."),
        keys::BLE_UNKNOWN_SCAN_PAUSED => Some("Bluetooth status unknown, paused scanning."),
        keys::BLE_UNKNOWN_CONNECT_PAUSED => Some("Bluetooth status unknown, paused connection."),
        keys::BLE_PERIPHERALS_READ_TIMEOUT => Some("BLE peripheral list read timed out"),
        keys::BLE_AUTO_CONNECT_FOUND => Some("Found last connected device, auto-connecting."),
        keys::BLE_AUTO_CONNECT_SEARCHING => Some("Looking for last connected device."),
        keys::BLE_NAME_FALLBACK => {
            Some("Did not find the last device by id, matching by name instead: {name}. The saved device id will not be overwritten silently.")
        }
        keys::BLE_SCANNING_STOPPED => Some("Stopped scanning."),
        keys::BLE_SCANNING_RESUMED => Some("Resumed scanning."),
        keys::BLE_DETECT_CONNECT_FAILED => Some("Bluetooth detection failed, cannot connect device: {error}"),
        keys::BLE_POWERED_OFF_CONNECT_CANCELLED => Some("System Bluetooth is off, canceled connection request."),
        keys::BLE_STATE_CONNECT_FAILED => Some("Bluetooth state detection failed, cannot connect device: {error}"),
        keys::BLE_DEVICE_NOT_IN_SCAN => Some("Device is not in the current scan list: {device_id}"),
        keys::BLE_SWITCHING_DEVICE => Some("Switching device."),
        keys::BLE_CONNECTING_DEVICE => Some("{mode}connecting device: {device_id}."),
        keys::BLE_AUTO_MODE => Some("auto-"),
        keys::BLE_CONNECTION_TIMEOUT => {
            Some("Device connection timed out (45 seconds), canceled connection. Make sure the device is nearby, not used by another app, and Bluetooth stays on.")
        }
        keys::BLE_CONNECTION_CANCELLED => Some("Connection canceled"),
        keys::BLE_CONNECTION_CANCELLED_DEVICE => Some("Canceled connecting device: {device_id}."),
        keys::BLE_AUTO_CONNECT_SUPPRESSED => {
            Some("Auto-connect to the last device is paused for this run. Please choose a device manually.")
        }
        keys::BLE_LAST_DEVICE_SAVED => Some("Saved this device as the preferred device for next launch."),
        keys::BLE_LAST_DEVICE_SAVE_FAILED => Some("Failed to save last connected device: {error}"),
        keys::BLE_LAST_DEVICE_SAVE_TASK_FAILED => Some("Last connected device save task failed: {error}"),
        keys::BLE_DISCONNECTED_CURRENT => Some("{reason} Disconnected current device: {device_id}."),
        keys::BLE_CANCELLED_CONNECTION_ATTEMPT => Some("{reason} Canceled connection attempt: {device_id}."),
        keys::BLE_APP_EXIT_DISCONNECTED => Some("App exited, disconnected device."),
        keys::BLE_CONNECT_FAILED => Some("Failed to connect device"),
        keys::BLE_READ_SERVICES_FAILED => Some("Failed to read device GATT services"),
        keys::BLE_UNSUPPORTED_SERVICE => Some("This device does not support the standard Heart Rate Service, cannot read heart rate."),
        keys::BLE_MISSING_MEASUREMENT => Some("This device is missing the Heart Rate Measurement characteristic, cannot read heart rate."),
        keys::BLE_NOTIFICATIONS_FAILED => Some("Failed to subscribe to device notification stream"),
        keys::BLE_MEASUREMENT_SUBSCRIBE_FAILED => Some("Failed to subscribe to Heart Rate Measurement notifications"),
        keys::BLE_FIRST_HEART_RATE_TIMEOUT => Some("The device supports the standard heart-rate service, but has not reported heart rate or could not be read yet."),
        keys::BLE_NOTIFICATION_STOPPED => Some("Heart-rate notification stopped: {error}"),
        keys::BLE_NOTIFICATION_STREAM_ENDED => Some("Device notification stream ended"),

        keys::KEEP_ALIVE_MACOS_ENABLED => Some("Enabled macOS display sleep prevention."),
        keys::KEEP_ALIVE_MACOS_FAILED => Some("Failed to start caffeinate; display sleep prevention is inactive: {error}"),
        keys::KEEP_ALIVE_WINDOWS_FAILED => Some("Failed to set Windows display sleep prevention."),
        keys::KEEP_ALIVE_WINDOWS_ENABLED => Some("Enabled Windows display sleep prevention."),
        _ => None,
    }
}

fn chinese_text(key: &str) -> Option<&'static str> {
    match key {
        keys::APP_TITLE => Some("VRChat 快速心率"),
        keys::COMMON_UNKNOWN_BLE_DEVICE => Some("未知 BLE 设备"),
        keys::LOG_CONFIG_FILE => Some("配置文件：{path}。"),
        keys::LOG_CONFIG_PATH_FAILED => Some("无法确定配置文件路径：{error}"),
        keys::LOG_CONFIG_LOAD_FAILED_DEFAULT => Some("读取配置失败，已使用默认配置：{error}"),
        keys::LOG_APP_STARTED => Some("应用已启动。"),
        keys::LOG_DUPLICATE_LAUNCH_FOCUS => Some("检测到重复启动请求，已聚焦当前窗口。"),
        keys::LOG_QUIT_SIGNAL_CLEANUP => Some("收到退出信号，正在清理后台任务。"),
        keys::LOG_BLUETOOTH_UNAVAILABLE_PAUSE_REPORT => Some("蓝牙不可用，已暂停上报，等待恢复后自动重新发送。"),
        keys::LOG_SWITCH_DEVICE_STOP_REPORT => Some("正在切换设备，已停止上报。"),
        keys::LOG_DEVICE_CONNECTED => Some("已连接设备：{device}。"),
        keys::LOG_DEVICE_DISCONNECTED_PAUSE_REPORT => Some("设备已断开，已暂停上报，重连后将自动恢复发送。"),
        keys::LOG_DEVICE_DISCONNECTED_STOP_REPORT => Some("设备已断开，已停止上报。"),
        keys::LOG_OSC_SEND_FAILED => Some("OSC 发送失败 {count}/10：{error}"),
        keys::BATCH_OSC_SENT => Some("已向 {target} 发送 {count} 个 OSC 参数。"),
        keys::BATCH_OSC_SEND_FAILED => Some("批量 OSC 参数发送失败：{error}"),
        keys::BATCH_OSC_SEND_TIMEOUT => Some("批量 OSC 参数发送超时（5 秒）。"),
        keys::BATCH_OSC_INVALID_JSON => Some("JSON 格式无效：{error}"),
        keys::BATCH_OSC_OBJECT_REQUIRED => Some("JSON 顶层必须是由 OSC 路径和值组成的对象。"),
        keys::BATCH_OSC_EMPTY => Some("请至少添加一个 OSC 参数。"),
        keys::BATCH_OSC_NUMBER_OUT_OF_RANGE => Some("{path} 的数值超出了支持的 OSC 范围。"),
        keys::BATCH_OSC_UNSUPPORTED_VALUE => Some("{path} 的值必须是布尔值、32 位整数或小数。"),
        keys::LOG_RESUME_BLE_SCAN => Some("恢复蓝牙扫描"),
        keys::LOG_CONFIG_SAVED => Some("配置已保存。"),
        keys::LOG_CONFIG_SAVE_FAILED => Some("保存配置失败：{error}"),
        keys::LOG_LANGUAGE_SAVED => Some("语言已保存：{language}。"),
        keys::LOG_LANGUAGE_SAVE_FAILED => Some("保存语言设置失败：{error}"),
        keys::LOG_CONFIG_SAVE_TASK_FAILED => Some("保存配置任务失败：{error}"),
        keys::LOG_CONFIG_WRITER_STOPPED => Some("配置写入任务已停止。"),
        keys::LOG_CONFIG_CHANGES_CANCELLED => Some("已取消未保存的配置修改。"),
        keys::LOG_LANGUAGE_CHANGED => Some("语言已切换为：{language}。"),
        keys::LOG_LANGUAGE_SAVE_TASK_FAILED => Some("保存语言设置任务失败：{error}"),
        keys::LOG_SET_LANGUAGE => Some("设置语言"),
        keys::LOG_STOP_BLE_SCAN => Some("停止蓝牙扫描"),
        keys::LOG_HEART_RATE_RESTORED_RESUME_REPORT => Some("设备心率已恢复，自动恢复 OSC 上报。"),
        keys::LOG_APP_EXITING_STOP_REPORT => Some("应用正在退出，已停止上报。"),
        keys::LOG_SHUTDOWN_BLE_MANAGER => Some("关闭蓝牙管理器"),
        keys::LOG_APP_EXITING => Some("正在退出应用。"),
        keys::LOG_SHUTDOWN_TASKS_TIMEOUT => Some("部分后台任务未在退出超时时间内完成，已继续退出。"),
        keys::LOG_COMMAND_FAILED => Some("{action}失败：{error}"),
        keys::HTTP_ENABLED => Some("已开启本机应用共享，正在查找兼容应用。"),
        keys::HTTP_DISABLED => Some("已关闭本机应用共享。"),
        keys::HTTP_CONNECTED => Some("正在通过本地端口 {port} 向本机应用共享心率。"),
        keys::HTTP_SEND_FAILED => Some("无法连接本地端口 {port} 上的应用（{count}/3）。"),
        keys::HTTP_WAITING_WARNING => Some("尚无兼容的本机应用准备接收。请启动接收应用或在其中开启心率接收；本软件会继续查找。"),
        keys::STARTUP_SINGLE_INSTANCE_FAILED => Some("获取单实例锁失败"),
        keys::STARTUP_RUNTIME_FAILED => Some("启动异步运行时失败"),
        keys::STARTUP_OPEN_WINDOW_FAILED => Some("打开主窗口失败"),

        keys::UI_DEVICE => Some("设备"),
        keys::UI_DISCONNECT => Some("断开"),
        keys::UI_DISCONNECTING => Some("正在断开…"),
        keys::UI_DISCOVERED_DEVICES => Some("发现的设备"),
        keys::UI_BLUETOOTH_ERROR => Some("蓝牙异常"),
        keys::UI_BLUETOOTH_UNKNOWN => Some("蓝牙状态未知"),
        keys::UI_BLUETOOTH_UNKNOWN_DETAIL => Some("等待系统返回蓝牙可用状态。"),
        keys::UI_BLUETOOTH_UNAVAILABLE => Some("蓝牙不可用或未打开"),
        keys::UI_BLUETOOTH_UNAVAILABLE_DETAIL => Some("请开启蓝牙后重试。"),
        keys::UI_DEVICE_NONE => Some("未连接设备"),
        keys::UI_DEVICE_NONE_DETAIL => Some("请打开蓝牙并选择下方设备。"),
        keys::UI_DEVICE_SCANNING => Some("正在搜索设备…"),
        keys::UI_DEVICE_SCANNING_DETAIL => Some("请让心率设备处于可连接状态。"),
        keys::UI_DEVICE_CONNECTING => Some("正在连接/切换设备…"),
        keys::UI_DEVICE_CONNECTED => Some("已连接"),
        keys::UI_DEVICE_DISCONNECTING => Some("正在断开设备…"),
        keys::UI_DEVICE_DISCONNECTED => Some("设备已断开"),
        keys::UI_BLUETOOTH_UNAVAILABLE_NO_SEARCH => Some("蓝牙不可用或未打开，无法搜索设备。"),
        keys::UI_NO_DEVICES => Some("未发现设备。请确认蓝牙已打开，并让心率设备处于可连接状态。"),
        keys::UI_LOCK_EXITING => Some("应用正在退出，设备列表暂不可操作"),
        keys::UI_LOCK_DISCONNECTING => Some("正在断开设备，完成前不能切换设备"),
        keys::UI_LOCK_REPORTING => Some("上报中已停止扫描并禁止切换设备"),
        keys::UI_HEART_RATE => Some("心率"),
        keys::UI_RECENT_HEART_RATE => Some("最近心率波动"),
        keys::UI_POINTS => Some("{current}/{limit} 点"),
        keys::UI_REPORT_INTERVAL => Some("上报间隔"),
        keys::UI_SAVE_CONFIG => Some("保存配置"),
        keys::UI_CANCEL_CHANGES => Some("取消修改"),
        keys::UI_OSC_CONFIG => Some("OSC 配置"),
        keys::UI_BATCH_OSC_HINT => Some("发送 OSC 参数进行调试。"),
        keys::UI_BATCH_OSC_TITLE => Some("批量设置 OSC 参数"),
        keys::UI_BATCH_OSC_DESCRIPTION => Some("发送到 {target}"),
        keys::UI_BATCH_OSC_SEND => Some("发送"),
        keys::UI_BATCH_OSC_CLOSE => Some("关闭"),
        keys::UI_BATCH_OSC_SENDING => Some("正在发送…"),
        keys::UI_BATCH_OSC_SUCCESS => Some("发送成功（{count} 个参数）。"),
        keys::CHATBOX_HINT => Some("随心率上报发送额外的 OSC 消息"),
        keys::CHATBOX_ENABLED_HINT => Some("已启用额外 OSC 消息发送，上报时生效"),
        keys::CHATBOX_TITLE => Some("配置额外 OSC 消息"),
        keys::CHATBOX_DESCRIPTION => Some("启用后，在上报心率时，会同步将如下文本发送到游戏内聊天消息。"),
        keys::CHATBOX_CODE_DESCRIPTION => Some("代码按心率上报间隔运行，可以发送额外的 OSC 消息。"),
        keys::CHATBOX_ENABLE => Some("启用额外 OSC 消息发送"),
        keys::CHATBOX_TEXT => Some("聊天文本"),
        keys::CHATBOX_TEXT_MODE => Some("文本模式"),
        keys::CHATBOX_CODE_MODE => Some("代码模式"),
        keys::CHATBOX_PREVIEW => Some("游戏内消息预览"),
        keys::CHATBOX_PREVIEW_EMPTY => Some("输入文本后即可预览。"),
        keys::CHATBOX_CODE_EMPTY => Some("请输入 JavaScript 代码。"),
        keys::CHATBOX_CODE_READ_FAILED => Some("暂时无法读取编辑器，请再次保存。"),
        keys::CHATBOX_CODE_LOAD_FAILED => Some("无法加载 JavaScript 编辑器。"),
        keys::CHATBOX_CODE_RETRY => Some("重试"),
        keys::CHATBOX_CODE_TOO_LONG => Some("JavaScript 源码超出 32 KiB。"),
        keys::CHATBOX_CODE_SYNTAX_ERROR => Some("有语法错误，请修复后再保存"),
        keys::CHATBOX_CODE_VALIDATION_FAILED => Some("暂时无法校验代码，请再次保存。"),
        keys::CHATBOX_CODE_RUNTIME_HINT => Some("代码出错后已暂停。修改并保存代码后恢复发送。"),
        keys::CHATBOX_CODE_RUNTIME_ERROR => Some("运行报错。修改并保存代码后恢复发送。"),
        keys::CHATBOX_CANCEL => Some("取消"),
        keys::CHATBOX_SAVE => Some("保存"),
        keys::CHATBOX_EMPTY => Some("聊天文本不能为空。"),
        keys::CHATBOX_TOO_LONG => Some("聊天文本超出字符上限。"),
        keys::CHATBOX_UNAVAILABLE_VARIABLE => Some("有不可用的变量，请检查"),
        keys::CHATBOX_SEND_FAILED => Some("额外 OSC 消息发送失败：{error}"),
        keys::UI_LOGS => Some("日志"),
        keys::UI_VERSION => Some("版本 {version}"),
        keys::UI_BPM => Some("BPM"),
        keys::UI_CONFIG_HOST => Some("Host"),
        keys::UI_CONFIG_PORT => Some("Port"),
        keys::UI_CONFIG_PATH => Some("Path"),
        keys::UI_WAITING_HEART_RATE_DATA => Some("等待心率数据"),
        keys::UI_SIGNAL_STRONG => Some("信号 强"),
        keys::UI_SIGNAL_MEDIUM => Some("信号 中"),
        keys::UI_SIGNAL_WEAK => Some("信号 弱"),
        keys::UI_SIGNAL_VERY_WEAK => Some("信号 极弱"),
        keys::UI_CONFIG_CLEAN => Some("已保存"),
        keys::UI_CONFIG_DIRTY => Some("未保存"),
        keys::UI_CONFIG_SAVING => Some("保存中"),
        keys::UI_CONFIG_INVALID => Some("配置无效"),
        keys::UI_REPORT_IDLE => Some("未上报"),
        keys::UI_REPORT_STARTING => Some("启动中"),
        keys::UI_REPORT_REPORTING => Some("上报中"),
        keys::UI_REPORT_STOPPING => Some("停止中"),
        keys::UI_REPORT_FAILED => Some("失败"),
        keys::UI_REPORT_CANCEL_START => Some("取消"),
        keys::UI_REPORT_CANCEL_SEND => Some("停止 OSC"),
        keys::UI_REPORT_CANCELLING => Some("正在停止…"),
        keys::UI_REPORT_SAVE_CONFIG_FIRST => Some("请先保存配置"),
        keys::UI_REPORT_WAIT_HEART_RATE => Some("等待心率"),
        keys::UI_REPORT_SEND => Some("开始 OSC"),
        keys::UI_APP_INTEGRATION => Some("同步到其他应用"),
        keys::UI_APP_INTEGRATION_ENABLE_HINT => Some("点击开启向其他应用上报心率。"),
        keys::UI_APP_INTEGRATION_DISABLE_HINT => Some("点击关闭向其他应用上报心率。"),
        keys::UI_APP_INTEGRATION_STATUS_DISABLED => Some("当前未开启向其他应用上报心率。"),
        keys::UI_APP_INTEGRATION_STATUS_SEARCHING => {
            Some("上报已开启，正在查找可接收心率的应用。")
        }
        keys::UI_APP_INTEGRATION_STATUS_CONNECTED => {
            Some("已连接接收应用，正在上报心率（端口 {port}）。")
        }

        keys::VALIDATION_OSC_HOST_EMPTY => Some("OSC host 不能为空。"),
        keys::VALIDATION_OSC_PORT_INVALID => Some("OSC port 必须是 1 到 65535 的整数。"),
        keys::VALIDATION_REPORT_INTERVAL_INVALID => Some("上报间隔必须选择 1s、2s、3s 或 5s。"),
        keys::VALIDATION_OSC_PATH_EMPTY => Some("OSC path 不能为空。"),
        keys::VALIDATION_OSC_PATH_SLASH => Some("OSC path 必须以 / 开头。"),
        keys::VALIDATION_OSC_PATH_SPACES => Some("OSC path 不能包含空格。"),
        keys::VALIDATION_OSC_PATH_TRAILING_SLASH => Some("OSC path 不能以 / 结尾。"),
        keys::VALIDATION_OSC_PATH_INVALID_CHARS => Some("OSC path 包含不支持的地址字符。"),

        keys::CONFIG_READ_FAILED => Some("读取配置文件失败 {path}"),
        keys::CONFIG_PARSE_FAILED => Some("解析配置文件失败 {path}"),
        keys::CONFIG_CREATE_DIR_FAILED => Some("创建配置目录失败 {path}"),
        keys::CONFIG_SERIALIZE_FAILED => Some("序列化配置失败"),
        keys::CONFIG_WRITE_TMP_FAILED => Some("写入临时配置文件失败 {path}"),
        keys::CONFIG_REPLACE_FAILED => Some("替换配置文件失败 {path}"),
        keys::CONFIG_RESOLVE_DIR_FAILED => Some("解析用户配置目录失败"),

        keys::REPORT_USER_CANCELLED => Some("用户取消上报。"),
        keys::REPORT_STARTED => Some("开始上报心率到 {target} {path}，间隔 {interval}s。"),
        keys::REPORT_WAITING_FRESH_HEART_RATE => Some("等待最新心率，已暂停本次 OSC 发送。"),
        keys::REPORT_STALE_HEART_RATE => Some("心率数据已过期，请检查设备连接。"),
        keys::REPORT_SUCCESS => Some("OSC 上报成功：{bpm} BPM。"),
        keys::REPORT_FAILED_TOO_MANY => Some("OSC 连续发送失败 10 次，已停止上报。"),
        keys::REPORT_RESOLVE_FAILED => Some("无法解析 OSC 目标地址：{target}"),

        keys::BLE_USER_DISCONNECT_SUPPRESS_AUTO => Some("用户已主动断开设备，本次运行不再自动连接上次设备。"),
        keys::BLE_USER_DISCONNECT => Some("用户断开设备。"),
        keys::BLE_DETECT_FAILED => Some("蓝牙检测失败：{error}"),
        keys::BLE_STATE_DETECT_FAILED => Some("蓝牙状态检测失败：{error}"),
        keys::BLE_STATE_DETECT_FAILED_DISCONNECT => Some("蓝牙状态检测失败，已断开设备。"),
        keys::BLE_UNAVAILABLE_SCAN_FAILED => Some("蓝牙不可用或未打开，无法扫描：{error}"),
        keys::BLE_UNAVAILABLE_CANNOT_SCAN => Some("蓝牙不可用或未打开，无法扫描。"),
        keys::BLE_UNAVAILABLE_DISCONNECTED => Some("蓝牙不可用或未打开，已断开设备。"),
        keys::BLE_SCAN_TIMEOUT_STATE => Some("扫描蓝牙设备超时"),
        keys::BLE_SCAN_TIMEOUT_LOG => Some("扫描蓝牙设备超时。"),
        keys::BLE_SCAN_TIMEOUT_DISCONNECT => Some("扫描蓝牙设备超时，已断开设备。"),
        keys::BLE_UNAVAILABLE_REFRESH_FAILED => Some("蓝牙不可用或未打开，无法刷新设备列表：{error}"),
        keys::BLE_UNAVAILABLE_REFRESH => Some("蓝牙不可用或未打开，无法刷新设备列表。"),
        keys::BLE_MANAGER_INIT_FAILED => Some("无法初始化 BLE manager"),
        keys::BLE_MANAGER_INIT_TIMEOUT => Some("初始化 BLE manager 超时"),
        keys::BLE_ADAPTER_READ_FAILED => Some("无法读取 BLE adapter"),
        keys::BLE_ADAPTER_READ_TIMEOUT => Some("读取 BLE adapter 超时"),
        keys::BLE_NO_ADAPTER => Some("当前电脑没有可用 BLE adapter"),
        keys::BLE_ADAPTER_LISTEN_FAILED => Some("无法监听 BLE adapter 状态"),
        keys::BLE_ADAPTER_LISTEN_TIMEOUT => Some("监听 BLE adapter 状态超时"),
        keys::BLE_ADAPTER_STATE_READ_FAILED => Some("无法读取 BLE adapter 状态"),
        keys::BLE_ADAPTER_STATE_READ_TIMEOUT => Some("读取 BLE adapter 状态超时"),
        keys::BLE_POWERED_ON => Some("蓝牙已打开，开始搜索设备。"),
        keys::BLE_POWERED_OFF_SCAN_STOPPED => Some("系统蓝牙已关闭，已停止扫描。"),
        keys::BLE_POWERED_OFF_DISCONNECTED => Some("系统蓝牙已关闭，已断开设备。"),
        keys::BLE_UNKNOWN_SCAN_PAUSED => Some("蓝牙状态未知，已暂停扫描。"),
        keys::BLE_UNKNOWN_CONNECT_PAUSED => Some("蓝牙状态未知，已暂停连接。"),
        keys::BLE_PERIPHERALS_READ_TIMEOUT => Some("读取 BLE peripheral 列表超时"),
        keys::BLE_AUTO_CONNECT_FOUND => Some("发现上次连接设备，正在自动连接。"),
        keys::BLE_AUTO_CONNECT_SEARCHING => Some("正在寻找上次连接设备。"),
        keys::BLE_NAME_FALLBACK => Some("未按 id 找到上次设备，改用 name 匹配：{name}。不会静默覆盖保存的设备 id。"),
        keys::BLE_SCANNING_STOPPED => Some("已停止扫描。"),
        keys::BLE_SCANNING_RESUMED => Some("已恢复扫描。"),
        keys::BLE_DETECT_CONNECT_FAILED => Some("蓝牙检测失败，无法连接设备：{error}"),
        keys::BLE_POWERED_OFF_CONNECT_CANCELLED => Some("系统蓝牙未打开，已取消连接请求。"),
        keys::BLE_STATE_CONNECT_FAILED => Some("蓝牙状态检测失败，无法连接设备：{error}"),
        keys::BLE_DEVICE_NOT_IN_SCAN => Some("设备不在当前扫描列表中：{device_id}"),
        keys::BLE_SWITCHING_DEVICE => Some("正在切换设备。"),
        keys::BLE_CONNECTING_DEVICE => Some("正在{mode}连接设备：{device_id}。"),
        keys::BLE_AUTO_MODE => Some("自动"),
        keys::BLE_CONNECTION_TIMEOUT => Some("连接设备超时（45 秒），已取消连接。请确认设备在附近、未被其他应用占用，并保持蓝牙打开。"),
        keys::BLE_CONNECTION_CANCELLED => Some("连接已取消"),
        keys::BLE_CONNECTION_CANCELLED_DEVICE => Some("已取消连接设备：{device_id}。"),
        keys::BLE_AUTO_CONNECT_SUPPRESSED => Some("本次运行已暂停自动连接上次设备，请手动选择设备连接。"),
        keys::BLE_LAST_DEVICE_SAVED => Some("已保存该设备为下次优先连接设备。"),
        keys::BLE_LAST_DEVICE_SAVE_FAILED => Some("保存上次连接设备失败：{error}"),
        keys::BLE_LAST_DEVICE_SAVE_TASK_FAILED => Some("保存上次连接设备任务失败：{error}"),
        keys::BLE_DISCONNECTED_CURRENT => Some("{reason} 已断开当前设备：{device_id}。"),
        keys::BLE_CANCELLED_CONNECTION_ATTEMPT => Some("{reason} 已取消连接尝试：{device_id}。"),
        keys::BLE_APP_EXIT_DISCONNECTED => Some("应用退出，已断开设备。"),
        keys::BLE_CONNECT_FAILED => Some("连接设备失败"),
        keys::BLE_READ_SERVICES_FAILED => Some("读取设备 GATT services 失败"),
        keys::BLE_UNSUPPORTED_SERVICE => Some("该设备不支持标准 Heart Rate Service，无法读取心率。"),
        keys::BLE_MISSING_MEASUREMENT => Some("该设备缺少 Heart Rate Measurement characteristic，无法读取心率。"),
        keys::BLE_NOTIFICATIONS_FAILED => Some("订阅设备 notification 流失败"),
        keys::BLE_MEASUREMENT_SUBSCRIBE_FAILED => Some("订阅 Heart Rate Measurement notification 失败"),
        keys::BLE_FIRST_HEART_RATE_TIMEOUT => Some("设备支持标准心率服务，但暂未上报心率或无法读取心率。"),
        keys::BLE_NOTIFICATION_STOPPED => Some("心率 notification 已停止：{error}"),
        keys::BLE_NOTIFICATION_STREAM_ENDED => Some("设备 notification 流已结束"),

        keys::KEEP_ALIVE_MACOS_ENABLED => Some("已启用 macOS 防熄屏。"),
        keys::KEEP_ALIVE_MACOS_FAILED => Some("启动 caffeinate 失败，防熄屏未生效：{error}"),
        keys::KEEP_ALIVE_WINDOWS_FAILED => Some("设置 Windows 防熄屏失败。"),
        keys::KEEP_ALIVE_WINDOWS_ENABLED => Some("已启用 Windows 防熄屏。"),
        _ => None,
    }
}
