use std::net::SocketAddr;
use std::num::NonZeroU16;
use std::sync::Arc;
use std::time::{Duration, Instant};

use rosc::{encoder, OscMessage, OscPacket, OscType};
use serde_json::Value;
use tokio::net::{lookup_host, UdpSocket};
use tokio::sync::{mpsc, watch};
use tokio::time::{interval, timeout, MissedTickBehavior};
use tokio_util::sync::CancellationToken;

use crate::app::AppEvent;
use crate::chatbox::ChatboxProgram;
use crate::config::Settings;
use crate::heart_rate::{HeartRateSnapshot, HEART_RATE_STOP_AFTER};
use crate::i18n;
use crate::log_buffer::LogLevel;

const MAX_NETWORK_FAILURES: u8 = 10;
const EVENT_SEND_TIMEOUT: Duration = Duration::from_millis(250);
const CHATBOX_INPUT: &str = "/chatbox/input";

#[derive(Debug)]
pub struct OscParameter {
    addr: String,
    value: OscType,
}

pub fn parse_parameter_batch(
    input: &str,
    language: crate::i18n::Language,
) -> Result<Vec<OscParameter>, String> {
    let value: Value = serde_json::from_str(input).map_err(|error| {
        i18n::tf(
            language,
            i18n::keys::BATCH_OSC_INVALID_JSON,
            &[("error", error.to_string())],
        )
    })?;
    let object = value
        .as_object()
        .ok_or_else(|| i18n::t(language, i18n::keys::BATCH_OSC_OBJECT_REQUIRED).to_owned())?;
    if object.is_empty() {
        return Err(i18n::t(language, i18n::keys::BATCH_OSC_EMPTY).to_owned());
    }

    object
        .iter()
        .map(|(addr, value)| {
            crate::config::validate_osc_path_with_language(addr, language)?;
            let value = match value {
                Value::Bool(value) => OscType::Bool(*value),
                Value::Number(value) => {
                    if let Some(value) = value.as_i64() {
                        let value = i32::try_from(value).map_err(|_| {
                            i18n::tf(
                                language,
                                i18n::keys::BATCH_OSC_NUMBER_OUT_OF_RANGE,
                                &[("path", addr.clone())],
                            )
                        })?;
                        OscType::Int(value)
                    } else if let Some(value) = value.as_u64() {
                        let value = i32::try_from(value).map_err(|_| {
                            i18n::tf(
                                language,
                                i18n::keys::BATCH_OSC_NUMBER_OUT_OF_RANGE,
                                &[("path", addr.clone())],
                            )
                        })?;
                        OscType::Int(value)
                    } else {
                        let value = value.as_f64().ok_or_else(|| {
                            i18n::tf(
                                language,
                                i18n::keys::BATCH_OSC_NUMBER_OUT_OF_RANGE,
                                &[("path", addr.clone())],
                            )
                        })?;
                        if !value.is_finite() || value < f32::MIN as f64 || value > f32::MAX as f64
                        {
                            return Err(i18n::tf(
                                language,
                                i18n::keys::BATCH_OSC_NUMBER_OUT_OF_RANGE,
                                &[("path", addr.clone())],
                            ));
                        }
                        OscType::Float(value as f32)
                    }
                }
                _ => {
                    return Err(i18n::tf(
                        language,
                        i18n::keys::BATCH_OSC_UNSUPPORTED_VALUE,
                        &[("path", addr.clone())],
                    ));
                }
            };

            Ok(OscParameter {
                addr: addr.clone(),
                value,
            })
        })
        .collect()
}

pub async fn send_parameter_batch(
    host: String,
    port: u16,
    parameters: Vec<OscParameter>,
) -> anyhow::Result<(usize, SocketAddr)> {
    let target = format!("{host}:{port}");
    let target_addr = lookup_host(&target)
        .await?
        .next()
        .ok_or_else(|| anyhow::anyhow!("could not resolve {target}"))?;
    let socket = UdpSocket::bind("0.0.0.0:0").await?;
    let count = parameters.len();

    for parameter in parameters {
        let packet = OscPacket::Message(OscMessage {
            addr: parameter.addr,
            args: vec![parameter.value],
        });
        let bytes = encoder::encode(&packet)?;
        socket.send_to(&bytes, target_addr).await?;
    }

    Ok((count, target_addr))
}

