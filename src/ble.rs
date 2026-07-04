use std::collections::HashMap;
use std::future::Future;
use std::time::Duration;

use anyhow::{anyhow, Context, Result};
use btleplug::api::{
    Central, CentralEvent, CentralState, Characteristic, Manager as _, Peripheral as _, ScanFilter,
};
use btleplug::platform::{Adapter, Manager, Peripheral};
use futures::StreamExt;
use serde::{Deserialize, Serialize};
use tokio::sync::{mpsc, watch};
use tokio::task::JoinHandle;
use tokio::time::{interval, sleep, timeout, MissedTickBehavior};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::app::{AppEvent, BluetoothState};
use crate::config::{self, Settings};
use crate::heart_rate::{parse_heart_rate_measurement, HeartRateSnapshot};
use crate::i18n::{self, Language};
use crate::log_buffer::LogLevel;

const HEART_RATE_SERVICE: Uuid = Uuid::from_u128(0x0000180d_0000_1000_8000_00805f9b34fb);
const HEART_RATE_MEASUREMENT: Uuid = Uuid::from_u128(0x00002a37_0000_1000_8000_00805f9b34fb);
const FIRST_HEART_RATE_TIMEOUT: Duration = Duration::from_secs(12);
const CONNECTION_ATTEMPT_TIMEOUT: Duration = Duration::from_secs(45);
const BLE_OPERATION_TIMEOUT: Duration = Duration::from_secs(8);
const BLE_CLEANUP_TIMEOUT: Duration = Duration::from_secs(2);
const BLE_SWITCH_STEP_TIMEOUT: Duration = Duration::from_millis(500);
const BLE_SHUTDOWN_STEP_TIMEOUT: Duration = Duration::from_millis(500);
const EVENT_SEND_TIMEOUT: Duration = Duration::from_millis(250);

#[derive(Debug, Clone)]
pub enum BleCommand {
    Connect(String),
    Disconnect,
    SetScanningEnabled(bool),
    SetLanguage(Language),
    Shutdown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiscoveredDevice {
    pub id: String,
    pub name: Option<String>,
    pub address: Option<String>,
    pub rssi: Option<i16>,
}

impl DiscoveredDevice {
    pub fn display_name(&self) -> String {
        self.display_name_with_language(Language::En)
    }

    pub fn display_name_with_language(&self, language: Language) -> String {
        self.name
            .clone()
            .filter(|name| !name.trim().is_empty())
            .unwrap_or_else(|| i18n::t(language, i18n::keys::COMMON_UNKNOWN_BLE_DEVICE).to_owned())
    }
}

#[derive(Debug, Clone)]
pub struct ConnectedDevice {
    pub id: String,
    pub name: Option<String>,
}

impl ConnectedDevice {
    pub fn display_name_with_language(&self, language: Language) -> String {
        self.name
            .clone()
            .filter(|name| !name.trim().is_empty())
            .unwrap_or_else(|| {
                if self.id.trim().is_empty() {
                    i18n::t(language, i18n::keys::COMMON_UNKNOWN_BLE_DEVICE).to_owned()
                } else {
                    self.id.clone()
                }
            })
    }
}

pub async fn run_ble_manager(
    events: mpsc::Sender<AppEvent>,
    mut commands: mpsc::Receiver<BleCommand>,
    heart_rate_tx: watch::Sender<Option<HeartRateSnapshot>>,
    settings: Settings,
    shutdown: CancellationToken,
) {
    let mut manager = BleManager::new(events, heart_rate_tx, settings);
    let (manager_tx, mut manager_rx) = mpsc::channel(32);
    let mut tick = interval(Duration::from_secs(3));
    tick.set_missed_tick_behavior(MissedTickBehavior::Skip);

    loop {
        tokio::select! {
            _ = shutdown.cancelled() => {
                manager.shutdown().await;
                return;
            }
            command = commands.recv() => {
                match command {
                    Some(BleCommand::Connect(device_id)) => {
                        manager
                            .start_connect_by_id(
                                device_id,
                                false,
                                manager_tx.clone(),
                                &shutdown,
                            )
                            .await;
                    }
                    Some(BleCommand::Disconnect) => {
                        manager.suppress_auto_connect(
                            i18n::keys::BLE_USER_DISCONNECT_SUPPRESS_AUTO,
                        );
                        manager.disconnect_current_key(i18n::keys::BLE_USER_DISCONNECT, false).await;
                    }
                    Some(BleCommand::SetScanningEnabled(enabled)) => manager.set_scanning_enabled(enabled).await,
                    Some(BleCommand::SetLanguage(language)) => manager.language = language,
                    Some(BleCommand::Shutdown) | None => {
                        manager.shutdown().await;
                        return;
                    }
                }
            }
            event = manager_rx.recv() => {
                if let Some(event) = event {
                    manager
                        .handle_manager_event(event, manager_tx.clone(), &shutdown)
                        .await;
                }
            }
            _ = tick.tick() => {
                manager.refresh(manager_tx.clone(), &shutdown).await;
            }
        }
    }
}

enum BleManagerEvent {
    AdapterState(CentralState),
    ConnectionResult(ConnectionResult),
    HeartRate {
        device_id: String,
        bpm: u16,
    },
    NotificationStopped {
        device_id: String,
        reason: String,
        peripheral: Peripheral,
    },
}

enum WaitOutcome<T> {
    Completed(T),
    TimedOut,
    Cancelled,
}

struct ConnectionResult {
    device_id: String,
    automatic: bool,
    peripheral: Peripheral,
    result: Result<ConnectionSuccess>,
}

struct ConnectionSuccess {
    device: ConnectedDevice,
    first_bpm: u16,
    listener_handle: JoinHandle<()>,
}

struct BleManager {
    events: mpsc::Sender<AppEvent>,
    heart_rate_tx: watch::Sender<Option<HeartRateSnapshot>>,
    settings: Settings,
    adapter: Option<Adapter>,
    adapter_state: Option<CentralState>,
    adapter_events_handle: Option<JoinHandle<()>>,
    peripherals: HashMap<String, Peripheral>,
    scanning_enabled: bool,
    connecting_id: Option<String>,
    connecting_peripheral: Option<Peripheral>,
    connected_id: Option<String>,
    connection_cancel: Option<CancellationToken>,
    connection_handle: Option<JoinHandle<()>>,
    listener_handle: Option<JoinHandle<()>>,
    tried_name_fallback: bool,
    auto_connect_suppressed: bool,
    language: Language,
}

impl BleManager {
    fn new(
        events: mpsc::Sender<AppEvent>,
        heart_rate_tx: watch::Sender<Option<HeartRateSnapshot>>,
        settings: Settings,
    ) -> Self {
        let language = settings.language;
        Self {
            events,
            heart_rate_tx,
            settings,
            adapter: None,
            adapter_state: None,
            adapter_events_handle: None,
            peripherals: HashMap::new(),
            scanning_enabled: true,
            connecting_id: None,
            connecting_peripheral: None,
            connected_id: None,
            connection_cancel: None,
            connection_handle: None,
            listener_handle: None,
            tried_name_fallback: false,
            auto_connect_suppressed: false,
            language,
        }
    }

