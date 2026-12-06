use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, img, px, relative, uniform_list, AnyElement, App, ClickEvent, Context, Div, Entity,
    Focusable as _, Hsla, ImageSource, InteractiveElement as _, IntoElement,
    ListHorizontalSizingBehavior, MouseButton, ParentElement as _, Pixels, Render, Resource,
    SharedString, StatefulInteractiveElement as _, Styled as _, Window, WindowControlArea,
};
use gpui_component::{
    button::{Button, ButtonGroup, ButtonVariants as _},
    h_flex,
    input::{InputState, TextInput},
    modal::Modal,
    scroll::Scrollbar,
    switch::Switch,
    tab::{Tab, TabBar},
    tooltip::Tooltip,
    v_flex, ActiveTheme as _, ContextModal as _, Disableable as _, IconName, Selectable as _,
    Sizable as _, Size, StyledExt as _,
};

use crate::app::{
    BatchOscFeedback, BluetoothState, ConfigState, DeviceState, FastHeartApp, HttpReceiverState,
    ReportState,
};
use crate::ble::BleCommand;
use crate::bpm_value::bpm_value;
use crate::config::REPORT_INTERVAL_OPTIONS_SECS;
use crate::heart_chart::{HeartRateChart, HeartRateChartColors};
use crate::i18n::{self, LANGUAGE_OPTIONS};
use crate::log_buffer::{LogEntry, LogLevel};

pub(crate) const PREFERRED_WINDOW_HEIGHT: Pixels = px(802.);

pub(crate) const OSC_EDITOR_FONT: &str = if cfg!(target_os = "windows") {
    "Consolas"
} else {
    "Menlo"
};
const OSC_MODAL_GAP: Pixels = px(8.);
const LOG_SCROLLBAR_WIDTH: Pixels = px(12.);

pub(crate) fn osc_editor(input: &Entity<InputState>) -> TextInput {
    TextInput::new(input).w_full().h_full().p(px(12.))
}

pub(crate) fn style_osc_modal(modal: Modal) -> Modal {
    modal.width(px(620.)).gap(OSC_MODAL_GAP)
}

pub(crate) fn osc_modal_description(text: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .text_sm()
        .text_color(cx.theme().muted_foreground)
        .mb(OSC_MODAL_GAP)
        .child(text.into())
}

impl FastHeartApp {
    fn render_top_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let title_left_padding = if cfg!(target_os = "windows") {
            px(12.)
        } else {
            px(88.)
        };

