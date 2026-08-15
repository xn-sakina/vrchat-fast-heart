use std::time::{Duration, Instant};

use reqwest::{Client, StatusCode};
use serde::{Deserialize, Serialize};
use tokio::sync::{mpsc, watch};
use tokio::time::{interval, sleep, timeout, MissedTickBehavior};
use tokio_util::sync::CancellationToken;

use crate::app::{AppEvent, HttpReceiverState};
use crate::heart_rate::HeartRateSnapshot;
use crate::i18n::Language;

pub const BASE_PORT: u16 = 49_670;
pub const PORT_COUNT: u16 = 5;
const ENDPOINT: &str = "/api/v1/heart-rate";
const PROTOCOL_VERSION: u8 = 1;
const SERVICE_IDENTITY: &str = "heart-rate-receiver";
const MAX_RESPONSE_BODY_BYTES: usize = 4 * 1024;
const REQUEST_TIMEOUT: Duration = Duration::from_millis(750);
const CONNECT_TIMEOUT: Duration = Duration::from_millis(300);
const REPORT_INTERVAL: Duration = Duration::from_secs(1);
const RETRY_BACKOFF: Duration = Duration::from_secs(2);
const WARNING_AFTER: Duration = Duration::from_secs(10);
const MAX_CONSECUTIVE_FAILURES: u8 = 3;
const EVENT_SEND_TIMEOUT: Duration = Duration::from_millis(250);

#[derive(Default)]
struct FailureTracker {
    consecutive: u8,
}

impl FailureTracker {
    fn record(&mut self, succeeded: bool) -> bool {
        if succeeded {
            self.consecutive = 0;
        } else {
            self.consecutive = self.consecutive.saturating_add(1);
        }
        self.consecutive >= MAX_CONSECUTIVE_FAILURES
    }
}

#[derive(Debug, Serialize)]
struct HeartRateRequest {
    protocol_version: u8,
    heart_rate: Option<u16>,
}

#[derive(Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct HeartRateResponse {
    service: String,
    protocol_version: u8,
    accepted: bool,
}

impl HeartRateResponse {
    fn is_expected(&self) -> bool {
        self.service == SERVICE_IDENTITY
            && self.protocol_version == PROTOCOL_VERSION
            && self.accepted
    }
}

pub async fn run(
    generation: u64,
    latest_heart_rate: watch::Receiver<Option<HeartRateSnapshot>>,
    events: mpsc::Sender<AppEvent>,
    language: Language,
    cancel: CancellationToken,
) {
    let client = match Client::builder()
        .connect_timeout(CONNECT_TIMEOUT)
        .timeout(REQUEST_TIMEOUT)
        .redirect(reqwest::redirect::Policy::none())
        .build()
    {
        Ok(client) => client,
        Err(error) => {
            send_event(
                &events,
                AppEvent::HttpReceiverStateChanged {
                    generation,
                    state: HttpReceiverState::Warning(error.to_string()),
                },
            )
            .await;
            return;
        }
    };

    let mut searching_since = Instant::now();
    let mut warning_sent = false;
    send_event(
        &events,
        AppEvent::HttpReceiverStateChanged {
            generation,
            state: HttpReceiverState::Searching,
        },
    )
    .await;

    loop {
        for port in BASE_PORT..BASE_PORT + PORT_COUNT {
            let heart_rate = current_heart_rate(&latest_heart_rate);
            let result = tokio::select! {
                _ = cancel.cancelled() => return,
                result = post_heart_rate(&client, port, heart_rate) => result,
            };

            if result.is_ok() {
                send_event(
                    &events,
                    AppEvent::HttpReceiverStateChanged {
                        generation,
                        state: HttpReceiverState::Connected(port),
                    },
                )
                .await;
                if report_connected(
                    &client,
                    port,
                    &latest_heart_rate,
                    &events,
                    &cancel,
                    generation,
                )
                .await
                {
                    return;
                }

                searching_since = Instant::now();
                warning_sent = false;
                send_event(
                    &events,
                    AppEvent::HttpReceiverStateChanged {
                        generation,
                        state: HttpReceiverState::Searching,
                    },
                )
                .await;
                break;
            }
        }

        if !warning_sent && searching_since.elapsed() >= WARNING_AFTER {
            warning_sent = true;
            send_event(
                &events,
                AppEvent::HttpReceiverStateChanged {
                    generation,
                    state: HttpReceiverState::Warning(
                        crate::i18n::t(language, crate::i18n::keys::HTTP_WAITING_WARNING)
                            .to_owned(),
                    ),
                },
            )
            .await;
        }

        tokio::select! {
            _ = cancel.cancelled() => return,
            _ = sleep(RETRY_BACKOFF) => {}
        }
    }
}