pub async fn run_reporter(
    settings: Settings,
    latest_heart_rate: watch::Receiver<Option<HeartRateSnapshot>>,
    osc_debug_mode: watch::Receiver<bool>,
    chatbox_template: watch::Receiver<Option<Arc<ChatboxProgram>>>,
    events: mpsc::Sender<AppEvent>,
    cancel: CancellationToken,
) {
    if let Err(error) = run_reporter_inner(
        settings,
        latest_heart_rate,
        osc_debug_mode,
        chatbox_template,
        events.clone(),
        cancel,
    )
    .await
    {
        let message = error.to_string();
        send_event(
            &events,
            AppEvent::ReportStopped {
                reason: message.clone(),
                failed: true,
                recoverable: false,
            },
        )
        .await;
        let _ = events.try_send(AppEvent::Log(LogLevel::Error, message));
    }
}

async fn run_reporter_inner(
    settings: Settings,
    latest_heart_rate: watch::Receiver<Option<HeartRateSnapshot>>,
    osc_debug_mode: watch::Receiver<bool>,
    chatbox_template: watch::Receiver<Option<Arc<ChatboxProgram>>>,
    events: mpsc::Sender<AppEvent>,
    cancel: CancellationToken,
) -> anyhow::Result<()> {
    let target = format!("{}:{}", settings.osc_host, settings.osc_port);
    let target_addr = match resolve_target(&target, settings.language, &cancel).await? {
        ResolveOutcome::Resolved(addr) => addr,
        ResolveOutcome::Cancelled => {
            send_event(
                &events,
                AppEvent::ReportStopped {
                    reason: i18n::t(settings.language, i18n::keys::REPORT_USER_CANCELLED)
                        .to_owned(),
                    failed: false,
                    recoverable: false,
                },
            )
            .await;
            return Ok(());
        }
    };

    let socket = tokio::select! {
        _ = cancel.cancelled() => {
            send_event(&events, AppEvent::ReportStopped {
                reason: i18n::t(settings.language, i18n::keys::REPORT_USER_CANCELLED).to_owned(),
                failed: false,
                recoverable: false,
            }).await;
            return Ok(());
        }
        socket = UdpSocket::bind("0.0.0.0:0") => socket?,
    };
    send_event(&events, AppEvent::ReportStarted).await;
    let _ = events.try_send(AppEvent::Log(
        LogLevel::Info,
        i18n::tf(
            settings.language,
            i18n::keys::REPORT_STARTED,
            &[
                ("target", target_addr.to_string()),
                ("path", settings.osc_path.clone()),
                ("interval", settings.report_interval_secs.to_string()),
            ],
        ),
    ));

    let mut network_failures = 0u8;
    let mut stale_since: Option<Instant> = None;
    let mut tick = interval(Duration::from_secs(settings.report_interval_secs));
    tick.set_missed_tick_behavior(MissedTickBehavior::Skip);

    loop {
        tokio::select! {
            biased;
            _ = cancel.cancelled() => {
                send_event(&events, AppEvent::ReportStopped {
                    reason: i18n::t(settings.language, i18n::keys::REPORT_USER_CANCELLED).to_owned(),
                    failed: false,
                    recoverable: false,
                }).await;
                return Ok(());
            }
            _ = tick.tick() => {
                if *osc_debug_mode.borrow() {
                    stale_since = None;
                    continue;
                }

                let snapshot = latest_heart_rate.borrow().clone();
                let Some(snapshot) = snapshot else {
                    continue;
                };

                if !snapshot.is_fresh() {
                    let stale_started = *stale_since.get_or_insert_with(Instant::now);
                    let _ = events.try_send(AppEvent::Log(
                        LogLevel::Warn,
                        i18n::t(settings.language, i18n::keys::REPORT_WAITING_FRESH_HEART_RATE).to_owned(),
                    ));
                    if stale_started.elapsed() >= HEART_RATE_STOP_AFTER {
                        send_event(&events, AppEvent::ReportStopped {
                            reason: i18n::t(settings.language, i18n::keys::REPORT_STALE_HEART_RATE).to_owned(),
                            failed: true,
                            recoverable: true,
                        }).await;
                        return Ok(());
                    }
                    continue;
                }

                stale_since = None;
                let packet = OscPacket::Message(OscMessage {
                    addr: settings.osc_path.clone(),
                    args: vec![OscType::Int(i32::from(snapshot.bpm))],
                });
                let bytes = encoder::encode(&packet)?;

                match socket.send_to(&bytes, target_addr).await {
                    Ok(_) => {
                        network_failures = 0;
                        let _ = events.try_send(AppEvent::Log(
                            LogLevel::Info,
                            i18n::tf(
                                settings.language,
                                i18n::keys::REPORT_SUCCESS,
                                &[("bpm", snapshot.bpm.to_string())],
                            ),
                        ));
                    }
                    Err(error) => {
                        network_failures = network_failures.saturating_add(1);
                        let _ = events.try_send(AppEvent::ReportSendFailed {
                            error: error.to_string(),
                            failed_count: network_failures,
                        });
                        if network_failures >= MAX_NETWORK_FAILURES {
                            send_event(&events, AppEvent::ReportStopped {
                                reason: i18n::t(settings.language, i18n::keys::REPORT_FAILED_TOO_MANY).to_owned(),
                                failed: true,
                                recoverable: false,
                            }).await;
                            return Ok(());
                        }
                        continue;
                    }
                }

                let Some(bpm) = NonZeroU16::new(snapshot.bpm) else {
                    continue;
                };
                let Some(template) = chatbox_template.borrow().clone() else {
                    continue;
                };
                // The device may have disconnected or returned zero while the
                // avatar parameter was being sent.
                if *osc_debug_mode.borrow()
                    || !latest_heart_rate.borrow().as_ref().is_some_and(|latest| {
                        latest.bpm != 0 && latest.is_fresh()
                    })
                {
                    continue;
                }
                tokio::select! {
                    biased;
                    _ = cancel.cancelled() => continue,
                    result = template.render(bpm, snapshot) => {
                        let message = match result {
                            Ok(message) => message,
                            Err(error) => {
                                if matches!(template.as_ref(), ChatboxProgram::Code(_)) {
                                    send_event(&events, AppEvent::ChatboxCodeFailed {
                                        program: Arc::downgrade(&template),
                                        error: format!("{error:#}"),
                                    }).await;
                                } else {
                                    let _ = events.try_send(AppEvent::Log(
                                        LogLevel::Warn,
                                        i18n::tf(
                                            settings.language,
                                            i18n::keys::CHATBOX_SEND_FAILED,
                                            &[("error", error.to_string())],
                                        ),
                                    ));
                                }
                                continue;
                            }
                        };
                        if *osc_debug_mode.borrow()
                            || !latest_heart_rate.borrow().as_ref().is_some_and(|latest| latest.bpm != 0 && latest.is_fresh())
                            || !chatbox_template.borrow().as_ref().is_some_and(|current| Arc::ptr_eq(current, &template))
                        {
                            continue;
                        }
                        let result = tokio::select! {
                            biased;
                            _ = cancel.cancelled() => continue,
                            result = send_chatbox(&socket, target_addr, message) => result,
                        };
                        if let Err(error) = result {
                            let _ = events.try_send(AppEvent::Log(
                                LogLevel::Warn,
                                i18n::tf(
                                    settings.language,
                                    i18n::keys::CHATBOX_SEND_FAILED,
                                    &[("error", error.to_string())],
                                ),
                            ));
                        }
                    }
                }
            }
        }
    }
}