        div()
            .w_full()
            .h(px(52.))
            .flex_none()
            .bg(cx.theme().background)
            .border_b_1()
            .border_color(cx.theme().border)
            .when(!cfg!(target_os = "windows"), |this| {
                this.window_control_area(WindowControlArea::Drag)
            })
            .child(
                h_flex()
                    .size_full()
                    .items_center()
                    .pl(title_left_padding)
                    .when(!cfg!(target_os = "windows"), |this| this.pr_4())
                    .child(
                        h_flex()
                            .h_full()
                            .items_center()
                            .gap_2()
                            .flex_none()
                            .window_control_area(WindowControlArea::Drag)
                            .child(
                                img(ImageSource::Resource(Resource::Embedded(
                                    "app-icon.svg".into(),
                                )))
                                .size(px(26.))
                                .rounded_md()
                                .overflow_hidden()
                                .flex_none(),
                            )
                            .child(
                                div()
                                    .text_sm()
                                    .font_semibold()
                                    .line_height(relative(1.2))
                                    .text_color(cx.theme().foreground)
                                    .child(i18n::t(
                                        self.state.settings.language,
                                        i18n::keys::APP_TITLE,
                                    )),
                            ),
                    )
                    .child(
                        div()
                            .h_full()
                            .flex_1()
                            .window_control_area(WindowControlArea::Drag),
                    )
                    .child(
                        h_flex()
                            .items_center()
                            .h_full()
                            .gap_2()
                            .flex_none()
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap_2()
                                    .child(self.render_language_switcher(cx))
                                    .child(
                                        div()
                                            .h(px(24.))
                                            .px_2()
                                            .rounded_md()
                                            .flex()
                                            .items_center()
                                            .bg(cx.theme().muted_foreground.opacity(0.1))
                                            .text_xs()
                                            .font_semibold()
                                            .text_color(cx.theme().muted_foreground)
                                            .child(i18n::tf(
                                                self.lang(),
                                                i18n::keys::UI_VERSION,
                                                &[(
                                                    "version",
                                                    env!("CARGO_PKG_VERSION").to_owned(),
                                                )],
                                            )),
                                    ),
                            )
                            .when(cfg!(target_os = "windows"), |this| {
                                this.child(self.render_windows_window_controls(cx))
                            }),
                    ),
            )
    }

    #[cfg(target_os = "windows")]
    fn render_windows_window_controls(&self, cx: &mut Context<Self>) -> impl IntoElement {
        h_flex()
            .id("windows-window-controls")
            .h_full()
            .items_center()
            .flex_none()
            .child(windows_window_control(
                "window-minimize",
                "−",
                WindowControlArea::Min,
                false,
                cx,
            ))
            .child(windows_window_control(
                "window-close",
                "×",
                WindowControlArea::Close,
                true,
                cx,
            ))
    }

    #[cfg(not(target_os = "windows"))]
    fn render_windows_window_controls(&self, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
    }

    fn render_language_switcher(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let current = self.state.settings.language;
        let selected_index = LANGUAGE_OPTIONS
            .iter()
            .position(|language| *language == current)
            .unwrap_or(0);

        TabBar::new("language-select")
            .segmented()
            .with_size(Size::Small)
            .selected_index(selected_index)
            .with_menu(false)
            .text_size(px(11.))
            .font_semibold()
            .children(
                LANGUAGE_OPTIONS
                    .iter()
                    .map(|language| Tab::new(language.short_label()).min_w(px(38.))),
            )
            .on_click(cx.listener(|this, index: &usize, window, cx| {
                if let Some(language) = LANGUAGE_OPTIONS.get(*index).copied() {
                    this.set_language(language, window, cx);
                }
            }))
    }

    fn render_device_panel(&self, list_height: Pixels, cx: &mut Context<Self>) -> impl IntoElement {
        let can_change_device = !self.report_locks_ui()
            && !self.state.shutting_down
            && self.bluetooth_is_available()
            && !matches!(self.state.device, DeviceState::Disconnecting(_));

        // Disconnect is allowed only when truly connected (not already disconnecting).
        let can_disconnect =
            can_change_device && matches!(self.state.device, DeviceState::Connected(_));
        let is_disconnecting = matches!(self.state.device, DeviceState::Disconnecting(_));

        // The status row combines the colored status block (always present) with
        // an optional inline "断开 / 正在断开…" button. The row's height is
        // dictated by the status block (which is taller than the button), so
        // showing/hiding the button never changes the panel's layout.
        let status = self.render_device_status_block(cx);

        panel(cx)
            .h_full()
            .child(section_heading(
                i18n::t(self.lang(), i18n::keys::UI_DEVICE),
                cx,
            ))
            .child(
                h_flex()
                    .w_full()
                    .items_start()
                    .gap_3()
                    .child(div().flex_1().min_w(px(0.)).child(status))
                    .when(can_disconnect, |this| {
                        this.child(
                            Button::new("disconnect-device")
                                .cursor_pointer()
                                .label(i18n::t(self.lang(), i18n::keys::UI_DISCONNECT))
                                .primary()
                                .compact()
                                .min_w(px(72.))
                                .on_click(cx.listener(|this, _, _window, _cx| {
                                    this.send_ble_command_key(
                                        BleCommand::Disconnect,
                                        i18n::keys::UI_DISCONNECT,
                                    );
                                })),
                        )
                    })
                    .when(is_disconnecting, |this| {
                        this.child(
                            Button::new("disconnect-device")
                                .cursor_pointer()
                                .label(i18n::t(self.lang(), i18n::keys::UI_DISCONNECTING))
                                .primary()
                                .compact()
                                .min_w(px(96.))
                                .disabled(true),
                        )
                    }),
            )
            .child(
                div()
                    .pt_2()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child(i18n::t(self.lang(), i18n::keys::UI_DISCOVERED_DEVICES)),
            )
            .child(self.render_device_list(can_change_device, list_height, cx))
    }

    /// Renders the current device / bluetooth connection status with a colored
    /// indicator and an optional secondary detail line (device id, error, ...).
    fn render_device_status_block(&self, cx: &mut Context<Self>) -> AnyElement {
        let bluetooth = &self.state.bluetooth;
        let device = &self.state.device;

        if let BluetoothState::Error(error) = bluetooth {
            return status_block(
                i18n::t(self.lang(), i18n::keys::UI_BLUETOOTH_ERROR),
                cx.theme().red,
                Some(error.clone()),
                cx,
            );
        }

        if matches!(bluetooth, BluetoothState::Unknown) {
            return status_block(
                i18n::t(self.lang(), i18n::keys::UI_BLUETOOTH_UNKNOWN),
                cx.theme().yellow,
                Some(i18n::t(self.lang(), i18n::keys::UI_BLUETOOTH_UNKNOWN_DETAIL).to_owned()),
                cx,
            );
        }

        if matches!(
            bluetooth,
            BluetoothState::Unavailable | BluetoothState::PoweredOff
        ) {
            return status_block(
                i18n::t(self.lang(), i18n::keys::UI_BLUETOOTH_UNAVAILABLE),
                cx.theme().yellow,
                Some(i18n::t(self.lang(), i18n::keys::UI_BLUETOOTH_UNAVAILABLE_DETAIL).to_owned()),
                cx,
            );
        }

        match device {
            DeviceState::None => status_block(
                i18n::t(self.lang(), i18n::keys::UI_DEVICE_NONE),
                cx.theme().muted_foreground,
                Some(i18n::t(self.lang(), i18n::keys::UI_DEVICE_NONE_DETAIL).to_owned()),
                cx,
            ),
            DeviceState::Scanning => status_block(
                i18n::t(self.lang(), i18n::keys::UI_DEVICE_SCANNING),
                cx.theme().yellow,
                Some(i18n::t(self.lang(), i18n::keys::UI_DEVICE_SCANNING_DETAIL).to_owned()),
                cx,
            ),
            DeviceState::Connecting(id) => status_block(
                i18n::t(self.lang(), i18n::keys::UI_DEVICE_CONNECTING),
                cx.theme().yellow,
                Some(id.clone()),
                cx,
            ),
            DeviceState::Connected(device) => status_block(
                i18n::t(self.lang(), i18n::keys::UI_DEVICE_CONNECTED),
                cx.theme().green,
                Some(device.display_name_with_language(self.lang())),
                cx,
            ),
            DeviceState::Disconnecting(device) => status_block(
                i18n::t(self.lang(), i18n::keys::UI_DEVICE_DISCONNECTING),
                cx.theme().yellow,
                Some(device.display_name_with_language(self.lang())),
                cx,
            ),
            DeviceState::Unsupported(id, reason) => {
                status_block(reason.clone(), cx.theme().red, Some(id.clone()), cx)
            }
            DeviceState::Disconnected(Some(id)) => status_block(
                i18n::t(self.lang(), i18n::keys::UI_DEVICE_DISCONNECTED),
                cx.theme().yellow,
                Some(id.clone()),
                cx,
            ),
            DeviceState::Disconnected(None) => status_block(
                i18n::t(self.lang(), i18n::keys::UI_DEVICE_DISCONNECTED),
                cx.theme().yellow,
                None,
                cx,
            ),
        }
    }

    fn render_device_list(
        &self,
        can_change_device: bool,
        height: Pixels,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let lock_message = self.device_list_lock_message();

        let mut list = v_flex()
            .id("device-list-content")
            .w_full()
            .min_w(px(0.))
            .gap_2()
            .p_1()
            .pr_1();

        if !self.bluetooth_is_available() {
            list = list.child(text_block(
                i18n::t(self.lang(), i18n::keys::UI_BLUETOOTH_UNAVAILABLE_NO_SEARCH),
                cx.theme().red,
            ));
        } else if self.state.devices.is_empty() {
            list = list.child(text_block(
                i18n::t(self.lang(), i18n::keys::UI_NO_DEVICES),
                cx.theme().muted_foreground,
            ));
        }

        let hover_bg = cx.theme().secondary;
        let hover_border = cx.theme().ring;
        let row_text = cx.theme().foreground;
        let muted_text = cx.theme().muted_foreground;
        let list = list.children(self.state.devices.iter().map(|device| {
            let id = device.id.clone();
            let name = device.display_name_with_language(self.lang());
            let id_detail = format_device_id_value(&device.id);
            let signal = device.rssi;
            let signal_label = signal.and_then(|rssi| signal_strength_label(rssi, self.lang()));
            let signal_color = signal.map(|rssi| signal_strength_color(rssi, cx));
            let row_state = device_row_state(&device.id, &self.state.device);
            let row_bg = device_row_background(row_state, cx);
            let row_border = device_row_border(row_state, cx);
            let row_hover_bg = if matches!(row_state, DeviceRowState::Normal) {
                hover_bg
            } else {
                device_row_hover_background(row_state, cx)
            };
            let row_hover_border = if matches!(row_state, DeviceRowState::Normal) {
                hover_border
            } else {
                row_border
            };

            h_flex()
                .id(SharedString::from(format!("connect-{id}")))
                .w_full()
                .min_w(px(0.))
                .min_h(px(64.))
                .items_center()
                .overflow_hidden()
                .p_2()
                .gap_2()
                .bg(row_bg)
                .border_1()
                .border_color(row_border)
                .rounded_md()
                .child(
                    v_flex()
                        .flex_1()
                        .min_w(px(0.))
                        .gap_1()
                        .child(device_name_text(name, row_text).text_sm().font_semibold())
                        .child(device_id_text(id_detail, muted_text)),
                )
                .when_some(signal_label.zip(signal_color), |this, (label, color)| {
                    this.child(
                        div()
                            .flex_none()
                            .px_2()
                            .py_1()
                            .rounded_md()
                            .bg(color.opacity(0.14))
                            .text_xs()
                            .font_semibold()
                            .text_color(color)
                            .child(label.to_owned()),
                    )
                })
                .when(can_change_device, |this| {
                    this.cursor_pointer()
                        .hover(move |st| st.bg(row_hover_bg).border_color(row_hover_border))
                        .on_click(cx.listener(move |this, _: &ClickEvent, _window, _cx| {
                            this.send_ble_command_key(
                                BleCommand::Connect(id.clone()),
                                i18n::keys::UI_DEVICE_CONNECTING,
                            );
                        }))
                })
                .when(!can_change_device, |this| this.opacity(0.6))
        }));

        div()
            .relative()
            .h(height)
            .flex_grow()
            .overflow_hidden()
            .border_1()
            .border_color(cx.theme().border)
            .bg(cx.theme().muted.opacity(0.5))
            .rounded_md()
            .child(
                div()
                    .id("device-list-scroll")
                    .size_full()
                    .scrollbar_width(px(12.))
                    .on_scroll_wheel(|_event, _window, cx| cx.stop_propagation())
                    .when(can_change_device, |this| {
                        this.track_scroll(&self.device_scroll_handle)
                            .overflow_y_scroll()
                    })
                    .when(!can_change_device, |this| this.overflow_hidden())
                    .child(list),
            )
            .when(can_change_device, |this| {
                this.child(
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .right_0()
                        .bottom_0()
                        .child(Scrollbar::vertical(
                            &self.device_scrollbar_state,
                            &self.device_scroll_handle,
                        )),
                )
            })
            .when_some(lock_message, |this, message| {
                this.child(
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .right_0()
                        .bottom_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .bg(cx.theme().background.opacity(0.78))
                        .on_scroll_wheel(|_event, _window, cx| cx.stop_propagation())
                        .child(
                            div()
                                .px_4()
                                .py_2()
                                .text_sm()
                                .text_color(cx.theme().yellow)
                                .child(message),
                        ),
                )
            })
    }

    fn device_list_lock_message(&self) -> Option<&'static str> {
        if self.state.shutting_down {
            return Some(i18n::t(self.lang(), i18n::keys::UI_LOCK_EXITING));
        }

        if matches!(self.state.device, DeviceState::Disconnecting(_)) {
            return Some(i18n::t(self.lang(), i18n::keys::UI_LOCK_DISCONNECTING));
        }

        if self.report_locks_ui() {
            return Some(i18n::t(self.lang(), i18n::keys::UI_LOCK_REPORTING));
        }

        None
    }

    fn render_heart_panel(
        &self,
        chart_height: Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let is_fresh = self
            .state
            .latest_heart_rate
            .as_ref()
            .is_some_and(|s| s.is_fresh())
            && matches!(self.state.device, DeviceState::Connected(_));

        let (text, color) = match &self.state.latest_heart_rate {
            Some(snapshot) if is_fresh => (snapshot.bpm.to_string(), cx.theme().red),
            Some(snapshot) => (snapshot.bpm.to_string(), cx.theme().muted_foreground),
            None => ("--".to_owned(), cx.theme().muted_foreground),
        };

        let report_cancellable = matches!(
            self.state.report,
            ReportState::Starting | ReportState::Reporting
        );
        let report_button_enabled = report_cancellable || self.can_start_report();

        let (report_label_text, report_color) =
            report_status_label_with_color(&self.state.report, self.lang(), cx);
        let report_message = report_message(&self.state.report);

        panel(cx)
            .h_full()
            .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .justify_between()
                    .child(section_heading(
                        i18n::t(self.lang(), i18n::keys::UI_HEART_RATE),
                        cx,
                    ))
                    .child(
                        h_flex()
                            .gap_2()
                            .child(status_tag(report_label_text, report_color)),
                    ),
            )
            .child(
                v_flex()
                    .w_full()
                    .flex_1()
                    .min_h(px(128.))
                    .items_center()
                    .justify_center()
                    .py_2()
                    .gap_3()
                    .child(
                        v_flex()
                            .items_center()
                            .gap_2()
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap_2()
                                    .child(bpm_value(text, color, window, cx))
                                    .child(
                                        div()
                                            .text_sm()
                                            .font_semibold()
                                            .line_height(relative(1.0))
                                            .text_color(if is_fresh {
                                                cx.theme().red
                                            } else {
                                                cx.theme().muted_foreground
                                            })
                                            .child(i18n::t(self.lang(), i18n::keys::UI_BPM)),
                                    ),
                            )
                            .child(
                                div()
                                    .h(px(18.))
                                    .text_xs()
                                    .line_height(relative(1.2))
                                    .text_color(if report_message.is_some() {
                                        cx.theme().red
                                    } else {
                                        cx.theme().transparent
                                    })
                                    .child(report_message.unwrap_or_default()),
                            ),
                    )
                    .child(
                        h_flex().w_full().justify_center().gap_2().child(
                            Button::new("report-toggle")
                                .cursor_pointer()
                                .label(self.report_button_label())
                                .primary()
                                .disabled(!report_button_enabled)
                                .on_click(cx.listener(move |this, _, _window, _cx| {
                                    if report_cancellable {
                                        this.stop_report_if_running_key(
                                            i18n::keys::REPORT_USER_CANCELLED,
                                        );
                                    } else {
                                        this.start_report();
                                    }
                                })),
                        ),
                    ),
            )
            .child(self.render_heart_rate_graph(chart_height, cx))
    }

    fn render_heart_rate_graph(&self, height: Pixels, cx: &mut Context<Self>) -> impl IntoElement {
        let chart = HeartRateChart::new(
            self.state.heart_rate_history.iter().cloned().collect(),
            HeartRateChartColors {
                line: cx.theme().red,
                muted: cx.theme().muted_foreground,
            },
            self.lang(),
        );
        let app_integration_action_hint = i18n::t(
            self.lang(),
            if self.state.settings.http_receiver_enabled {
                i18n::keys::UI_APP_INTEGRATION_DISABLE_HINT
            } else {
                i18n::keys::UI_APP_INTEGRATION_ENABLE_HINT
            },
        );
        let (app_integration_status_color, app_integration_status_hint) =
            match &self.state.http_receiver {
                HttpReceiverState::Disabled => (
                    cx.theme().muted_foreground,
                    i18n::t(self.lang(), i18n::keys::UI_APP_INTEGRATION_STATUS_DISABLED).to_owned(),
                ),
                HttpReceiverState::Searching => (
                    cx.theme().yellow,
                    i18n::t(self.lang(), i18n::keys::UI_APP_INTEGRATION_STATUS_SEARCHING)
                        .to_owned(),
                ),
                HttpReceiverState::Connected(port) => (
                    cx.theme().green,
                    i18n::tf(
                        self.lang(),
                        i18n::keys::UI_APP_INTEGRATION_STATUS_CONNECTED,
                        &[("port", port.to_string())],
                    ),
                ),
                HttpReceiverState::Warning(message) => (cx.theme().yellow, message.clone()),
            };

        v_flex()
            .w_full()
            .gap_2()
            .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_xs()
                            .font_semibold()
                            .text_color(cx.theme().foreground)
                            .child(i18n::t(self.lang(), i18n::keys::UI_RECENT_HEART_RATE)),
                    )
                    .child(
                        h_flex().items_center().child(
                            h_flex()
                                .items_center()
                                .gap_1()
                                .child(
                                    Switch::new("http-receiver-enabled-toggle")
                                        .small()
                                        .checked(self.state.settings.http_receiver_enabled)
                                        .label(i18n::t(self.lang(), i18n::keys::UI_APP_INTEGRATION))
                                        .disabled(self.state.shutting_down)
                                        .tooltip(app_integration_action_hint)
                                        .on_click(cx.listener(
                                            |this, _checked: &bool, _window, _cx| {
                                                this.toggle_http_receiver_enabled();
                                            },
                                        )),
                                )
                                .child(
                                    div()
                                        .id("http-receiver-status-dot")
                                        .size(px(16.))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .flex_none()
                                        .tooltip(move |window, cx| {
                                            Tooltip::new(app_integration_status_hint.clone())
                                                .build(window, cx)
                                        })
                                        .child(
                                            div()
                                                .size(px(7.))
                                                .rounded_full()
                                                .bg(app_integration_status_color),
                                        ),
                                ),
                        ),
                    ),
            )
            .child(
                div()
                    .w_full()
                    .h(height)
                    .overflow_hidden()
                    .rounded_lg()
                    .bg(cx.theme().muted.opacity(0.5))
                    .child(chart),
            )
    }

    fn render_config_panel(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let config_editable = !self.report_locks_ui() && !self.state.shutting_down;
        let (config_label, config_color) =
            config_status_label_with_color(&self.state.config, self.lang(), cx);
        let config_message = config_error(&self.state.config).or_else(|| {
            self.report_locks_ui()
                .then(|| i18n::t(self.lang(), i18n::keys::UI_REPORTING_LOCKS_CONFIG).to_owned())
        });

        let body = v_flex()
            .w_full()
            .flex_1()
            .justify_center()
            .pt_1()
            .gap_3()
            .child(config_row(
                i18n::t(self.lang(), i18n::keys::UI_CONFIG_HOST),
                config_text_input(
                    &self.host_input,
                    self.state.draft_settings.osc_host.clone(),
                    config_editable,
                    cx,
                ),
                cx,
            ))
            .child(config_row(
                i18n::t(self.lang(), i18n::keys::UI_CONFIG_PORT),
                config_text_input(
                    &self.port_input,
                    self.state.draft_settings.osc_port.clone(),
                    config_editable,
                    cx,
                ),
                cx,
            ))
            .child(config_row(
                i18n::t(self.lang(), i18n::keys::UI_CONFIG_PATH),
                config_text_input(
                    &self.path_input,
                    self.state.draft_settings.osc_path.clone(),
                    config_editable,
                    cx,
                ),
                cx,
            ))
            .child(config_row(
                i18n::t(self.lang(), i18n::keys::UI_REPORT_INTERVAL),
                self.render_interval_picker(config_editable, cx),
                cx,
            ))
            .child(
                h_flex()
                    .items_center()
                    .gap_2()
                    .pt_2()
                    .child(
                        Button::new("save-config")
                            .cursor_pointer()
                            .label(i18n::t(self.lang(), i18n::keys::UI_SAVE_CONFIG))
                            .primary()
                            .disabled(
                                !config_editable
                                    || !matches!(self.state.config, ConfigState::Dirty),
                            )
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.save_config(window, cx);
                            })),
                    )
                    .child(
                        Button::new("cancel-config")
                            .cursor_pointer()
                            .label(i18n::t(self.lang(), i18n::keys::UI_CANCEL_CHANGES))
                            .disabled(
                                !config_editable
                                    || matches!(
                                        self.state.config,
                                        ConfigState::Clean | ConfigState::Saving
                                    ),
                            )
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.cancel_config_changes(window, cx);
                            })),
                    ),
            );

        panel(cx)
            .h_full()
            .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .child(section_heading(
                        i18n::t(self.lang(), i18n::keys::UI_OSC_CONFIG),
                        cx,
                    ))
                    .child(
                        h_flex()
                            .flex_1()
                            .min_w(px(0.))
                            .items_center()
                            .justify_end()
                            .gap_2()
                            .when_some(config_message, |this, message| {
                                this.child(config_inline_message(message, &self.state.config, cx))
                            })
                            .child(self.render_chatbox_button(cx))
                            .child(
                                Button::new("batch-osc-parameters")
                                    .small()
                                    .ghost()
                                    .icon(IconName::SquareTerminal)
                                    .tooltip(i18n::t(self.lang(), i18n::keys::UI_BATCH_OSC_HINT))
                                    .disabled(self.state.shutting_down)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.open_batch_osc_modal(window, cx);
                                    })),
                            )
                            .child(status_tag(config_label, config_color)),
                    ),
            )
            .child(body)
    }

    fn open_batch_osc_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.enter_osc_debug_mode();
        self.batch_osc_feedback = None;
        let view = cx.entity().clone();
        let input = self.batch_osc_input.clone();

        window.open_modal(cx, move |modal, _, cx| {
            let (language, feedback, target, sending) = {
                let app = view.read(cx);
                (
                    app.lang(),
                    app.batch_osc_feedback.clone(),
                    format!(
                        "{}:{}",
                        app.state.settings.osc_host, app.state.settings.osc_port
                    ),
                    app.batch_osc_sending,
                )
            };
            let feedback = feedback.map(|feedback| match feedback {
                BatchOscFeedback::Sending => (
                    i18n::t(language, i18n::keys::UI_BATCH_OSC_SENDING).to_owned(),
                    cx.theme().yellow,
                ),
                BatchOscFeedback::Success(count) => (
                    i18n::tf(
                        language,
                        i18n::keys::UI_BATCH_OSC_SUCCESS,
                        &[("count", count.to_string())],
                    ),
                    cx.theme().green,
                ),
                BatchOscFeedback::Error(error) => (error, cx.theme().red),
            });
            let footer_view = view.clone();
            let footer_input = input.clone();
            let close_view = view.clone();
            let modal_close_view = view.clone();
            style_osc_modal(modal)
                .title(i18n::t(language, i18n::keys::UI_BATCH_OSC_TITLE))
                .h(px(520.))
                .child(
                    v_flex()
                        // Modal's scroll container wraps its content in an auto-height div,
                        // so a percentage height alone collapses to the content height.
                        // Give this fixed-height modal a definite body height, then let the
                        // editor consume the remaining space below the description.
                        .h(px(388.))
                        .w_full()
                        .gap_3()
                        .child(osc_modal_description(
                            i18n::tf(
                                language,
                                i18n::keys::UI_BATCH_OSC_DESCRIPTION,
                                &[("target", target)],
                            ),
                            cx,
                        ))
                        .child(
                            div()
                                .w_full()
                                .flex_1()
                                .min_h(px(0.))
                                .font_family(OSC_EDITOR_FONT)
                                .text_xs()
                                .child(osc_editor(&input).text_xs()),
                        )
                        .child(
                            div()
                                .h(px(20.))
                                .text_sm()
                                .when_some(feedback, |this, (message, color)| {
                                    this.text_color(color).child(message)
                                }),
                        ),
                )
                .footer(move |_, _, _, _| {
                    let submit_view = footer_view.clone();
                    let submit_input = footer_input.clone();
                    let close_view = close_view.clone();
                    vec![
                        Button::new("close-osc-debug")
                            .label(i18n::t(language, i18n::keys::UI_BATCH_OSC_CLOSE))
                            .on_click(move |_, window, cx| {
                                close_view.update(cx, |app, _| app.leave_osc_debug_mode());
                                window.close_modal(cx);
                            }),
                        Button::new("send-osc-debug")
                            .primary()
                            .label(i18n::t(language, i18n::keys::UI_BATCH_OSC_SEND))
                            .disabled(sending)
                            .on_click(move |_, _, cx| {
                                let json = submit_input.read(cx).value().to_string();
                                let language = submit_view.read(cx).lang();
                                match crate::osc::parse_parameter_batch(&json, language) {
                                    Ok(parameters) => {
                                        submit_view.update(cx, |app, cx| {
                                            app.send_osc_parameter_batch(parameters);
                                            cx.notify();
                                        });
                                    }
                                    Err(error) => {
                                        submit_view.update(cx, |app, cx| {
                                            app.batch_osc_feedback =
                                                Some(BatchOscFeedback::Error(error));
                                            cx.notify();
                                        });
                                    }
                                }
                            }),
                    ]
                })
                .on_ok(|_, _, _| false)
                .on_close(move |_, _, cx| {
                    modal_close_view.update(cx, |app, _| app.leave_osc_debug_mode());
                })
        });

        self.batch_osc_input.focus_handle(cx).focus(window);
    }

    /// Compact segmented selector for the small fixed interval set.
    fn render_interval_picker(&self, editable: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let current = self.state.draft_settings.report_interval_secs;

        if !editable {
            return blur_on_out(
                h_flex()
                    .w_full()
                    .min_w(px(0.))
                    .gap_1()
                    .cursor_not_allowed()
                    .on_mouse_down(MouseButton::Left, |_, window, cx| {
                        window.prevent_default();
                        cx.stop_propagation();
                    })
                    .children(
                        REPORT_INTERVAL_OPTIONS_SECS
                            .iter()
                            .map(|secs| readonly_interval_segment(*secs, *secs == current, cx)),
                    ),
            )
            .into_any_element();
        }

        let group = ButtonGroup::new("interval-select")
            .compact()
            .outline()
            .children(REPORT_INTERVAL_OPTIONS_SECS.iter().map(|secs| {
                Button::new(("interval-option", *secs))
                    .label(format!("{secs}s"))
                    .selected(*secs == current)
                    .compact()
                    .min_w(px(48.))
            }))
            .on_click(cx.listener(|this, indexes: &Vec<usize>, _window, cx| {
                if let Some(index) = indexes.first().copied() {
                    if let Some(secs) = REPORT_INTERVAL_OPTIONS_SECS.get(index) {
                        this.state.draft_settings.report_interval_secs = *secs;
                        this.recompute_config_state();
                        cx.notify();
                    }
                }
            }));

        blur_on_out(group).into_any_element()
    }

    fn render_logs(&mut self, height: Pixels, cx: &mut Context<Self>) -> impl IntoElement {
        if self.log_should_scroll_to_bottom {
            self.log_scroll_handle
                .0
                .borrow()
                .base_handle
                .scroll_to_bottom();
            self.log_should_scroll_to_bottom = false;
        }
        let view = cx.entity();
        let mut log_list = uniform_list(
            "log-list-scroll",
            self.state.logs.len(),
            move |range, _, cx| {
                view.read(cx)
                    .state
                    .logs
                    .iter()
                    .skip(range.start)
                    .take(range.len())
                    .map(|entry| {
                        div()
                            .w_full()
                            .min_w(px(820.))
                            .h(px(24.))
                            .pl_3()
                            .pr_4()
                            .child(render_log_entry(entry, cx))
                    })
                    .collect()
            },
        )
        .with_horizontal_sizing_behavior(ListHorizontalSizingBehavior::Unconstrained)
        .track_scroll(self.log_scroll_handle.clone())
        .size_full()
        .on_scroll_wheel(|_event, _window, cx| cx.stop_propagation());
        log_list.style().scrollbar_width = Some(LOG_SCROLLBAR_WIDTH.into());

        panel(cx)
            .h_full()
            .child(section_heading(
                i18n::t(self.lang(), i18n::keys::UI_LOGS),
                cx,
            ))
            .child(
                div()
                    .relative()
                    .h(height)
                    .flex_grow()
                    .overflow_hidden()
                    .bg(cx.theme().muted.opacity(0.5))
                    .border_1()
                    .border_color(cx.theme().border)
                    .rounded_md()
                    .child(div().size_full().py(LOG_SCROLLBAR_WIDTH).child(log_list))
                    .child(
                        div()
                            .absolute()
                            .top(LOG_SCROLLBAR_WIDTH)
                            .left_0()
                            .right_0()
                            .bottom(LOG_SCROLLBAR_WIDTH)
                            .child(Scrollbar::vertical(
                                &self.log_scrollbar_state,
                                &self.log_scroll_handle,
                            )),
                    )
                    .child(
                        div()
                            .absolute()
                            .left_0()
                            .right_0()
                            .bottom_0()
                            .h(LOG_SCROLLBAR_WIDTH)
                            .child(Scrollbar::horizontal(
                                &self.log_scrollbar_state,
                                &self.log_scroll_handle,
                            )),
                    ),
            )
    }
}