    fn t<'a>(&self, key: &'a str) -> &'a str {
        i18n::t(self.language, key)
    }

    fn tf(&self, key: &str, values: &[(&str, String)]) -> String {
        i18n::tf(self.language, key, values)
    }

    async fn refresh(
        &mut self,
        manager_tx: mpsc::Sender<BleManagerEvent>,
        shutdown: &CancellationToken,
    ) {
        if !self.scanning_enabled || shutdown.is_cancelled() {
            return;
        }

        match self.ensure_adapter(manager_tx.clone(), shutdown).await {
            Ok(true) => {}
            Ok(false) => return,
            Err(error) => {
                send_app_event(
                    &self.events,
                    AppEvent::BluetoothStateChanged(BluetoothState::Error(error.to_string())),
                )
                .await;
                let _ = self.events.try_send(AppEvent::Log(
                    LogLevel::Error,
                    self.tf(
                        i18n::keys::BLE_DETECT_FAILED,
                        &[("error", error.to_string())],
                    ),
                ));
                return;
            }
        }

        if let Some(adapter) = self.adapter.clone() {
            match self.refresh_adapter_state(&adapter, shutdown).await {
                Ok(true) => {}
                Ok(false) => return,
                Err(error) => {
                    send_app_event(
                        &self.events,
                        AppEvent::BluetoothStateChanged(BluetoothState::Error(error.to_string())),
                    )
                    .await;
                    let _ = self.events.try_send(AppEvent::Log(
                        LogLevel::Error,
                        self.tf(
                            i18n::keys::BLE_STATE_DETECT_FAILED,
                            &[("error", error.to_string())],
                        ),
                    ));
                    self.drop_adapter().await;
                    self.disconnect_current_key(
                        i18n::keys::BLE_STATE_DETECT_FAILED_DISCONNECT,
                        true,
                    )
                    .await;
                    self.peripherals.clear();
                    self.heart_rate_tx.send_replace(None);
                    send_app_event(&self.events, AppEvent::DevicesUpdated(Vec::new())).await;
                    return;
                }
            }

            match wait_with_timeout_or_cancel(
                shutdown,
                BLE_OPERATION_TIMEOUT,
                adapter.start_scan(ScanFilter::default()),
            )
            .await
            {
                WaitOutcome::Completed(Ok(())) => {
                    send_app_event(
                        &self.events,
                        AppEvent::BluetoothStateChanged(BluetoothState::Scanning),
                    )
                    .await;
                }
                WaitOutcome::Completed(Err(error)) => {
                    let _ = self.events.try_send(AppEvent::Log(
                        LogLevel::Warn,
                        self.tf(
                            i18n::keys::BLE_UNAVAILABLE_SCAN_FAILED,
                            &[("error", error.to_string())],
                        ),
                    ));
                    self.handle_adapter_not_powered(
                        CentralState::PoweredOff,
                        i18n::keys::BLE_UNAVAILABLE_CANNOT_SCAN,
                        i18n::keys::BLE_UNAVAILABLE_DISCONNECTED,
                    )
                    .await;
                    return;
                }
                WaitOutcome::TimedOut => {
                    send_app_event(
                        &self.events,
                        AppEvent::BluetoothStateChanged(BluetoothState::Error(
                            self.t(i18n::keys::BLE_SCAN_TIMEOUT_STATE).to_owned(),
                        )),
                    )
                    .await;
                    let _ = self.events.try_send(AppEvent::Log(
                        LogLevel::Warn,
                        self.t(i18n::keys::BLE_SCAN_TIMEOUT_LOG).to_owned(),
                    ));
                    self.drop_adapter().await;
                    self.disconnect_current_key(i18n::keys::BLE_SCAN_TIMEOUT_DISCONNECT, true)
                        .await;
                    return;
                }
                WaitOutcome::Cancelled => return,
            }

            match self.collect_devices(&adapter, shutdown).await {
                Ok(Some(devices)) => {
                    send_app_event(&self.events, AppEvent::DevicesUpdated(devices.clone())).await;
                    self.try_auto_reconnect(&devices, manager_tx, shutdown)
                        .await;
                }
                Ok(None) => return,
                Err(error) => {
                    let _ = self.events.try_send(AppEvent::Log(
                        LogLevel::Warn,
                        self.tf(
                            i18n::keys::BLE_UNAVAILABLE_REFRESH_FAILED,
                            &[("error", error.to_string())],
                        ),
                    ));
                    self.handle_adapter_not_powered(
                        CentralState::PoweredOff,
                        i18n::keys::BLE_UNAVAILABLE_REFRESH,
                        i18n::keys::BLE_UNAVAILABLE_DISCONNECTED,
                    )
                    .await;
                }
            }
        }
    }

    async fn ensure_adapter(
        &mut self,
        manager_tx: mpsc::Sender<BleManagerEvent>,
        shutdown: &CancellationToken,
    ) -> Result<bool> {
        if self.adapter.is_some() {
            return Ok(true);
        }

        let manager = match wait_with_timeout_or_cancel(
            shutdown,
            BLE_OPERATION_TIMEOUT,
            Manager::new(),
        )
        .await
        {
            WaitOutcome::Completed(result) => {
                result.context(self.t(i18n::keys::BLE_MANAGER_INIT_FAILED))?
            }
            WaitOutcome::TimedOut => {
                return Err(anyhow!(self.t(i18n::keys::BLE_MANAGER_INIT_TIMEOUT)))
            }
            WaitOutcome::Cancelled => return Ok(false),
        };
        let adapters =
            match wait_with_timeout_or_cancel(shutdown, BLE_OPERATION_TIMEOUT, manager.adapters())
                .await
            {
                WaitOutcome::Completed(result) => {
                    result.context(self.t(i18n::keys::BLE_ADAPTER_READ_FAILED))?
                }
                WaitOutcome::TimedOut => {
                    return Err(anyhow!(self.t(i18n::keys::BLE_ADAPTER_READ_TIMEOUT)))
                }
                WaitOutcome::Cancelled => return Ok(false),
            };
        let Some(adapter) = adapters.into_iter().next() else {
            send_app_event(
                &self.events,
                AppEvent::BluetoothStateChanged(BluetoothState::Unavailable),
            )
            .await;
            return Err(anyhow!(self.t(i18n::keys::BLE_NO_ADAPTER)));
        };

        self.start_adapter_state_listener(&adapter, manager_tx, shutdown)
            .await?;
        self.adapter = Some(adapter);
        Ok(true)
    }

    async fn start_adapter_state_listener(
        &mut self,
        adapter: &Adapter,
        manager_tx: mpsc::Sender<BleManagerEvent>,
        shutdown: &CancellationToken,
    ) -> Result<()> {
        if let Some(handle) = self.adapter_events_handle.take() {
            handle.abort();
            let _ = handle.await;
        }

        let events =
            match wait_with_timeout_or_cancel(shutdown, BLE_OPERATION_TIMEOUT, adapter.events())
                .await
            {
                WaitOutcome::Completed(result) => {
                    result.context(self.t(i18n::keys::BLE_ADAPTER_LISTEN_FAILED))?
                }
                WaitOutcome::TimedOut => {
                    return Err(anyhow!(self.t(i18n::keys::BLE_ADAPTER_LISTEN_TIMEOUT)))
                }
                WaitOutcome::Cancelled => return Ok(()),
            };
        let mut events = events;
        let shutdown = shutdown.clone();
        let handle = tokio::spawn(async move {
            loop {
                tokio::select! {
                    _ = shutdown.cancelled() => return,
                    maybe_event = events.next() => {
                        let Some(event) = maybe_event else {
                            return;
                        };
                        if let CentralEvent::StateUpdate(state) = event {
                            send_manager_event(&manager_tx, BleManagerEvent::AdapterState(state)).await;
                        }
                    }
                }
            }
        });
        self.adapter_events_handle = Some(handle);
        Ok(())
    }

    async fn refresh_adapter_state(
        &mut self,
        adapter: &Adapter,
        shutdown: &CancellationToken,
    ) -> Result<bool> {
        let state = match wait_with_timeout_or_cancel(
            shutdown,
            BLE_OPERATION_TIMEOUT,
            adapter.adapter_state(),
        )
        .await
        {
            WaitOutcome::Completed(result) => {
                result.context(self.t(i18n::keys::BLE_ADAPTER_STATE_READ_FAILED))?
            }
            WaitOutcome::TimedOut => {
                return Err(anyhow!(self.t(i18n::keys::BLE_ADAPTER_STATE_READ_TIMEOUT)))
            }
            WaitOutcome::Cancelled => return Ok(false),
        };

        Ok(self.apply_adapter_state(state).await)
    }

    async fn apply_adapter_state(&mut self, state: CentralState) -> bool {
        match state {
            CentralState::PoweredOn => {
                let changed = self.adapter_state.as_ref() != Some(&state);
                self.adapter_state = Some(state.clone());
                if changed {
                    self.tried_name_fallback = false;
                    send_app_event(
                        &self.events,
                        AppEvent::BluetoothStateChanged(BluetoothState::PoweredOn),
                    )
                    .await;
                    let _ = self.events.try_send(AppEvent::Log(
                        LogLevel::Info,
                        self.t(i18n::keys::BLE_POWERED_ON).to_owned(),
                    ));
                }
                true
            }
            CentralState::PoweredOff => {
                self.handle_adapter_not_powered(
                    CentralState::PoweredOff,
                    i18n::keys::BLE_POWERED_OFF_SCAN_STOPPED,
                    i18n::keys::BLE_POWERED_OFF_DISCONNECTED,
                )
                .await;
                false
            }
            CentralState::Unknown => {
                self.handle_adapter_not_powered(
                    CentralState::Unknown,
                    i18n::keys::BLE_UNKNOWN_SCAN_PAUSED,
                    i18n::keys::BLE_UNKNOWN_CONNECT_PAUSED,
                )
                .await;
                false
            }
        }
    }

    async fn handle_adapter_not_powered(
        &mut self,
        state: CentralState,
        log_key: &str,
        disconnect_reason_key: &str,
    ) {
        let changed = self.adapter_state.as_ref() != Some(&state);
        self.adapter_state = Some(state.clone());

        let app_state = match state {
            CentralState::PoweredOff => BluetoothState::PoweredOff,
            CentralState::Unknown => BluetoothState::Unknown,
            CentralState::PoweredOn => BluetoothState::PoweredOn,
        };

        if changed {
            send_app_event(&self.events, AppEvent::BluetoothStateChanged(app_state)).await;
            let _ = self
                .events
                .try_send(AppEvent::Log(LogLevel::Warn, self.t(log_key).to_owned()));
        }

        if let Some(adapter) = &self.adapter {
            let _ = timeout(BLE_CLEANUP_TIMEOUT, adapter.stop_scan()).await;
        }
        self.disconnect_current_key(disconnect_reason_key, true)
            .await;
        self.peripherals.clear();
        self.heart_rate_tx.send_replace(None);
        send_app_event(&self.events, AppEvent::DevicesUpdated(Vec::new())).await;
    }

    async fn drop_adapter(&mut self) {
        if let Some(handle) = self.adapter_events_handle.take() {
            handle.abort();
            let _ = handle.await;
        }
        self.adapter = None;
        self.adapter_state = None;
    }

    async fn collect_devices(
        &mut self,
        adapter: &Adapter,
        shutdown: &CancellationToken,
    ) -> Result<Option<Vec<DiscoveredDevice>>> {
        let peripherals = match wait_with_timeout_or_cancel(
            shutdown,
            BLE_OPERATION_TIMEOUT,
            adapter.peripherals(),
        )
        .await
        {
            WaitOutcome::Completed(result) => result?,
            WaitOutcome::TimedOut => {
                return Err(anyhow!(self.t(i18n::keys::BLE_PERIPHERALS_READ_TIMEOUT)))
            }
            WaitOutcome::Cancelled => return Ok(None),
        };
        let mut devices = Vec::with_capacity(peripherals.len());
        self.peripherals.clear();

        for peripheral in peripherals {
            let id = peripheral_id(&peripheral);
            let properties = match wait_with_timeout_or_cancel(
                shutdown,
                Duration::from_secs(2),
                peripheral.properties(),
            )
            .await
            {
                WaitOutcome::Completed(result) => result.ok().flatten(),
                WaitOutcome::TimedOut => None,
                WaitOutcome::Cancelled => return Ok(None),
            };
            let Some(rssi) = properties.as_ref().and_then(|props| props.rssi) else {
                continue;
            };

            let device = DiscoveredDevice {
                id: id.clone(),
                name: properties
                    .as_ref()
                    .and_then(|props| props.local_name.clone()),
                address: properties.as_ref().map(|props| props.address.to_string()),
                rssi: Some(rssi),
            };
            self.peripherals.insert(id, peripheral);
            devices.push(device);
        }

        devices.sort_by(|a, b| {
            b.rssi
                .cmp(&a.rssi)
                .then_with(|| a.display_name().cmp(&b.display_name()))
        });
        Ok(Some(devices))
    }

    async fn try_auto_reconnect(
        &mut self,
        devices: &[DiscoveredDevice],
        manager_tx: mpsc::Sender<BleManagerEvent>,
        shutdown: &CancellationToken,
    ) {
        if self.connected_id.is_some() || self.connecting_id.is_some() {
            return;
        }

        if self.auto_connect_suppressed {
            return;
        }

        if let Some(last_id) = self.settings.last_device_id.clone() {
            if devices.iter().any(|device| device.id == last_id) {
                let _ = self.events.try_send(AppEvent::Log(
                    LogLevel::Info,
                    self.t(i18n::keys::BLE_AUTO_CONNECT_FOUND).to_owned(),
                ));
                self.start_connect_by_id(last_id, true, manager_tx, shutdown)
                    .await;
                return;
            }

            let _ = self.events.try_send(AppEvent::Log(
                LogLevel::Info,
                self.t(i18n::keys::BLE_AUTO_CONNECT_SEARCHING).to_owned(),
            ));
        }

        if self.tried_name_fallback {
            return;
        }

        if let Some(last_name) = self.settings.last_device_name.clone() {
            if let Some(device) = devices
                .iter()
                .find(|device| device.name.as_deref() == Some(last_name.as_str()))
            {
                self.tried_name_fallback = true;
                let _ = self.events.try_send(AppEvent::Log(
                    LogLevel::Warn,
                    self.tf(i18n::keys::BLE_NAME_FALLBACK, &[("name", last_name)]),
                ));
                self.start_connect_by_id(device.id.clone(), true, manager_tx, shutdown)
                    .await;
            }
        }
    }

    async fn set_scanning_enabled(&mut self, enabled: bool) {
        self.scanning_enabled = enabled;
        if !enabled {
            if let Some(adapter) = &self.adapter {
                let _ = timeout(BLE_OPERATION_TIMEOUT, adapter.stop_scan()).await;
            }
            let _ = self.events.try_send(AppEvent::Log(
                LogLevel::Info,
                self.t(i18n::keys::BLE_SCANNING_STOPPED).to_owned(),
            ));
        } else {
            let _ = self.events.try_send(AppEvent::Log(
                LogLevel::Info,
                self.t(i18n::keys::BLE_SCANNING_RESUMED).to_owned(),
            ));
        }
    }

    async fn start_connect_by_id(
        &mut self,
        device_id: String,
        automatic: bool,
        manager_tx: mpsc::Sender<BleManagerEvent>,
        shutdown: &CancellationToken,
    ) {
        if self.connected_id.as_deref() == Some(device_id.as_str()) {
            return;
        }
        if self.connecting_id.as_deref() == Some(device_id.as_str()) {
            return;
        }

        match self.ensure_adapter(manager_tx.clone(), shutdown).await {
            Ok(true) => {}
            Ok(false) => return,
            Err(error) => {
                send_app_event(
                    &self.events,
                    AppEvent::BluetoothStateChanged(BluetoothState::Error(error.to_string())),
                )
                .await;
                let _ = self.events.try_send(AppEvent::Log(
                    LogLevel::Error,
                    self.tf(
                        i18n::keys::BLE_DETECT_CONNECT_FAILED,
                        &[("error", error.to_string())],
                    ),
                ));
                return;
            }
        }

        if let Some(adapter) = self.adapter.clone() {
            match self.refresh_adapter_state(&adapter, shutdown).await {
                Ok(true) => {}
                Ok(false) => {
                    let _ = self.events.try_send(AppEvent::Log(
                        LogLevel::Warn,
                        self.t(i18n::keys::BLE_POWERED_OFF_CONNECT_CANCELLED)
                            .to_owned(),
                    ));
                    return;
                }
                Err(error) => {
                    send_app_event(
                        &self.events,
                        AppEvent::BluetoothStateChanged(BluetoothState::Error(error.to_string())),
                    )
                    .await;
                    let _ = self.events.try_send(AppEvent::Log(
                        LogLevel::Error,
                        self.tf(
                            i18n::keys::BLE_STATE_CONNECT_FAILED,
                            &[("error", error.to_string())],
                        ),
                    ));
                    self.drop_adapter().await;
                    self.disconnect_current_key(
                        i18n::keys::BLE_STATE_DETECT_FAILED_DISCONNECT,
                        true,
                    )
                    .await;
                    self.peripherals.clear();
                    self.heart_rate_tx.send_replace(None);
                    send_app_event(&self.events, AppEvent::DevicesUpdated(Vec::new())).await;
                    return;
                }
            }
        }

        let Some(peripheral) = self.peripherals.get(&device_id).cloned() else {
            let reason = self.tf(
                i18n::keys::BLE_DEVICE_NOT_IN_SCAN,
                &[("device_id", device_id.clone())],
            );
            let _ = self
                .events
                .try_send(AppEvent::Log(LogLevel::Warn, reason.clone()));
            send_app_event(
                &self.events,
                AppEvent::DeviceUnsupported { device_id, reason },
            )
            .await;
            return;
        };

        if self.connected_id.is_some() || self.connecting_id.is_some() {
            self.disconnect_current_for_switch_key(i18n::keys::BLE_SWITCHING_DEVICE)
                .await;
        }

        let connection_cancel = CancellationToken::new();
        self.connection_cancel = Some(connection_cancel.clone());
        self.connecting_id = Some(device_id.clone());
        self.connecting_peripheral = Some(peripheral.clone());
        self.heart_rate_tx.send_replace(None);
        send_app_event(&self.events, AppEvent::DeviceConnecting(device_id.clone())).await;
        let _ = self.events.try_send(AppEvent::Log(
            LogLevel::Info,
            self.tf(
                i18n::keys::BLE_CONNECTING_DEVICE,
                &[
                    (
                        "mode",
                        if automatic {
                            self.t(i18n::keys::BLE_AUTO_MODE).to_owned()
                        } else {
                            String::new()
                        },
                    ),
                    ("device_id", device_id.clone()),
                ],
            ),
        ));

        let language = self.language;
        let connection_handle = tokio::spawn(async move {
            let result = match timeout(
                CONNECTION_ATTEMPT_TIMEOUT,
                connect_and_subscribe(
                    peripheral.clone(),
                    device_id.clone(),
                    manager_tx.clone(),
                    connection_cancel.clone(),
                    language,
                ),
            )
            .await
            {
                Ok(result) => result,
                Err(_) => {
                    connection_cancel.cancel();
                    disconnect_with_timeout(peripheral.clone(), BLE_CLEANUP_TIMEOUT).await;
                    Err(anyhow!(i18n::t(
                        language,
                        i18n::keys::BLE_CONNECTION_TIMEOUT
                    )))
                }
            };
            send_manager_event(
                &manager_tx,
                BleManagerEvent::ConnectionResult(ConnectionResult {
                    device_id,
                    automatic,
                    peripheral,
                    result,
                }),
            )
            .await;
        });
        self.connection_handle = Some(connection_handle);
    }

    async fn handle_manager_event(
        &mut self,
        event: BleManagerEvent,
        manager_tx: mpsc::Sender<BleManagerEvent>,
        shutdown: &CancellationToken,
    ) {
        match event {
            BleManagerEvent::AdapterState(state) => {
                let powered_on = self.apply_adapter_state(state).await;
                if powered_on && self.scanning_enabled {
                    self.refresh(manager_tx, shutdown).await;
                }
            }
            BleManagerEvent::ConnectionResult(result) => {
                self.handle_connection_result(result).await;
            }
            BleManagerEvent::HeartRate { device_id, bpm } => {
                self.handle_heart_rate(device_id, bpm).await;
            }
            BleManagerEvent::NotificationStopped {
                device_id,
                reason,
                peripheral,
            } => {
                self.handle_notification_stopped(device_id, reason, peripheral)
                    .await;
            }
        }
    }

    async fn handle_connection_result(&mut self, connection: ConnectionResult) {
        if self.connecting_id.as_deref() != Some(connection.device_id.as_str()) {
            disconnect_with_timeout(connection.peripheral, BLE_CLEANUP_TIMEOUT).await;
            return;
        }

        self.connecting_id = None;
        self.connecting_peripheral = None;
        self.connection_handle = None;

        match connection.result {
            Ok(success) => {
                let connected = success.device;
                self.connected_id = Some(connected.id.clone());
                self.listener_handle = Some(success.listener_handle);
                if !connection.automatic {
                    self.auto_connect_suppressed = false;
                }
                self.heart_rate_tx
                    .send_replace(Some(HeartRateSnapshot::new(success.first_bpm)));
                if !connection.automatic
                    || self.settings.last_device_id.as_deref() == Some(connected.id.as_str())
                {
                    self.persist_last_device(&connected).await;
                }
                send_app_event(
                    &self.events,
                    AppEvent::HeartRateUpdated(HeartRateSnapshot::new(success.first_bpm)),
                )
                .await;
                send_app_event(&self.events, AppEvent::DeviceConnected(connected)).await;
            }
            Err(error) => {
                self.connection_cancel = None;
                self.heart_rate_tx.send_replace(None);
                let reason = error.to_string();
                disconnect_with_timeout(connection.peripheral, BLE_CLEANUP_TIMEOUT).await;
                if reason == self.t(i18n::keys::BLE_CONNECTION_CANCELLED) {
                    let _ = self.events.try_send(AppEvent::Log(
                        LogLevel::Info,
                        self.tf(
                            i18n::keys::BLE_CONNECTION_CANCELLED_DEVICE,
                            &[("device_id", connection.device_id.clone())],
                        ),
                    ));
                } else if reason == self.t(i18n::keys::BLE_CONNECTION_TIMEOUT) {
                    self.auto_connect_suppressed = true;
                    send_app_event(
                        &self.events,
                        AppEvent::DeviceDisconnected {
                            device_id: Some(connection.device_id),
                            reason,
                            recoverable: false,
                        },
                    )
                    .await;
                    let _ = self.events.try_send(AppEvent::Log(
                        LogLevel::Info,
                        self.t(i18n::keys::BLE_AUTO_CONNECT_SUPPRESSED).to_owned(),
                    ));
                } else {
                    self.auto_connect_suppressed = true;
                    send_app_event(
                        &self.events,
                        AppEvent::DeviceUnsupported {
                            device_id: connection.device_id,
                            reason,
                        },
                    )
                    .await;
                    let _ = self.events.try_send(AppEvent::Log(
                        LogLevel::Info,
                        self.t(i18n::keys::BLE_AUTO_CONNECT_SUPPRESSED).to_owned(),
                    ));
                }
            }
        }
    }

    fn suppress_auto_connect(&mut self, reason: &str) {
        if !self.auto_connect_suppressed {
            let _ = self
                .events
                .try_send(AppEvent::Log(LogLevel::Info, reason.to_owned()));
        }
        self.auto_connect_suppressed = true;
    }

    async fn handle_heart_rate(&mut self, device_id: String, bpm: u16) {
        if self.connected_id.as_deref() != Some(device_id.as_str()) {
            return;
        }

        self.heart_rate_tx
            .send_replace(Some(HeartRateSnapshot::new(bpm)));
        send_app_event(
            &self.events,
            AppEvent::HeartRateUpdated(HeartRateSnapshot::new(bpm)),
        )
        .await;
    }

    async fn handle_notification_stopped(
        &mut self,
        device_id: String,
        reason: String,
        peripheral: Peripheral,
    ) {
        if self.connected_id.as_deref() != Some(device_id.as_str()) {
            disconnect_with_timeout(peripheral, BLE_CLEANUP_TIMEOUT).await;
            return;
        }

        self.connected_id = None;
        self.connection_cancel = None;
        self.heart_rate_tx.send_replace(None);
        self.await_listener_exit(BLE_CLEANUP_TIMEOUT).await;
        disconnect_with_timeout(peripheral, BLE_CLEANUP_TIMEOUT).await;
        send_app_event(
            &self.events,
            AppEvent::DeviceDisconnected {
                device_id: Some(device_id),
                reason,
                recoverable: true,
            },
        )
        .await;
    }

    async fn persist_last_device(&mut self, connected: &ConnectedDevice) {
        let connected_id = connected.id.clone();
        let connected_name = connected.name.clone();
        self.settings.last_device_id = Some(connected_id.clone());
        self.settings.last_device_name = connected_name.clone();
        let fallback_settings = self.settings.clone();
        match tokio::task::spawn_blocking(move || {
            let mut settings = config::load_settings().unwrap_or(fallback_settings);
            settings.last_device_id = Some(connected_id);
            settings.last_device_name = connected_name;
            config::save_settings(&settings)
        })
        .await
        {
            Ok(Ok(())) => {
                send_app_event(
                    &self.events,
                    AppEvent::LastDeviceSaved {
                        device_id: connected.id.clone(),
                        device_name: connected.name.clone(),
                    },
                )
                .await;
                let _ = self.events.try_send(AppEvent::Log(
                    LogLevel::Info,
                    self.t(i18n::keys::BLE_LAST_DEVICE_SAVED).to_owned(),
                ));
            }
            Ok(Err(error)) => {
                let _ = self.events.try_send(AppEvent::Log(
                    LogLevel::Warn,
                    self.tf(
                        i18n::keys::BLE_LAST_DEVICE_SAVE_FAILED,
                        &[("error", error.to_string())],
                    ),
                ));
            }
            Err(error) => {
                let _ = self.events.try_send(AppEvent::Log(
                    LogLevel::Warn,
                    self.tf(
                        i18n::keys::BLE_LAST_DEVICE_SAVE_TASK_FAILED,
                        &[("error", error.to_string())],
                    ),
                ));
            }
        }
    }

    async fn disconnect_current_key(&mut self, reason_key: &str, recoverable: bool) {
        let reason = self.t(reason_key).to_owned();
        self.disconnect_current(&reason, recoverable).await;
    }

    async fn disconnect_current(&mut self, reason: &str, recoverable: bool) {
        self.disconnect_current_with_timeout(
            reason,
            recoverable,
            BLE_OPERATION_TIMEOUT,
            BLE_CLEANUP_TIMEOUT,
        )
        .await;
    }

    async fn disconnect_current_with_timeout(
        &mut self,
        reason: &str,
        recoverable: bool,
        peripheral_timeout: Duration,
        task_timeout: Duration,
    ) {
        let pending_id = self.cancel_pending_connection(reason, task_timeout).await;
        let disconnected_id = self.connected_id.take();
        if disconnected_id.is_some() {
            if let Some(cancel) = self.connection_cancel.take() {
                cancel.cancel();
            }
        }
        self.await_listener_exit(task_timeout).await;
        if disconnected_id.is_some() || pending_id.is_some() {
            self.heart_rate_tx.send_replace(None);
        }

        if let Some(id) = &disconnected_id {
            if let Some(peripheral) = self.peripherals.get(id) {
                let _ = timeout(peripheral_timeout, peripheral.disconnect()).await;
            }
        }

        let event_id = disconnected_id.or(pending_id);
        if event_id.is_some() {
            send_app_event(
                &self.events,
                AppEvent::DeviceDisconnected {
                    device_id: event_id,
                    reason: reason.to_owned(),
                    recoverable,
                },
            )
            .await;
        }
    }

    async fn disconnect_current_for_switch_key(&mut self, reason_key: &str) {
        let reason = self.t(reason_key).to_owned();
        let pending_id = self
            .cancel_pending_connection(&reason, BLE_SWITCH_STEP_TIMEOUT)
            .await;
        let disconnected_id = self.connected_id.take();
        if disconnected_id.is_some() {
            if let Some(cancel) = self.connection_cancel.take() {
                cancel.cancel();
            }
        }

        self.await_listener_exit(BLE_SWITCH_STEP_TIMEOUT).await;

        if disconnected_id.is_some() || pending_id.is_some() {
            self.heart_rate_tx.send_replace(None);
        }

        if let Some(id) = &disconnected_id {
            if let Some(peripheral) = self.peripherals.get(id) {
                let _ = timeout(BLE_SWITCH_STEP_TIMEOUT, peripheral.disconnect()).await;
            }
            let _ = self.events.try_send(AppEvent::Log(
                LogLevel::Info,
                self.tf(
                    i18n::keys::BLE_DISCONNECTED_CURRENT,
                    &[("reason", reason.clone()), ("device_id", id.clone())],
                ),
            ));
        }
    }

    async fn cancel_pending_connection(
        &mut self,
        reason: &str,
        duration: Duration,
    ) -> Option<String> {
        if let Some(cancel) = self.connection_cancel.take() {
            cancel.cancel();
        }

        if let Some(handle) = self.connection_handle.take() {
            await_task_exit(handle, duration).await;
        }

        let pending_id = self.connecting_id.take();
        if let Some(peripheral) = self.connecting_peripheral.take() {
            disconnect_with_timeout(peripheral, duration).await;
        }

        if let Some(id) = &pending_id {
            let _ = self.events.try_send(AppEvent::Log(
                LogLevel::Info,
                self.tf(
                    i18n::keys::BLE_CANCELLED_CONNECTION_ATTEMPT,
                    &[("reason", reason.to_owned()), ("device_id", id.clone())],
                ),
            ));
        }

        pending_id
    }

    async fn await_listener_exit(&mut self, duration: Duration) {
        if let Some(handle) = self.listener_handle.take() {
            await_task_exit(handle, duration).await;
        }
    }

    async fn shutdown(&mut self) {
        self.scanning_enabled = false;
        let reason = self.t(i18n::keys::BLE_APP_EXIT_DISCONNECTED).to_owned();
        self.disconnect_current_with_timeout(
            &reason,
            false,
            BLE_SHUTDOWN_STEP_TIMEOUT,
            BLE_SHUTDOWN_STEP_TIMEOUT,
        )
        .await;
        if let Some(adapter) = &self.adapter {
            let _ = timeout(BLE_SHUTDOWN_STEP_TIMEOUT, adapter.stop_scan()).await;
        }
        self.drop_adapter().await;
    }
}