/// Returns true when cancellation was requested, false when the peer should be
/// rediscovered after repeated failures.
async fn report_connected(
    client: &Client,
    port: u16,
    latest_heart_rate: &watch::Receiver<Option<HeartRateSnapshot>>,
    events: &mpsc::Sender<AppEvent>,
    cancel: &CancellationToken,
    generation: u64,
) -> bool {
    let mut failures = FailureTracker::default();
    let mut tick = interval(REPORT_INTERVAL);
    tick.set_missed_tick_behavior(MissedTickBehavior::Skip);
    // Discovery already delivered the current value. Do not immediately send
    // it a second time when Tokio's first interval tick completes.
    tick.tick().await;

    loop {
        tokio::select! {
            _ = cancel.cancelled() => return true,
            _ = tick.tick() => {
                let result = tokio::select! {
                    _ = cancel.cancelled() => return true,
                    result = post_heart_rate(client, port, current_heart_rate(latest_heart_rate)) => result,
                };
                match result {
                    Ok(()) => {
                        let _ = failures.record(true);
                    }
                    Err(_) => {
                        let should_rediscover = failures.record(false);
                        send_event(events, AppEvent::HttpReceiverSendFailed {
                            generation,
                            port,
                            failed_count: failures.consecutive,
                        }).await;
                        if should_rediscover {
                            return false;
                        }
                    }
                }
            }
        }
    }
}

fn current_heart_rate(
    latest_heart_rate: &watch::Receiver<Option<HeartRateSnapshot>>,
) -> Option<u16> {
    latest_heart_rate
        .borrow()
        .as_ref()
        .filter(|snapshot| snapshot.is_fresh())
        .map(|snapshot| snapshot.bpm)
}

async fn post_heart_rate(
    client: &Client,
    port: u16,
    heart_rate: Option<u16>,
) -> anyhow::Result<()> {
    let url = format!("http://127.0.0.1:{port}{ENDPOINT}");
    timeout(REQUEST_TIMEOUT, async {
        let response = client
            .post(url)
            .json(&HeartRateRequest {
                protocol_version: PROTOCOL_VERSION,
                heart_rate,
            })
            .send()
            .await?;

        if response.status() != StatusCode::OK {
            anyhow::bail!("unexpected HTTP status {}", response.status());
        }

        if response
            .content_length()
            .is_some_and(|length| length > MAX_RESPONSE_BODY_BYTES as u64)
        {
            anyhow::bail!("heart-rate receiver response exceeds 4 KiB");
        }
        let body = response.bytes().await?;
        parse_success_response(&body)?;
        Ok(())
    })
    .await?
}

fn parse_success_response(body: &[u8]) -> anyhow::Result<HeartRateResponse> {
    if body.len() > MAX_RESPONSE_BODY_BYTES {
        anyhow::bail!("heart-rate receiver response exceeds 4 KiB");
    }
    let response: HeartRateResponse = serde_json::from_slice(body)?;
    if !response.is_expected() {
        anyhow::bail!("response does not match the local heart-rate HTTP protocol");
    }
    Ok(response)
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

#[cfg(test)]
mod tests {
    use super::{
        parse_success_response, FailureTracker, HeartRateRequest, HeartRateResponse, BASE_PORT,
        MAX_RESPONSE_BODY_BYTES, PORT_COUNT, SERVICE_IDENTITY,
    };

    #[test]
    fn discovery_range_is_exactly_five_ports() {
        assert_eq!(
            (BASE_PORT..BASE_PORT + PORT_COUNT).collect::<Vec<_>>(),
            vec![49670, 49671, 49672, 49673, 49674]
        );
    }

    #[test]
    fn accepts_only_the_expected_protocol_identity() {
        let expected = HeartRateResponse {
            service: SERVICE_IDENTITY.into(),
            protocol_version: 1,
            accepted: true,
        };
        assert!(expected.is_expected());
        assert!(!HeartRateResponse {
            accepted: false,
            ..expected
        }
        .is_expected());
    }

    #[test]
    fn rejects_unknown_response_fields() {
        let json =
            r#"{"service":"heart-rate-receiver","protocol_version":1,"accepted":true,"extra":1}"#;
        assert!(parse_success_response(json.as_bytes()).is_err());
    }

    #[test]
    fn rejects_oversized_response_before_json_parsing() {
        let oversized = vec![b' '; MAX_RESPONSE_BODY_BYTES + 1];
        assert!(parse_success_response(&oversized).is_err());
    }

    #[test]
    fn missing_ble_measurement_is_encoded_as_json_null() {
        let value = serde_json::to_value(HeartRateRequest {
            protocol_version: 1,
            heart_rate: None,
        })
        .unwrap();
        assert_eq!(
            value,
            serde_json::json!({"protocol_version": 1, "heart_rate": null})
        );
    }

    #[test]
    fn three_consecutive_failures_trigger_rediscovery() {
        let mut tracker = FailureTracker::default();
        assert!(!tracker.record(false));
        assert!(!tracker.record(false));
        assert!(tracker.record(false));
    }

    #[test]
    fn success_resets_the_disconnect_failure_counter() {
        let mut tracker = FailureTracker::default();
        tracker.record(false);
        tracker.record(false);
        assert!(!tracker.record(true));
        assert!(!tracker.record(false));
        assert!(!tracker.record(false));
        assert!(tracker.record(false));
    }
}