impl Render for FastHeartApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let height_range = PREFERRED_WINDOW_HEIGHT - px(736.);
        let compression = ((PREFERRED_WINDOW_HEIGHT - window.viewport_size().height)
            / height_range)
            .clamp(0., 1.);
        let spacing = px(16. - 4. * compression);
        let device_list_height = px(224. - 48. * compression);
        let chart_height = px(136. - 24. * compression);
        let log_list_height = px(239. - 23. * compression);

        v_flex()
            .size_full()
            .overflow_hidden()
            .bg(cx.theme().background)
            .child(self.render_top_bar(cx))
            .child(
                div()
                    .flex_1()
                    .min_h(px(0.))
                    .relative()
                    .overflow_hidden()
                    .child(
                        div()
                            .id("main-content-scroll")
                            .size_full()
                            .track_scroll(&self.main_scroll_handle)
                            .overflow_y_scroll()
                            .on_scroll_wheel(|_event, _window, cx| cx.stop_propagation())
                            .child(
                                div()
                                    .grid()
                                    .grid_cols(2)
                                    .w_full()
                                    .min_w(px(820.))
                                    .p(spacing)
                                    .gap(spacing)
                                    .child(
                                        div().min_w(px(0.)).child(
                                            self.render_device_panel(device_list_height, cx),
                                        ),
                                    )
                                    .child(div().min_w(px(0.)).child(self.render_heart_panel(
                                        chart_height,
                                        window,
                                        cx,
                                    )))
                                    .child(div().min_w(px(0.)).child(self.render_config_panel(cx)))
                                    .child(
                                        div()
                                            .min_w(px(0.))
                                            .child(self.render_logs(log_list_height, cx)),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .absolute()
                            .top_0()
                            .left_0()
                            .right_0()
                            .bottom_0()
                            .child(Scrollbar::vertical(
                                &self.main_scrollbar_state,
                                &self.main_scroll_handle,
                            )),
                    ),
            )
    }
}