async fn await_task_exit(mut handle: JoinHandle<()>, duration: Duration) {
    tokio::select! {
        _ = &mut handle => {}
        _ = sleep(duration) => {
            handle.abort();
            let _ = handle.await;
        }
    }
}

async fn disconnect_with_timeout(peripheral: Peripheral, duration: Duration) {
    let _ = timeout(duration, peripheral.disconnect()).await;
}

async fn send_app_event(events: &mpsc::Sender<AppEvent>, event: AppEvent) {
    match events.try_send(event) {
        Ok(()) => {}
        Err(mpsc::error::TrySendError::Full(event)) => {
            let _ = timeout(EVENT_SEND_TIMEOUT, events.send(event)).await;
        }
        Err(mpsc::error::TrySendError::Closed(_)) => {}
    }
}

async fn send_manager_event(events: &mpsc::Sender<BleManagerEvent>, event: BleManagerEvent) {
    match events.try_send(event) {
        Ok(()) => {}
        Err(mpsc::error::TrySendError::Full(event)) => {
            let _ = timeout(EVENT_SEND_TIMEOUT, events.send(event)).await;
        }
        Err(mpsc::error::TrySendError::Closed(_)) => {}
    }
}

async fn wait_with_timeout_or_cancel<T, F>(
    cancel: &CancellationToken,
    duration: Duration,
    future: F,
) -> WaitOutcome<T>
where
    F: Future<Output = T>,
{
    tokio::select! {
        _ = cancel.cancelled() => WaitOutcome::Cancelled,
        result = timeout(duration, future) => match result {
            Ok(output) => WaitOutcome::Completed(output),
            Err(_) => WaitOutcome::TimedOut,
        },
    }
}

