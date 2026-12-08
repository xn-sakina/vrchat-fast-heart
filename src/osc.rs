use std::net::SocketAddr;
use std::num::NonZeroU16;
use std::sync::Arc;
use std::time::{Duration, Instant};

use rosc::{encoder, OscMessage, OscPacket, OscType};
use serde_json::Value;
use tokio::net::{lookup_host, UdpSocket};
use tokio::sync::{mpsc, watch};
use tokio::task::JoinHandle;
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
const REPORT_SEND_TIMEOUT: Duration = Duration::from_millis(250);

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
    mut chatbox_program: watch::Receiver<Option<Arc<ChatboxProgram>>>,
    events: mpsc::Sender<AppEvent>,
    cancel: CancellationToken,
) {
    if let Err(error) = run_reporter_inner(
        settings,
        latest_heart_rate,
        osc_debug_mode,
        &mut chatbox_program,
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
    chatbox_program: &mut watch::Receiver<Option<Arc<ChatboxProgram>>>,
    events: mpsc::Sender<AppEvent>,
    cancel: CancellationToken,
) -> anyhow::Result<()> {
    crate::config::validate_report_interval_secs_with_language(
        settings.report_interval_secs,
        settings.language,
    )
    .map_err(anyhow::Error::msg)?;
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
    let mut pending: Option<ChatboxRun> = None;
    let mut program_open = true;

    loop {
        tokio::select! {
            biased;
            _ = cancel.cancelled() => {
                if let Some(run) = pending.as_mut() {
                    run.cancel.cancel();
                    let _ = (&mut run.task).await;
                }
                if let Some(program) = chatbox_program.borrow().clone() {
                    program.release_idle_vm();
                }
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
                    if let Some(run) = pending.as_ref() {
                        run.cancel.cancel();
                    }
                    continue;
                }

                let snapshot = latest_heart_rate.borrow().clone();
                let Some(snapshot) = snapshot else {
                    if let Some(run) = pending.as_ref() {
                        run.cancel.cancel();
                    }
                    continue;
                };

                if !snapshot.is_fresh() {
                    if let Some(run) = pending.as_ref() {
                        run.cancel.cancel();
                    }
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

                let result = tokio::select! {
                    biased;
                    _ = cancel.cancelled() => continue,
                    result = timeout(REPORT_SEND_TIMEOUT, socket.send_to(&bytes, target_addr)) => {
                        result.map_err(anyhow::Error::from).and_then(|result| result.map_err(anyhow::Error::from))
                    }
                };
                match result {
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
                    if let Some(run) = pending.as_ref() {
                        run.cancel.cancel();
                    }
                    continue;
                };
                if !program_open || pending.is_some() || !chatbox_is_ready(&osc_debug_mode, &latest_heart_rate) {
                    continue;
                }
                let Some(program) = chatbox_program.borrow_and_update().clone() else {
                    continue;
                };
                if matches!(program.as_ref(), ChatboxProgram::Code(script) if script.failure().is_some()) {
                    continue;
                }
                pending = Some(ChatboxRun::start(program, bpm, snapshot, settings.osc_path.clone(), &cancel));
            }
            changed = chatbox_program.changed(), if program_open => {
                program_open = changed.is_ok();
                if let Some(run) = pending.as_ref() {
                    run.cancel.cancel();
                }
            }
            outcome = ChatboxRun::finish(&mut pending) => {
                let Some(run) = pending.take() else {
                    continue;
                };
                if run.cancel.is_cancelled() || !is_current_program(chatbox_program, &run.program) {
                    continue;
                }
                let result = match outcome {
                    Ok(result) => result,
                    Err(error) => {
                        let error = anyhow::Error::from(error);
                        if let ChatboxProgram::Code(script) = run.program.as_ref() {
                            script.pause(format!("{error:#}"));
                        }
                        Err(error)
                    }
                };
                let messages = match result {
                    Ok(messages) => messages,
                    Err(error) => {
                        if matches!(run.program.as_ref(), ChatboxProgram::Template(_)) {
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
                for message in messages {
                    if cancel.is_cancelled() || !chatbox_is_ready(&osc_debug_mode, &latest_heart_rate) {
                        break;
                    }
                    let bytes = encoder::encode(&OscPacket::Message(message));
                    let result = {
                        // Hold the watch read lock only for the nonblocking send.
                        // Publication of a new program then fences off the old batch.
                        let current = chatbox_program.borrow();
                        if !current.as_ref().is_some_and(|current| Arc::ptr_eq(current, &run.program))
                            || cancel.is_cancelled()
                        {
                            break;
                        }
                        bytes.map_err(anyhow::Error::from).and_then(|bytes| {
                            socket.try_send_to(&bytes, target_addr).map_err(anyhow::Error::from)
                        })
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
                        break;
                    }
                }
            }
        }
    }
}

struct ChatboxRun {
    program: Arc<ChatboxProgram>,
    cancel: CancellationToken,
    task: JoinHandle<anyhow::Result<Vec<OscMessage>>>,
}

impl ChatboxRun {
    fn start(
        program: Arc<ChatboxProgram>,
        bpm: NonZeroU16,
        snapshot: HeartRateSnapshot,
        bpm_path: String,
        reporter: &CancellationToken,
    ) -> Self {
        let cancel = reporter.child_token();
        let worker = Arc::clone(&program);
        let worker_cancel = cancel.clone();
        let task = tokio::task::spawn_blocking(move || {
            worker.messages(bpm, snapshot, &bpm_path, worker_cancel)
        });
        Self {
            program,
            cancel,
            task,
        }
    }

    async fn finish(
        pending: &mut Option<Self>,
    ) -> Result<anyhow::Result<Vec<OscMessage>>, tokio::task::JoinError> {
        match pending {
            Some(run) => (&mut run.task).await,
            None => std::future::pending().await,
        }
    }
}

impl Drop for ChatboxRun {
    fn drop(&mut self) {
        self.cancel.cancel();
        self.task.abort();
    }
}

fn is_current_program(
    programs: &watch::Receiver<Option<Arc<ChatboxProgram>>>,
    run: &Arc<ChatboxProgram>,
) -> bool {
    programs
        .borrow()
        .as_ref()
        .is_some_and(|current| Arc::ptr_eq(current, run))
}

fn chatbox_is_ready(
    debug: &watch::Receiver<bool>,
    heart_rate: &watch::Receiver<Option<HeartRateSnapshot>>,
) -> bool {
    !*debug.borrow()
        && heart_rate
            .borrow()
            .as_ref()
            .is_some_and(|latest| latest.bpm != 0 && latest.is_fresh())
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
    use crate::chatbox::{ChatboxSettings, CHATBOX_INPUT};
    use crate::chatbox_script::Script;
    use crate::i18n::Language;

    fn program_from_settings(settings: ChatboxSettings) -> Arc<ChatboxProgram> {
        ChatboxProgram::from_settings(&settings, &Arc::new(Script::new(&settings.code))).unwrap()
    }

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
        let template = program_from_settings(ChatboxSettings {
            enabled: true,
            template: "♡ {{bpm}} {{bpn}}".into(),
            ..Default::default()
        });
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
        let chat_report = receive_extra_message(&receiver, &avatar_path).await;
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

        chatbox.send_replace(Some(program_from_settings(ChatboxSettings {
            enabled: true,
            code_mode: true,
            ..Default::default()
        })));
        heart_rate.send_replace(None);
        assert_no_packet(&receiver, Duration::from_millis(1100)).await;

        let first = HeartRateSnapshot::new(89);
        let second = HeartRateSnapshot::with_previous(90, Some(&first));
        let latest = HeartRateSnapshot::with_previous(91, Some(&second));
        heart_rate.send_replace(Some(latest));
        assert_eq!(receive_message(&receiver).await.addr, avatar_path);
        let chat_report = receive_extra_message(&receiver, &avatar_path).await;
        assert_eq!(chat_report.addr, CHATBOX_INPUT);
        assert_eq!(chat_report.args[0], OscType::String("💕 91↑ 💕".into()));
        cancel.cancel();
        timeout(Duration::from_secs(1), reporter)
            .await
            .unwrap()
            .unwrap();
        // A tick could have completed while the receiver was waking up.
        let mut queued = [0; 1024];
        while receiver.try_recv(&mut queued).is_ok() {}
        assert_no_packet(&receiver, Duration::from_millis(1100)).await;
    }

    #[tokio::test]
    async fn script_errors_discard_the_batch_and_pause_until_replaced() {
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
            program_from_settings(ChatboxSettings {
                enabled: true,
                code_mode: true,
                code: code.to_owned(),
                ..Default::default()
            })
        };
        let thrown = program(
            r#"
            function main(ctx) {
                ctx.send_osc({ path: "/queued", params: [1] });
                throw new Error('script failed');
            }
        "#,
        );
        let ChatboxProgram::Code(thrown_script) = thrown.as_ref() else {
            panic!("expected script");
        };
        let (chatbox, active) = watch::channel(Some(Arc::clone(&thrown)));
        let (events, _event_rx) = mpsc::channel(32);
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
        let error = wait_for_script_failure(thrown_script).await;
        assert!(error.contains("Error: script failed") && error.contains("at main"));

        // A new reporter subscription or save can still point at the same script.
        chatbox.send_replace(Some(Arc::new(ChatboxProgram::Code(Arc::clone(
            thrown_script,
        )))));
        heart_rate.send_replace(Some(HeartRateSnapshot::new(82)));
        receive_bpm(&receiver, &avatar_path, 82).await;

        let invalid = program(
            r#"
            function main(ctx) {
                ctx.send_osc({ path: "/queued", params: [] });
                ctx.send_osc({ path: "invalid", params: [] });
            }
        "#,
        );
        let ChatboxProgram::Code(invalid_script) = invalid.as_ref() else {
            panic!("expected script");
        };
        chatbox.send_replace(Some(Arc::clone(&invalid)));
        heart_rate.send_replace(Some(HeartRateSnapshot::new(83)));
        receive_bpm(&receiver, &avatar_path, 83).await;
        let error = wait_for_script_failure(invalid_script).await;
        assert!(error.contains("Invalid OSC message 2") && error.contains("must start with /"));

        chatbox.send_replace(Some(program(r#"
            function main(ctx) {
                ctx.send_osc({ path: "/chatbox/input", params: ['💓'.repeat(80), true, false] });
                ctx.send_osc({ path: "/avatar/parameters/Custom", params: [ctx.bpm, 0.75, "ok", false] });
            }
        "#)));
        heart_rate.send_replace(Some(HeartRateSnapshot::new(84)));
        receive_bpm(&receiver, &avatar_path, 84).await;
        let chat = receive_extra_message(&receiver, &avatar_path).await;
        assert_eq!(chat.addr, CHATBOX_INPUT);
        assert_eq!(
            chat.args[0],
            OscType::String("💓".repeat(crate::chatbox::MAX_LENGTH / 2))
        );
        let custom = receive_extra_message(&receiver, &avatar_path).await;
        assert_eq!(custom.addr, "/avatar/parameters/Custom");
        assert_eq!(
            custom.args,
            [
                OscType::Int(84),
                OscType::Float(0.75),
                OscType::String("ok".into()),
                OscType::Bool(false)
            ]
        );
        cancel.cancel();
        timeout(Duration::from_secs(1), reporter)
            .await
            .unwrap()
            .unwrap();
    }

    #[tokio::test]
    async fn rapid_replacement_and_disabling_release_old_programs_while_bpm_continues() {
        let receiver = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let settings = Settings {
            osc_port: receiver.local_addr().unwrap().port(),
            report_interval_secs: 1,
            ..Settings::default()
        };
        let bpm_path = settings.osc_path.clone();
        let (heart_rate, snapshot) = watch::channel(Some(HeartRateSnapshot::new(80)));
        let (_debug, debug) = watch::channel(false);
        let first = program_from_settings(ChatboxSettings {
            enabled: true,
            code_mode: true,
            code:
                "function main(ctx) { ctx.send_osc({path:'/discard',params:[1]}); while (true) {} }"
                    .into(),
            ..Default::default()
        });
        let mut retired = vec![Arc::downgrade(&first)];
        let (chatbox, active) = watch::channel(Some(first));
        let (events, _events) = mpsc::channel(32);
        let stop = CancellationToken::new();
        let reporter = tokio::spawn(run_reporter(
            settings,
            snapshot,
            debug,
            active,
            events,
            stop.clone(),
        ));
        receive_bpm(&receiver, &bpm_path, 80).await;

        let padding = "x".repeat(crate::chatbox::MAX_CODE_BYTES - 256);
        for index in 0..12 {
            let code = format!("// {index} {padding}\nfunction main() {{}}");
            let script = tokio::task::spawn_blocking(move || Script::validate(&code).unwrap())
                .await
                .unwrap();
            let program = Arc::new(ChatboxProgram::Code(Arc::new(script)));
            retired.push(Arc::downgrade(&program));
            chatbox.send_replace(Some(program));
            chatbox.send_replace(None);
        }
        heart_rate.send_replace(Some(HeartRateSnapshot::new(81)));
        receive_bpm(&receiver, &bpm_path, 81).await;
        let text_mode = program_from_settings(ChatboxSettings {
            enabled: true,
            template: "text {{bpm}}".into(),
            ..Default::default()
        });
        chatbox.send_replace(Some(text_mode));
        heart_rate.send_replace(Some(HeartRateSnapshot::new(82)));
        receive_bpm(&receiver, &bpm_path, 82).await;
        assert_eq!(
            receive_extra_message(&receiver, &bpm_path).await.args[0],
            OscType::String("text 82".into())
        );

        stop.cancel();
        timeout(Duration::from_secs(2), reporter)
            .await
            .unwrap()
            .unwrap();
        assert!(retired.iter().all(|program| program.upgrade().is_none()));
    }

    async fn wait_for_script_failure(script: &Script) -> &str {
        timeout(Duration::from_secs(2), async {
            loop {
                if let Some(error) = script.failure() {
                    break error;
                }
                tokio::time::sleep(Duration::from_millis(5)).await;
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

    async fn receive_bpm(receiver: &UdpSocket, path: &str, bpm: i32) {
        timeout(Duration::from_secs(2), async {
            loop {
                let message = receive_message(receiver).await;
                assert_eq!(message.addr, path, "unexpected script message: {message:?}");
                if message.args == [OscType::Int(bpm)] {
                    break;
                }
            }
        })
        .await
        .unwrap();
    }

    async fn receive_extra_message(receiver: &UdpSocket, bpm_path: &str) -> OscMessage {
        timeout(Duration::from_secs(4), async {
            loop {
                let message = receive_message(receiver).await;
                if message.addr != bpm_path {
                    return message;
                }
            }
        })
        .await
        .unwrap()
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
