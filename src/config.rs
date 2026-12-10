use std::fs;
use std::io;
use std::path::PathBuf;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::chatbox::ChatboxSettings;
use crate::i18n::{self, default_language, Language};

pub const APP_NAME: &str = "vrchat-fast-heart";
const SETTINGS_FILE: &str = "settings.json";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Settings {
    #[serde(default, alias = "data_analyzer_enabled")]
    pub http_receiver_enabled: bool,
    pub osc_host: String,
    pub osc_port: u16,
    pub osc_path: String,
    #[serde(default = "default_debug_osc_json")]
    pub debug_osc_json: String,
    #[serde(default)]
    pub chatbox: ChatboxSettings,
    #[serde(default = "default_report_interval_secs")]
    pub report_interval_secs: u64,
    #[serde(default = "default_language")]
    pub language: Language,
    pub last_device_id: Option<String>,
    pub last_device_name: Option<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            http_receiver_enabled: false,
            osc_host: "127.0.0.1".to_owned(),
            osc_port: 9000,
            osc_path: "/avatar/parameters/HeartRate".to_owned(),
            debug_osc_json: default_debug_osc_json(),
            chatbox: ChatboxSettings::default(),
            report_interval_secs: default_report_interval_secs(),
            language: default_language(),
            last_device_id: None,
            last_device_name: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DraftSettings {
    pub osc_host: String,
    pub osc_port: String,
    pub osc_path: String,
    pub report_interval_secs: u64,
}

impl From<&Settings> for DraftSettings {
    fn from(settings: &Settings) -> Self {
        Self {
            osc_host: settings.osc_host.clone(),
            osc_port: settings.osc_port.to_string(),
            osc_path: settings.osc_path.clone(),
            report_interval_secs: settings.report_interval_secs,
        }
    }
}

impl DraftSettings {
    pub fn validate(&self, current: &Settings) -> Result<Settings, String> {
        self.validate_with_language(current, current.language)
    }

    pub fn validate_with_language(
        &self,
        current: &Settings,
        language: Language,
    ) -> Result<Settings, String> {
        let host = self.osc_host.trim();
        if host.is_empty() {
            return Err(i18n::t(language, i18n::keys::VALIDATION_OSC_HOST_EMPTY).to_owned());
        }

        let port: u16 =
            self.osc_port.trim().parse().map_err(|_| {
                i18n::t(language, i18n::keys::VALIDATION_OSC_PORT_INVALID).to_owned()
            })?;

        if port == 0 {
            return Err(i18n::t(language, i18n::keys::VALIDATION_OSC_PORT_INVALID).to_owned());
        }

        let path = self.osc_path.trim();
        validate_osc_path_with_language(path, language)?;
        validate_report_interval_secs_with_language(self.report_interval_secs, language)?;

        Ok(Settings {
            osc_host: host.to_owned(),
            osc_port: port,
            osc_path: path.to_owned(),
            report_interval_secs: self.report_interval_secs,
            ..current.clone()
        })
    }

    pub fn differs_from(&self, settings: &Settings) -> bool {
        self.osc_host != settings.osc_host
            || self.osc_port != settings.osc_port.to_string()
            || self.osc_path != settings.osc_path
            || self.report_interval_secs != settings.report_interval_secs
    }
}

pub const REPORT_INTERVAL_OPTIONS_SECS: [u64; 4] = [1, 2, 3, 5];

pub fn default_report_interval_secs() -> u64 {
    2
}

pub fn default_debug_osc_json() -> String {
    "{\n  \"/avatar/parameters/LipSync_Enhanced\": true,\n  \"/avatar/parameters/EyeLook_Smoothing\": false\n}"
        .to_owned()
}

pub fn validate_report_interval_secs_with_language(
    secs: u64,
    language: Language,
) -> Result<(), String> {
    if REPORT_INTERVAL_OPTIONS_SECS.contains(&secs) {
        Ok(())
    } else {
        Err(i18n::t(language, i18n::keys::VALIDATION_REPORT_INTERVAL_INVALID).to_owned())
    }
}

pub fn validate_osc_path_with_language(path: &str, language: Language) -> Result<(), String> {
    if path.is_empty() {
        return Err(i18n::t(language, i18n::keys::VALIDATION_OSC_PATH_EMPTY).to_owned());
    }
    if !path.starts_with('/') {
        return Err(i18n::t(language, i18n::keys::VALIDATION_OSC_PATH_SLASH).to_owned());
    }
    if path.chars().any(char::is_whitespace) {
        return Err(i18n::t(language, i18n::keys::VALIDATION_OSC_PATH_SPACES).to_owned());
    }
    if path.len() > 1 && path.ends_with('/') {
        return Err(i18n::t(language, i18n::keys::VALIDATION_OSC_PATH_TRAILING_SLASH).to_owned());
    }

    let invalid = ['#', '*', ',', '?', '[', ']', '{', '}'];
    if path
        .chars()
        .any(|ch| ch.is_control() || invalid.contains(&ch))
    {
        return Err(i18n::t(language, i18n::keys::VALIDATION_OSC_PATH_INVALID_CHARS).to_owned());
    }

    Ok(())
}

pub fn load_settings() -> Result<Settings> {
    let language = default_language();
    let path = settings_path()?;
    if !path.exists() {
        return Ok(Settings::default());
    }

    let bytes = fs::read(&path).with_context(|| {
        i18n::tf(
            language,
            i18n::keys::CONFIG_READ_FAILED,
            &[("path", path.display().to_string())],
        )
    })?;
    serde_json::from_slice(&bytes).with_context(|| {
        i18n::tf(
            language,
            i18n::keys::CONFIG_PARSE_FAILED,
            &[("path", path.display().to_string())],
        )
    })
}

pub fn save_settings(settings: &Settings) -> Result<()> {
    let language = settings.language;
    let path = settings_path()?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).with_context(|| {
            i18n::tf(
                language,
                i18n::keys::CONFIG_CREATE_DIR_FAILED,
                &[("path", parent.display().to_string())],
            )
        })?;
    }

    let json = serde_json::to_vec_pretty(settings)
        .context(i18n::t(language, i18n::keys::CONFIG_SERIALIZE_FAILED))?;
    let tmp_path = path.with_extension("json.tmp");
    fs::write(&tmp_path, json).with_context(|| {
        i18n::tf(
            language,
            i18n::keys::CONFIG_WRITE_TMP_FAILED,
            &[("path", tmp_path.display().to_string())],
        )
    })?;

    atomic_replace(&tmp_path, &path).with_context(|| {
        i18n::tf(
            language,
            i18n::keys::CONFIG_REPLACE_FAILED,
            &[("path", path.display().to_string())],
        )
    })
}