#[cfg(target_os = "windows")]
fn windows_window_control(
    id: &'static str,
    symbol: &'static str,
    area: WindowControlArea,
    is_close: bool,
    cx: &mut Context<FastHeartApp>,
) -> impl IntoElement {
    let hover_bg = if is_close {
        cx.theme().red
    } else {
        cx.theme().muted_foreground.opacity(0.12)
    };
    let hover_fg = if is_close {
        cx.theme().background
    } else {
        cx.theme().foreground
    };

    div()
        .id(id)
        .h_full()
        .w(px(46.))
        .flex()
        .items_center()
        .justify_center()
        .flex_none()
        .text_color(cx.theme().muted_foreground)
        .window_control_area(area)
        .hover(move |style| style.bg(hover_bg).text_color(hover_fg))
        .child(
            div()
                .text_size(px(17.))
                .line_height(relative(1.0))
                .font_semibold()
                .child(symbol),
        )
}

fn panel(cx: &mut Context<FastHeartApp>) -> gpui::Div {
    v_flex()
        .gap_3()
        .p_4()
        .bg(cx.theme().popover)
        .border_1()
        .border_color(cx.theme().border)
        .rounded_lg()
}

fn section_heading(text: &'static str, cx: &mut Context<FastHeartApp>) -> impl IntoElement {
    div()
        .text_base()
        .font_semibold()
        .text_color(cx.theme().foreground)
        .child(text)
}