async fn wait_or_cancel<T, F>(
    cancel: &CancellationToken,
    future: F,
    language: Language,
) -> Result<T>
where
    F: Future<Output = T>,
{
    tokio::select! {
        _ = cancel.cancelled() => Err(anyhow!(i18n::t(language, i18n::keys::BLE_CONNECTION_CANCELLED))),
        output = future => Ok(output),
    }
}

async fn connect_and_subscribe(
    peripheral: Peripheral,
    device_id: String,
    manager_tx: mpsc::Sender<BleManagerEvent>,
    cancel: CancellationToken,
    language: Language,
) -> Result<ConnectionSuccess> {
    if !wait_or_cancel(&cancel, peripheral.is_connected(), language)
        .await?
        .unwrap_or(false)
    {
        wait_or_cancel(&cancel, peripheral.connect(), language)
            .await?
            .context(i18n::t(language, i18n::keys::BLE_CONNECT_FAILED))?;
    }
    wait_or_cancel(&cancel, peripheral.discover_services(), language)
        .await?
        .context(i18n::t(language, i18n::keys::BLE_READ_SERVICES_FAILED))?;

    let services = peripheral.services();
    if !services
        .iter()
        .any(|service| service.uuid == HEART_RATE_SERVICE)
    {
        return Err(anyhow!(i18n::t(
            language,
            i18n::keys::BLE_UNSUPPORTED_SERVICE
        )));
    }

    let characteristic = peripheral
        .characteristics()
        .into_iter()
        .find(|ch| ch.uuid == HEART_RATE_MEASUREMENT)
        .ok_or_else(|| anyhow!(i18n::t(language, i18n::keys::BLE_MISSING_MEASUREMENT)))?;

    let mut notifications = wait_or_cancel(&cancel, peripheral.notifications(), language)
        .await?
        .context(i18n::t(language, i18n::keys::BLE_NOTIFICATIONS_FAILED))?;
    wait_or_cancel(&cancel, peripheral.subscribe(&characteristic), language)
        .await?
        .context(i18n::t(
            language,
            i18n::keys::BLE_MEASUREMENT_SUBSCRIBE_FAILED,
        ))?;

    let name = wait_or_cancel(&cancel, peripheral.properties(), language)
        .await?
        .ok()
        .flatten()
        .and_then(|props| props.local_name);

    let first = timeout(
        FIRST_HEART_RATE_TIMEOUT,
        next_heart_rate(&mut notifications, &characteristic, &cancel, language),
    )
    .await
    .map_err(|_| anyhow!(i18n::t(language, i18n::keys::BLE_FIRST_HEART_RATE_TIMEOUT)))??;

    if cancel.is_cancelled() {
        return Err(anyhow!(i18n::t(
            language,
            i18n::keys::BLE_CONNECTION_CANCELLED
        )));
    }

    let listener_peripheral = peripheral.clone();
    let listener_tx = manager_tx.clone();
    let listener_cancel = cancel.clone();
    let listener_device_id = device_id.clone();
    let listener_handle = tokio::spawn(async move {
        loop {
            tokio::select! {
                _ = listener_cancel.cancelled() => {
                    let _ = listener_peripheral.unsubscribe(&characteristic).await;
                    let _ = listener_peripheral.disconnect().await;
                    return;
                }
                value = next_heart_rate(&mut notifications, &characteristic, &listener_cancel, language) => {
                    match value {
                        Ok(bpm) => {
                            send_manager_event(&listener_tx, BleManagerEvent::HeartRate {
                                device_id: listener_device_id.clone(),
                                bpm,
                            }).await;
                        }
                        Err(error) => {
                            let reason = i18n::tf(
                                language,
                                i18n::keys::BLE_NOTIFICATION_STOPPED,
                                &[("error", error.to_string())],
                            );
                            send_manager_event(&listener_tx, BleManagerEvent::NotificationStopped {
                                device_id: listener_device_id.clone(),
                                reason,
                                peripheral: listener_peripheral.clone(),
                            }).await;
                            let _ = listener_peripheral.disconnect().await;
                            return;
                        }
                    }
                }
            }
        }
    });

    Ok(ConnectionSuccess {
        device: ConnectedDevice {
            id: device_id,
            name,
        },
        first_bpm: first,
        listener_handle,
    })
}

async fn next_heart_rate(
    notifications: &mut (impl futures::Stream<Item = btleplug::api::ValueNotification> + Unpin),
    characteristic: &Characteristic,
    cancel: &CancellationToken,
    language: Language,
) -> Result<u16> {
    loop {
        tokio::select! {
            _ = cancel.cancelled() => return Err(anyhow!(i18n::t(language, i18n::keys::BLE_CONNECTION_CANCELLED))),
            maybe_notification = notifications.next() => {
                let Some(notification) = maybe_notification else {
                    return Err(anyhow!(i18n::t(language, i18n::keys::BLE_NOTIFICATION_STREAM_ENDED)));
                };
                if notification.uuid != characteristic.uuid {
                    continue;
                }

                match parse_heart_rate_measurement(&notification.value) {
                    Ok(bpm) => return Ok(bpm),
                    Err(error) => {
                        tracing::warn!("invalid heart rate measurement: {error}");
                    }
                }
            }
        }
    }
}

fn peripheral_id(peripheral: &Peripheral) -> String {
    format!("{:?}", peripheral.id())
}