pub fn settings_path() -> Result<PathBuf> {
    platform_config_dir()
        .map(|dir| dir.join(APP_NAME).join(SETTINGS_FILE))
        .context(i18n::t(
            default_language(),
            i18n::keys::CONFIG_RESOLVE_DIR_FAILED,
        ))
}

#[cfg(target_os = "windows")]
fn platform_config_dir() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(PathBuf::from)
}

#[cfg(not(target_os = "windows"))]
fn platform_config_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .map(|home| home.join(".config"))
}

#[cfg(target_os = "windows")]
fn atomic_replace(tmp_path: &std::path::Path, path: &std::path::Path) -> io::Result<()> {
    if path.exists() {
        fs::remove_file(path)?;
    }
    fs::rename(tmp_path, path)
}

#[cfg(not(target_os = "windows"))]
fn atomic_replace(tmp_path: &std::path::Path, path: &std::path::Path) -> io::Result<()> {
    fs::rename(tmp_path, path)
}

#[cfg(test)]
mod tests {
    use super::{DraftSettings, Settings};

    #[test]
    fn legacy_osc_switch_is_ignored_and_http_receiver_stays_disabled() {
        let json = r#"{
            "osc_enabled":false,
            "osc_host":"127.0.0.1",
            "osc_port":9000,
            "osc_path":"/avatar/parameters/HeartRate",
            "report_interval_secs":2,
            "language":"en",
            "last_device_id":null,
            "last_device_name":null
        }"#;
        let settings: Settings = serde_json::from_str(json).unwrap();
        assert!(!settings.http_receiver_enabled);
    }

    #[test]
    fn osc_draft_validation_preserves_http_receiver_switch() {
        let current = Settings {
            http_receiver_enabled: true,
            ..Settings::default()
        };
        let validated = DraftSettings::from(&current).validate(&current).unwrap();
        assert!(validated.http_receiver_enabled);
    }

    #[test]
    fn osc_draft_validation_preserves_chatbox_settings() {
        let mut current = Settings::default();
        current.chatbox.enabled = true;
        current.chatbox.template = "心率 {{bpm}}".into();
        let mut draft = DraftSettings::from(&current);
        draft.osc_port = "9001".into();
        let validated = draft.validate(&current).unwrap();
        assert_eq!(validated.chatbox, current.chatbox);
        let saved = serde_json::to_string(&validated).unwrap();
        assert_eq!(serde_json::from_str::<Settings>(&saved).unwrap(), validated);
    }

    #[test]
    fn legacy_receiver_key_migrates_to_generic_http_receiver_key() {
        let json = serde_json::json!({
            "data_analyzer_enabled": true,
            "osc_host": "127.0.0.1",
            "osc_port": 9000,
            "osc_path": "/avatar/parameters/HeartRate",
            "report_interval_secs": 2,
            "language": "en",
            "last_device_id": null,
            "last_device_name": null
        });
        let settings: Settings = serde_json::from_value(json).unwrap();
        assert!(settings.http_receiver_enabled);
        let saved = serde_json::to_value(settings).unwrap();
        assert_eq!(saved["http_receiver_enabled"], true);
        assert!(saved.get("data_analyzer_enabled").is_none());
    }

    #[test]
    fn legacy_settings_preserve_saved_code_mode_and_script() {
        let json = r#"{
            "osc_host":"127.0.0.1",
            "osc_port":9000,
            "osc_path":"/avatar/parameters/HeartRate",
            "chatbox":{
                "enabled":true,
                "template":"BPM {{bpm}}",
                "code_mode":true,
                "code":"function render(ctx) { return String(ctx.bpm); }"
            }
        }"#;

        let settings: Settings = serde_json::from_str(json).unwrap();
        assert!(settings.chatbox.enabled);
        assert!(settings.chatbox.code_mode);
        assert_eq!(settings.chatbox.template, "BPM {{bpm}}");
        assert_eq!(
            settings.chatbox.code,
            "function render(ctx) { return String(ctx.bpm); }"
        );
        assert!(settings.chatbox.paused_code.is_none());
    }

    #[test]
    fn older_config_gets_default_debug_osc_json() {
        let json = r#"{
            "osc_host":"127.0.0.1",
            "osc_port":9000,
            "osc_path":"/avatar/parameters/HeartRate",
            "report_interval_secs":2,
            "language":"en",
            "last_device_id":null,
            "last_device_name":null
        }"#;

        let settings: Settings = serde_json::from_str(json).unwrap();
        assert!(settings.debug_osc_json.contains("LipSync_Enhanced"));
        assert!(!settings.chatbox.enabled);
        assert_eq!(settings.chatbox.template, "♡ {{bpm}}");
    }
}