/// A two-line status block: colored label first, optional muted detail below.
fn status_block(
    label: impl Into<SharedString>,
    color: Hsla,
    detail: Option<String>,
    cx: &mut Context<FastHeartApp>,
) -> AnyElement {
    v_flex()
        .gap_1()
        .w_full()
        .min_w(px(0.))
        .child(
            div()
                .text_sm()
                .font_semibold()
                .text_color(color)
                .w_full()
                .min_w(px(0.))
                .line_height(relative(1.35))
                .whitespace_normal()
                .child(label.into()),
        )
        .when_some(detail, |this, detail| {
            this.child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .line_height(relative(1.4))
                    .whitespace_normal()
                    .w_full()
                    .min_w(px(0.))
                    .child(detail),
            )
        })
        .into_any_element()
}

/// Wraps an interactive element (text input, select, ...) so that a mouse-down
/// anywhere outside of it removes window focus, mimicking the way web inputs
/// lose focus when the user clicks elsewhere.
fn blur_on_out(el: impl IntoElement) -> impl IntoElement {
    div()
        .id("blur-on-out")
        .w_full()
        .min_w(px(0.))
        .on_mouse_down_out(|_, window, _cx| window.blur())
        .child(el)
}

fn config_text_input(
    input: &Entity<InputState>,
    value: String,
    editable: bool,
    cx: &mut Context<FastHeartApp>,
) -> impl IntoElement {
    if editable {
        return blur_on_out(TextInput::new(input).w_full()).into_any_element();
    }

    blur_on_out(
        div()
            .w_full()
            .min_w(px(0.))
            .h(px(32.))
            .px_3()
            .flex()
            .items_center()
            .rounded(cx.theme().radius)
            .border_1()
            .border_color(cx.theme().input)
            .bg(cx.theme().muted)
            .cursor_not_allowed()
            .on_mouse_down(MouseButton::Left, |_, window, cx| {
                window.prevent_default();
                cx.stop_propagation();
            })
            .child(
                div()
                    .w_full()
                    .min_w(px(0.))
                    .text_size(px(14.))
                    .line_height(px(18.))
                    .text_color(cx.theme().muted_foreground)
                    .whitespace_nowrap()
                    .overflow_hidden()
                    .child(middle_ellipsis(&value, 48)),
            ),
    )
    .into_any_element()
}

