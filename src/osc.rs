use std::net::SocketAddr;
use std::time::{Duration, Instant};

use rosc::{encoder, OscMessage, OscPacket, OscType};
use tokio::net::{lookup_host, UdpSocket};
use tokio::sync::{mpsc, watch};
use tokio::time::{interval, timeout, MissedTickBehavior};
use tokio_util::sync::CancellationToken;

use crate::app::AppEvent;
use crate::config::Settings;
use crate::heart_rate::{HeartRateSnapshot, HEART_RATE_STOP_AFTER};
use crate::i18n;
use crate::log_buffer::LogLevel;

const MAX_NETWORK_FAILURES: u8 = 10;
const EVENT_SEND_TIMEOUT: Duration = Duration::from_millis(250);

pub async fn run_reporter(
    settings: Settings,
    latest_heart_rate: watch::Receiver<Option<HeartRateSnapshot>>,
    events: mpsc::Sender<AppEvent>,
    cancel: CancellationToken,
) {
    if let Err(error) =
        run_reporter_inner(settings, latest_heart_rate, events.clone(), cancel).await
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
            _ = cancel.cancelled() => {
                send_event(&events, AppEvent::ReportStopped {
                    reason: i18n::t(settings.language, i18n::keys::REPORT_USER_CANCELLED).to_owned(),
                    failed: false,
                    recoverable: false,
                }).await;
                return Ok(());
            }
            _ = tick.tick() => {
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
                    }
                }
            }
        }
    }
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
