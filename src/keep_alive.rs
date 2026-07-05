use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use crate::app::AppEvent;
use crate::i18n::Language;

pub async fn run_keep_alive(
    events: mpsc::Sender<AppEvent>,
    language: Language,
    cancel: CancellationToken,
) {
    platform::run(events, language, cancel).await;
}

#[cfg(target_os = "macos")]
mod platform {
    use std::process::Stdio;
    use std::time::Duration;

    use tokio::process::Command;
    use tokio::sync::mpsc;
    use tokio::time::sleep;
    use tokio_util::sync::CancellationToken;

    use crate::app::AppEvent;
    use crate::i18n::{self, Language};
    use crate::log_buffer::LogLevel;

    pub async fn run(
        events: mpsc::Sender<AppEvent>,
        language: Language,
        cancel: CancellationToken,
    ) {
        let mut child: Option<tokio::process::Child> = None;

        loop {
            if let Some(mut old_child) = child.take() {
                let _ = old_child.kill().await;
            }

            let parent_pid = std::process::id().to_string();
            let mut command = Command::new("caffeinate");
            command
                .args(["-dimsu", "-w", parent_pid.as_str(), "-t", "600"])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .kill_on_drop(true);

            match command.spawn() {
                Ok(process) => {
                    child = Some(process);
                    let _ = events.try_send(AppEvent::Log(
                        LogLevel::Info,
                        i18n::t(language, i18n::keys::KEEP_ALIVE_MACOS_ENABLED).to_owned(),
                    ));
                }
                Err(error) => {
                    let _ = events.try_send(AppEvent::Log(
                        LogLevel::Warn,
                        i18n::tf(
                            language,
                            i18n::keys::KEEP_ALIVE_MACOS_FAILED,
                            &[("error", error.to_string())],
                        ),
                    ));
                }
            }

            tokio::select! {
                _ = cancel.cancelled() => {
                    if let Some(mut running) = child {
                        let _ = running.kill().await;
                    }
                    return;
                }
                _ = sleep(Duration::from_secs(600)) => {}
            }
        }
    }
}

#[cfg(target_os = "windows")]
mod platform {
    use std::sync::mpsc as std_mpsc;
    use std::thread;

    use tokio::sync::mpsc;
    use tokio_util::sync::CancellationToken;
    use windows::Win32::System::Power::{
        SetThreadExecutionState, ES_CONTINUOUS, ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED,
        EXECUTION_STATE,
    };

    use crate::app::AppEvent;
    use crate::i18n::{self, Language};
    use crate::log_buffer::LogLevel;

    pub async fn run(
        events: mpsc::Sender<AppEvent>,
        language: Language,
        cancel: CancellationToken,
    ) {
        let (stop_tx, stop_rx) = std_mpsc::channel();
        let handle = thread::spawn(move || {
            unsafe {
                let result = SetThreadExecutionState(
                    ES_CONTINUOUS | ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED,
                );
                if result == EXECUTION_STATE(0) {
                    let _ = events.try_send(AppEvent::Log(
                        LogLevel::Warn,
                        i18n::t(language, i18n::keys::KEEP_ALIVE_WINDOWS_FAILED).to_owned(),
                    ));
                } else {
                    let _ = events.try_send(AppEvent::Log(
                        LogLevel::Info,
                        i18n::t(language, i18n::keys::KEEP_ALIVE_WINDOWS_ENABLED).to_owned(),
                    ));
                }
            }

            let _ = stop_rx.recv();

            unsafe {
                let _ = SetThreadExecutionState(ES_CONTINUOUS);
            }
        });

        cancel.cancelled().await;

        let _ = stop_tx.send(());
        let _ = tokio::task::spawn_blocking(move || handle.join()).await;
    }
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
mod platform {
    use tokio::sync::mpsc;
    use tokio_util::sync::CancellationToken;

    use crate::app::AppEvent;
    use crate::i18n::Language;

    pub async fn run(
        _events: mpsc::Sender<AppEvent>,
        _language: Language,
        cancel: CancellationToken,
    ) {
        cancel.cancelled().await;
    }
}