fn text_block(text: impl Into<SharedString>, color: gpui::Hsla) -> gpui::Div {
    text_block_with_wrap(text, 34, color)
}

fn text_block_with_wrap(
    text: impl Into<SharedString>,
    _max_chars: usize,
    color: gpui::Hsla,
) -> gpui::Div {
    div()
        .w_full()
        .min_w(px(0.))
        .text_sm()
        .line_height(gpui::relative(1.45))
        .whitespace_normal()
        .text_color(color)
        .child(text.into())
}

fn device_name_text(text: impl Into<SharedString>, color: gpui::Hsla) -> gpui::Div {
    let text = middle_ellipsis(&text.into(), 36);

    div()
        .w_full()
        .min_w(px(0.))
        .line_height(relative(1.35))
        .whitespace_nowrap()
        .overflow_hidden()
        .text_color(color)
        .child(text)
}

fn device_id_text(value: String, color: gpui::Hsla) -> impl IntoElement {
    div()
        .w_full()
        .min_w(px(0.))
        .text_xs()
        .line_height(relative(1.0))
        .whitespace_nowrap()
        .overflow_hidden()
        .text_color(color)
        .child(middle_ellipsis(&value, 96))
}

fn format_device_id_value(id: &str) -> String {
    id.strip_prefix("PeripheralId(")
        .and_then(|value| value.strip_suffix(')'))
        .unwrap_or(id)
        .trim_matches('"')
        .to_owned()
}