async fn send_chatbox(
    socket: &UdpSocket,
    target: SocketAddr,
    message: String,
) -> anyhow::Result<()> {
    let packet = OscPacket::Message(OscMessage {
        addr: CHATBOX_INPUT.into(),
        args: vec![
            OscType::String(message),
            OscType::Bool(true),
            OscType::Bool(false),
        ],
    });
    socket.send_to(&encoder::encode(&packet)?, target).await?;
    Ok(())
}

async fn send_event(events: &mpsc::Sender<AppEvent>, event: AppEvent) {
    match events.try_send(event) {
        Ok(()) => {}
        Err(mpsc::error::TrySendError::Full(event)) => {
            let _ = timeout(EVENT_SEND_TIMEOUT, events.send(event)).await;
        }
        Err(mpsc::error::TrySendError::Closed(_)) => {}
    }
}

enum ResolveOutcome {
    Resolved(SocketAddr),
    Cancelled,
}

async fn resolve_target(
    target: &str,
    language: crate::i18n::Language,
    cancel: &CancellationToken,
) -> anyhow::Result<ResolveOutcome> {
    tokio::select! {
        _ = cancel.cancelled() => Ok(ResolveOutcome::Cancelled),
        resolved = lookup_host(target) => {
            let addr = resolved?
                .next()
                .ok_or_else(|| {
                    anyhow::anyhow!(i18n::tf(
                        language,
                        i18n::keys::REPORT_RESOLVE_FAILED,
                        &[("target", target.to_owned())],
                    ))
                })?;
            Ok(ResolveOutcome::Resolved(addr))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::Language;

    #[tokio::test]
    async fn chat_tracks_reporting_and_skips_missing_or_zero_readings() {
        let receiver = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let settings = Settings {
            osc_port: receiver.local_addr().unwrap().port(),
            report_interval_secs: 1,
            ..Settings::default()
        };
        let avatar_path = settings.osc_path.clone();
        let cancel = CancellationToken::new();
        let (heart_rate, snapshot) = watch::channel(Some(HeartRateSnapshot::new(0)));
        let (_debug, debug_mode) = watch::channel(false);
        let template = ChatboxProgram::from_settings(&crate::chatbox::ChatboxSettings {
            enabled: true,
            template: "♡ {{bpm}} {{bpn}}".into(),
            ..Default::default()
        })
        .unwrap();
        let (chatbox, current_template) = watch::channel(Some(template));
        let (events, _event_rx) = mpsc::channel(32);
        let reporter = tokio::spawn(run_reporter(
            settings,
            snapshot,
            debug_mode,
            current_template,
            events,
            cancel.clone(),
        ));

        let zero_report = receive_message(&receiver).await;
        assert_eq!(zero_report.addr, avatar_path);
        assert_eq!(zero_report.args, [OscType::Int(0)]);
        assert_no_packet(&receiver, Duration::from_millis(100)).await;

        heart_rate.send_replace(Some(HeartRateSnapshot::new(82)));
        let avatar_report = receive_message(&receiver).await;
        assert_eq!(avatar_report.addr, avatar_path);
        assert_eq!(avatar_report.args, [OscType::Int(82)]);
        let chat_report = receive_message(&receiver).await;
        assert_eq!(chat_report.addr, CHATBOX_INPUT);
        assert_eq!(
            chat_report.args,
            [
                OscType::String("♡ 82 {{bpn}}".into()),
                OscType::Bool(true),
                OscType::Bool(false),
            ]
        );

        chatbox.send_replace(None);
        assert_eq!(receive_message(&receiver).await.addr, avatar_path);
        assert_no_packet(&receiver, Duration::from_millis(100)).await;

        chatbox.send_replace(ChatboxProgram::from_settings(
            &crate::chatbox::ChatboxSettings {
                enabled: true,
                code_mode: true,
                ..Default::default()
            },
        ));
        heart_rate.send_replace(None);
        assert_no_packet(&receiver, Duration::from_millis(1100)).await;

        let first = HeartRateSnapshot::new(89);
        let second = HeartRateSnapshot::with_previous(90, Some(&first));
        let latest = HeartRateSnapshot::with_previous(91, Some(&second));
        heart_rate.send_replace(Some(latest));
        assert_eq!(receive_message(&receiver).await.addr, avatar_path);
        let chat_report = receive_message(&receiver).await;
        assert_eq!(chat_report.addr, CHATBOX_INPUT);
        assert_eq!(chat_report.args[0], OscType::String("💕 91↑ 💕".into()));
        cancel.cancel();
        timeout(Duration::from_secs(1), reporter)
            .await
            .unwrap()
            .unwrap();
        assert_no_packet(&receiver, Duration::from_millis(1100)).await;
    }

    #[tokio::test]
    async fn bad_scripts_skip_chat_only_and_valid_long_chat_is_truncated() {
        let receiver = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let settings = Settings {
            osc_port: receiver.local_addr().unwrap().port(),
            report_interval_secs: 1,
            ..Settings::default()
        };
        let avatar_path = settings.osc_path.clone();
        let (heart_rate, snapshot) = watch::channel(Some(HeartRateSnapshot::new(81)));
        let (_debug, debug) = watch::channel(false);
        let program = |code: &str| {
            ChatboxProgram::from_settings(&crate::chatbox::ChatboxSettings {
                enabled: true,
                code_mode: true,
                code: code.to_owned(),
                ..Default::default()
            })
            .unwrap()
        };
        let thrown = program("function render() { throw new Error('chat failed'); }");
        let (chatbox, active) = watch::channel(Some(Arc::clone(&thrown)));
        let (events, mut event_rx) = mpsc::channel(32);
        let cancel = CancellationToken::new();
        let reporter = tokio::spawn(run_reporter(
            settings,
            snapshot,
            debug,
            active,
            events,
            cancel.clone(),
        ));

        let report = receive_message(&receiver).await;
        assert_eq!(report.addr, avatar_path);
        assert_eq!(report.args, [OscType::Int(81)]);
        let (failed, error) = next_chatbox_error(&mut event_rx).await;
        assert!(std::sync::Weak::ptr_eq(&failed, &Arc::downgrade(&thrown)));
        assert!(error.contains("Error: chat failed") && error.contains("at render"));
        assert_no_packet(&receiver, Duration::from_millis(50)).await;

        chatbox.send_replace(Some(program("function render() { return 12; }")));
        heart_rate.send_replace(Some(HeartRateSnapshot::new(82)));
        let report = receive_message(&receiver).await;
        assert_eq!(report.addr, avatar_path);
        assert_eq!(report.args, [OscType::Int(82)]);
        let (_, error) = next_chatbox_error(&mut event_rx).await;
        assert!(error.contains("must return a string"));
        assert_no_packet(&receiver, Duration::from_millis(50)).await;

        chatbox.send_replace(Some(program(
            "function render() { return '💓'.repeat(80); }",
        )));
        heart_rate.send_replace(Some(HeartRateSnapshot::new(83)));
        assert_eq!(receive_message(&receiver).await.addr, avatar_path);
        let chat = receive_message(&receiver).await;
        assert_eq!(chat.addr, CHATBOX_INPUT);
        assert_eq!(
            chat.args[0],
            OscType::String("💓".repeat(crate::chatbox::MAX_LENGTH / 2))
        );
        cancel.cancel();
        timeout(Duration::from_secs(1), reporter)
            .await
            .unwrap()
            .unwrap();
    }

    async fn next_chatbox_error(
        events: &mut mpsc::Receiver<AppEvent>,
    ) -> (std::sync::Weak<ChatboxProgram>, String) {
        timeout(Duration::from_secs(2), async {
            loop {
                if let AppEvent::ChatboxCodeFailed { program, error } = events.recv().await.unwrap()
                {
                    break (program, error);
                }
            }
        })
        .await
        .unwrap()
    }

    async fn receive_message(receiver: &UdpSocket) -> OscMessage {
        let mut bytes = [0; 1024];
        let length = timeout(Duration::from_secs(2), receiver.recv(&mut bytes))
            .await
            .unwrap()
            .unwrap();
        let (_, packet) = rosc::decoder::decode_udp(&bytes[..length]).unwrap();
        let OscPacket::Message(message) = packet else {
            panic!("expected an OSC message");
        };
        message
    }

    async fn assert_no_packet(receiver: &UdpSocket, duration: Duration) {
        let mut bytes = [0; 1024];
        assert!(timeout(duration, receiver.recv(&mut bytes)).await.is_err());
    }

    #[test]
    fn parses_vrchat_parameter_batch() {
        let parameters = parse_parameter_batch(
            r#"{
                "/avatar/parameters/LipSync_Enhanced": true,
                "/avatar/parameters/EyeLook_Smoothing": false,
                "/avatar/parameters/Mode": 2,
                "/avatar/parameters/Blend": 0.75
            }"#,
            Language::En,
        )
        .unwrap();

        assert_eq!(parameters.len(), 4);
        assert!(parameters.iter().any(|parameter| {
            parameter.addr == "/avatar/parameters/LipSync_Enhanced"
                && matches!(&parameter.value, OscType::Bool(true))
        }));
        assert!(parameters.iter().any(|parameter| {
            parameter.addr == "/avatar/parameters/Mode"
                && matches!(&parameter.value, OscType::Int(2))
        }));
        assert!(parameters.iter().any(|parameter| {
            parameter.addr == "/avatar/parameters/Blend"
                && matches!(&parameter.value, OscType::Float(value) if *value == 0.75)
        }));
    }

    #[test]
    fn rejects_non_scalar_parameter_values() {
        let error = parse_parameter_batch(r#"{"/avatar/parameters/Mode": [1, 2]}"#, Language::En)
            .unwrap_err();

        assert!(error.contains("boolean, 32-bit integer, or decimal"));
    }

    #[test]
    fn rejects_invalid_osc_paths() {
        let error =
            parse_parameter_batch(r#"{"avatar/parameters/Mode": 1}"#, Language::En).unwrap_err();

        assert_eq!(error, "OSC path must start with /.");
    }
}