fn middle_ellipsis(text: &str, max_chars: usize) -> SharedString {
    let char_count = text.chars().count();
    if char_count <= max_chars {
        return text.to_owned().into();
    }

    if max_chars <= 3 {
        return text.chars().take(max_chars).collect::<String>().into();
    }

    let head_len = (max_chars - 1) / 2;
    let tail_len = max_chars - 1 - head_len;
    let head = text.chars().take(head_len).collect::<String>();
    let tail = text
        .chars()
        .rev()
        .take(tail_len)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect::<String>();
    format!("{head}…{tail}").into()
}

fn signal_strength_label(rssi: i16, language: i18n::Language) -> Option<&'static str> {
    Some(match rssi {
        i if i >= -60 => i18n::t(language, i18n::keys::UI_SIGNAL_STRONG),
        i if i >= -75 => i18n::t(language, i18n::keys::UI_SIGNAL_MEDIUM),
        i if i >= -90 => i18n::t(language, i18n::keys::UI_SIGNAL_WEAK),
        _ => i18n::t(language, i18n::keys::UI_SIGNAL_VERY_WEAK),
    })
}

fn signal_strength_color(rssi: i16, cx: &mut Context<FastHeartApp>) -> Hsla {
    match rssi {
        i if i >= -60 => cx.theme().green,
        i if i >= -75 => cx.theme().blue,
        i if i >= -90 => cx.theme().yellow,
        _ => cx.theme().red,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum DeviceRowState {
    Normal,
    Connecting,
    Connected,
    Failed,
}

fn device_row_state(device_id: &str, state: &DeviceState) -> DeviceRowState {
    match state {
        DeviceState::Connecting(id) if id == device_id => DeviceRowState::Connecting,
        DeviceState::Connected(device) if device.id == device_id => DeviceRowState::Connected,
        DeviceState::Unsupported(id, _) if id == device_id => DeviceRowState::Failed,
        _ => DeviceRowState::Normal,
    }
}

fn device_row_background(state: DeviceRowState, cx: &mut Context<FastHeartApp>) -> gpui::Hsla {
    match state {
        DeviceRowState::Normal => cx.theme().background,
        DeviceRowState::Connecting => cx.theme().blue.opacity(0.12),
        DeviceRowState::Connected => cx.theme().green.opacity(0.12),
        DeviceRowState::Failed => cx.theme().red.opacity(0.08),
    }
}

fn device_row_hover_background(
    state: DeviceRowState,
    cx: &mut Context<FastHeartApp>,
) -> gpui::Hsla {
    match state {
        DeviceRowState::Normal => cx.theme().secondary,
        DeviceRowState::Connecting => cx.theme().blue.opacity(0.18),
        DeviceRowState::Connected => cx.theme().green.opacity(0.18),
        DeviceRowState::Failed => cx.theme().red.opacity(0.12),
    }
}

fn device_row_border(state: DeviceRowState, cx: &mut Context<FastHeartApp>) -> gpui::Hsla {
    match state {
        DeviceRowState::Normal => cx.theme().border,
        DeviceRowState::Connecting => cx.theme().blue.opacity(0.34),
        DeviceRowState::Connected => cx.theme().green.opacity(0.34),
        DeviceRowState::Failed => cx.theme().red.opacity(0.28),
    }
}

fn readonly_interval_segment(
    secs: u64,
    selected: bool,
    cx: &mut Context<FastHeartApp>,
) -> impl IntoElement {
    div()
        .min_w(px(48.))
        .h(px(32.))
        .px_2()
        .flex()
        .items_center()
        .justify_center()
        .rounded(cx.theme().radius)
        .border_1()
        .border_color(if selected {
            cx.theme().primary.opacity(0.38)
        } else {
            cx.theme().border.opacity(0.5)
        })
        .bg(if selected {
            cx.theme().primary.opacity(0.14)
        } else {
            cx.theme().muted.opacity(0.58)
        })
        .text_size(px(14.))
        .font_semibold()
        .line_height(px(18.))
        .text_color(if selected {
            cx.theme().foreground
        } else {
            cx.theme().muted_foreground.opacity(0.68)
        })
        .child(format!("{secs}s"))
}

fn config_label(text: &'static str, cx: &mut Context<FastHeartApp>) -> impl IntoElement {
    div()
        .w(px(96.))
        .flex_none()
        .text_sm()
        .text_color(cx.theme().foreground)
        .child(text)
}

fn config_row(
    label: &'static str,
    input: impl IntoElement,
    cx: &mut Context<FastHeartApp>,
) -> impl IntoElement {
    h_flex()
        .items_center()
        .gap_3()
        .child(config_label(label, cx))
        .child(div().flex_1().min_w(px(0.)).child(input))
}

fn config_inline_message(
    message: String,
    state: &ConfigState,
    cx: &mut Context<FastHeartApp>,
) -> impl IntoElement {
    let is_error = matches!(state, ConfigState::Invalid(_));

    div()
        .w_full()
        .min_w(px(0.))
        .overflow_hidden()
        .text_xs()
        .line_height(relative(1.0))
        .text_color(match is_error {
            true => cx.theme().red,
            false => cx.theme().yellow,
        })
        .truncate()
        .child(message)
}

fn render_log_entry(entry: &LogEntry, cx: &App) -> impl IntoElement {
    let level_color = match entry.level {
        LogLevel::Info => cx.theme().foreground,
        LogLevel::Warn => cx.theme().yellow,
        LogLevel::Error => cx.theme().red,
    };
    let success = i18n::is_report_success_message(&entry.message);
    let message_color = if success {
        cx.theme().green
    } else {
        level_color
    };

    h_flex()
        .items_center()
        .h(px(20.))
        .overflow_hidden()
        .gap_1()
        .text_xs()
        .line_height(relative(1.0))
        .child(
            div()
                .flex_none()
                .line_height(relative(1.0))
                .text_color(cx.theme().muted_foreground)
                .child(format!("[{}]", entry.local_time)),
        )
        .child(
            div()
                .flex_none()
                .font_semibold()
                .line_height(relative(1.0))
                .text_color(level_color)
                .child(format!("[{}]", entry.level)),
        )
        .child(
            div()
                .flex_1()
                .min_w(px(0.))
                .font_semibold()
                .line_height(relative(1.0))
                .truncate()
                .text_color(message_color)
                .child(entry.message.clone()),
        )
}

fn status_tag(label: impl Into<SharedString>, color: Hsla) -> impl IntoElement {
    h_flex()
        .items_center()
        .min_h(px(24.))
        .px_2()
        .py_1()
        .rounded_md()
        .bg(color.opacity(0.1))
        .child(
            div()
                .text_xs()
                .font_semibold()
                .line_height(relative(1.2))
                .text_color(color)
                .child(label.into()),
        )
}

fn report_message(state: &ReportState) -> Option<String> {
    match state {
        ReportState::Failed(error) => Some(error.clone()),
        _ => None,
    }
}

fn config_error(config: &ConfigState) -> Option<String> {
    if let ConfigState::Invalid(error) = config {
        Some(error.clone())
    } else {
        None
    }
}

fn config_status_label_with_color(
    state: &ConfigState,
    language: i18n::Language,
    cx: &mut Context<FastHeartApp>,
) -> (SharedString, Hsla) {
    match state {
        ConfigState::Clean => (
            i18n::t(language, i18n::keys::UI_CONFIG_CLEAN).into(),
            cx.theme().green,
        ),
        ConfigState::Dirty => (
            i18n::t(language, i18n::keys::UI_CONFIG_DIRTY).into(),
            cx.theme().yellow,
        ),
        ConfigState::Saving => (
            i18n::t(language, i18n::keys::UI_CONFIG_SAVING).into(),
            cx.theme().blue,
        ),
        ConfigState::Invalid(_) => (
            i18n::t(language, i18n::keys::UI_CONFIG_INVALID).into(),
            cx.theme().red,
        ),
    }
}

fn report_status_label_with_color(
    state: &ReportState,
    language: i18n::Language,
    cx: &mut Context<FastHeartApp>,
) -> (SharedString, Hsla) {
    match state {
        ReportState::Idle => (
            i18n::t(language, i18n::keys::UI_REPORT_IDLE).into(),
            cx.theme().muted_foreground,
        ),
        ReportState::Starting => (
            i18n::t(language, i18n::keys::UI_REPORT_STARTING).into(),
            cx.theme().yellow,
        ),
        ReportState::Reporting => (
            i18n::t(language, i18n::keys::UI_REPORT_REPORTING).into(),
            cx.theme().green,
        ),
        ReportState::Stopping => (
            i18n::t(language, i18n::keys::UI_REPORT_STOPPING).into(),
            cx.theme().yellow,
        ),
        ReportState::Failed(_) => (
            i18n::t(language, i18n::keys::UI_REPORT_FAILED).into(),
            cx.theme().red,
        ),
    }
}
