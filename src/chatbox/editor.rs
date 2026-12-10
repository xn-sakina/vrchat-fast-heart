use std::{
    num::NonZeroU16,
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

use futures::{future::Either, pin_mut};
use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, ease_in_out, px, App, AppContext as _, Context, Entity, Focusable as _,
    InteractiveElement as _, IntoElement, ParentElement as _, Pixels, Render, ScrollHandle,
    SharedString, StatefulInteractiveElement as _, Styled as _, Subscription, Task, Window,
};
use gpui_component::{
    button::{Button, ButtonVariants as _},
    h_flex,
    highlighter::{LanguageConfig, LanguageRegistry},
    indicator::Indicator,
    input::{InputEvent, InputState},
    scroll::{Scrollbar, ScrollbarAxis, ScrollbarState},
    switch::Switch,
    tooltip::Tooltip,
    v_flex, ActiveTheme as _, ContextModal as _, Disableable as _, Icon, IconName, Sizable as _,
    StyledExt as _,
};

use super::script::{Script, SyntaxDiagnostic};
use super::web_editor::{WebCodeEditor, WebCodeEditorLoad, WebEditorSession};
use crate::app::FastHeartApp;
use crate::chatbox::{
    self, ChatTemplate, ChatboxSettings, ChatboxSyntax, HIGHLIGHT_QUERY, MAX_CODE_BYTES, MAX_LENGTH,
};
use crate::gui::{osc_editor, osc_modal_description, style_osc_modal, OSC_EDITOR_FONT};
use crate::i18n::{self, keys, Language};
use crate::log_buffer::LogLevel;
#[cfg(target_os = "windows")]
use tokio::sync::watch;

const CHATBOX_HIGHLIGHTER: &str = "osc-chatbox";
const TEXT_EDITOR_HEIGHT: f32 = 121.;
const CODE_EDITOR_HEIGHT: Pixels = px(245.);
const EDITOR_STATUS_HEIGHT: f32 = 20.;
const EDITOR_STATUS_GAP: f32 = 4.;
// Room for the modal controls, labels, and margins outside the editor and error details.
const ERROR_MODAL_RESERVED_HEIGHT: Pixels = px(315.);
const PREVIEW_BPM: NonZeroU16 = NonZeroU16::new(67).unwrap();
const MODE_TRANSITION_DURATION: Duration = Duration::from_millis(160);

pub fn prepare_highlighting() {
    LanguageRegistry::singleton().register(
        CHATBOX_HIGHLIGHTER,
        &LanguageConfig::new(
            CHATBOX_HIGHLIGHTER,
            tree_sitter_handlebars::LANGUAGE.into(),
            vec![],
            &HIGHLIGHT_QUERY,
            "",
            "",
        ),
    );
    chatbox::warm_up();
}

pub(crate) fn new_chatbox_input(
    source: &str,
    window: &mut Window,
    cx: &mut App,
) -> Entity<InputState> {
    cx.new(|cx| {
        let mut input = InputState::new(window, cx)
            .code_editor(CHATBOX_HIGHLIGHTER)
            .line_number(false)
            .searchable(false)
            .soft_wrap(true)
            .max_utf16_len(MAX_LENGTH)
            .default_value(source.to_owned());
        let _ = input.render(window, cx);
        input
    })
}

enum EditorState {
    Idle,
    Loading(Option<Rc<WebCodeEditor>>),
    Ready(WebEditorSession),
    Failed,
}

impl EditorState {
    fn ready(&self) -> Option<&WebEditorSession> {
        match self {
            Self::Ready(editor) => Some(editor),
            _ => None,
        }
    }
}

struct ChatboxDraft {
    settings: ChatboxSettings,
    mode_transition: Option<(Instant, f32)>,
    template_length: usize,
    template_preview: SharedString,
    unknown_variable: bool,
    syntax: ChatboxSyntax,
    code_editor_available: bool,
    code_editor: EditorState,
    editor_task: Option<Task<()>>,
    #[cfg(target_os = "windows")]
    editor_bounds: watch::Sender<gpui::Bounds<Pixels>>,
    save_task: Option<Task<()>>,
    saving_code: bool,
    code_feedback: Option<&'static str>,
    error_scroll_handle: ScrollHandle,
    error_scrollbar_state: ScrollbarState,
    _input_changes: Subscription,
}

impl ChatboxDraft {
    fn new(
        mut settings: ChatboxSettings,
        input: &Entity<InputState>,
        code_editor_available: bool,
        cx: &mut Context<Self>,
    ) -> Self {
        settings.code_mode &= code_editor_available;
        let template_changes = cx.subscribe(input, |draft, input, event, cx| {
            if !matches!(event, InputEvent::Change) {
                return;
            }
            let source = input.read(cx).value();
            if source.as_ref() == draft.settings.template {
                return;
            }
            draft.unknown_variable = draft.syntax.has_unknown_variable(&source);
            draft.template_length = chatbox::character_count(&source);
            draft.template_preview = preview_text(&source);
            draft.settings.template = source.to_string();
            cx.notify();
        });
        let template_length = chatbox::character_count(&settings.template);
        let mut syntax = ChatboxSyntax::new();
        Self {
            unknown_variable: syntax.has_unknown_variable(&settings.template),
            template_preview: preview_text(&settings.template),
            syntax,
            settings,
            mode_transition: None,
            template_length,
            code_editor_available,
            code_editor: EditorState::Idle,
            editor_task: None,
            #[cfg(target_os = "windows")]
            editor_bounds: watch::channel(gpui::Bounds::default()).0,
            save_task: None,
            saving_code: false,
            code_feedback: None,
            error_scroll_handle: ScrollHandle::new(),
            error_scrollbar_state: ScrollbarState::default(),
            _input_changes: template_changes,
        }
    }

    fn set_code_mode(&mut self, code_mode: bool) -> bool {
        if self.settings.code_mode == code_mode || (code_mode && !self.code_editor_available) {
            return false;
        }
        let now = Instant::now();
        self.mode_transition = Some((now, self.mode_position(now).0));
        self.settings.code_mode = code_mode;
        true
    }

    fn mode_position(&self, now: Instant) -> (f32, bool) {
        let target = if self.settings.code_mode { 1. } else { 0. };
        if let Some((started, from)) = self.mode_transition {
            let elapsed = now - started;
            if elapsed < MODE_TRANSITION_DURATION {
                let progress = elapsed.as_secs_f32() / MODE_TRANSITION_DURATION.as_secs_f32();
                return (from + (target - from) * ease_in_out(progress), true);
            }
        }
        (target, false)
    }

    fn load_code_editor(
        &mut self,
        app: &Entity<FastHeartApp>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.code_editor_available
            || matches!(
                self.code_editor,
                EditorState::Loading(_) | EditorState::Ready(_)
            )
        {
            return;
        }
        // Recheck before constructing the native view in case the runtime was removed.
        if !WebCodeEditor::runtime_available() {
            self.code_editor_available = false;
            self.set_code_mode(false);
            cx.notify();
            return;
        }
        let retry =
            cfg!(not(target_os = "windows")) && matches!(self.code_editor, EditorState::Failed);
        let load = app.update(cx, |app, cx| app.chatbox_web_editor(window, cx));
        let app = app.downgrade();
        self.code_editor = EditorState::Loading(None);
        #[cfg(target_os = "windows")]
        let mut bounds = {
            self.editor_bounds.send_replace(gpui::Bounds::default());
            self.editor_bounds.subscribe()
        };
        cx.notify();
        self.editor_task = Some(cx.spawn_in(window, async move |draft, cx| {
            let host = match load.await {
                Ok(host) => {
                    let result = async {
                        #[cfg(target_os = "windows")]
                        {
                            let bounds = *bounds
                                .wait_for(|bounds| {
                                    bounds.size.width > px(0.) && bounds.size.height > px(0.)
                                })
                                .await?;
                            let placement = cx.update(|_, cx| {
                                draft.update(cx, |draft, cx| {
                                    draft.code_editor = EditorState::Loading(Some(host.clone()));
                                    host.present(bounds, cx)
                                })
                            })??;
                            placement?;
                        }
                        host.wait_until_ready(retry, cx).await
                    }
                    .await;
                    result.map(|()| host).map_err(Rc::new)
                }
                Err(error) => Err(error),
            };
            let _ = cx.update(|window, cx| {
                let _ = draft.update(cx, |draft, cx| match host {
                    Ok(host) => draft.start_code_editor(&host, window, cx),
                    Err(error) => {
                        tracing::warn!(
                            error = %format_args!("{error:#}"),
                            "Could not load the JavaScript editor"
                        );
                        if let Some(app) = app.upgrade() {
                            app.update(cx, |app, cx| {
                                let message = i18n::t(app.lang(), keys::CHATBOX_CODE_LOAD_FAILED);
                                app.push_log(LogLevel::Warn, format!("{message} {error:#}"));
                                cx.notify();
                            });
                        }
                        draft.hide_pending_editor(cx);
                        draft.code_editor = EditorState::Failed;
                        cx.notify();
                    }
                });
            });
        }));
    }

    fn start_code_editor(
        &mut self,
        host: &Rc<WebCodeEditor>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.code_editor = match host.start(&self.settings.code, self.settings.enabled, window, cx)
        {
            Ok(editor) => EditorState::Ready(editor),
            Err(error) => {
                self.hide_pending_editor(cx);
                tracing::warn!(%error, "Could not start the JavaScript editor session");
                EditorState::Failed
            }
        };
        if self.settings.code_mode {
            self.show_code_editor(window, cx);
        }
        cx.notify();
    }

    fn show_code_editor(&self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(editor) = self.code_editor.ready() {
            editor.view().update(cx, |view, _| view.show());
            editor.set_enabled(self.settings.enabled && !self.saving_code, cx);
            let draft = cx.weak_entity();
            window.on_next_frame(move |window, cx| {
                if let Some(draft) = draft.upgrade() {
                    let draft = draft.read(cx);
                    if draft.settings.code_mode && draft.settings.enabled && !draft.saving_code {
                        if let Some(editor) = draft.code_editor.ready() {
                            editor.focus(window, cx);
                        }
                    }
                }
            });
        }
    }

    fn hide_pending_editor(&self, cx: &mut App) {
        if let EditorState::Loading(Some(host)) = &self.code_editor {
            host.hide(cx);
        }
    }

    fn hide_code_editor(&mut self, cx: &mut App) {
        if cfg!(target_os = "windows") && matches!(self.code_editor, EditorState::Loading(_)) {
            self.hide_pending_editor(cx);
            self.editor_task = None;
            self.code_editor = EditorState::Idle;
        } else if let Some(editor) = self.code_editor.ready() {
            editor.view().update(cx, |view, _| view.hide());
        }
    }
}

impl FastHeartApp {
    fn chatbox_web_editor(&mut self, window: &Window, cx: &App) -> WebCodeEditorLoad {
        if self
            .chatbox_web_editor
            .as_ref()
            .and_then(WebCodeEditorLoad::peek)
            .is_some_and(Result::is_err)
        {
            self.chatbox_web_editor = None;
        }
        // The app retains the load when a modal closes while WebView2 is starting.
        self.chatbox_web_editor
            .get_or_insert_with(|| WebCodeEditor::load(window, cx))
            .clone()
    }

    pub(crate) fn render_chatbox_button(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let enabled = self.state.settings.chatbox.enabled;
        let has_error = self.chatbox_error().is_some();
        let hint = if has_error {
            keys::CHATBOX_CODE_RUNTIME_HINT
        } else if enabled {
            keys::CHATBOX_ENABLED_HINT
        } else {
            keys::CHATBOX_HINT
        };
        div()
            .relative()
            .flex_none()
            .child(
                Button::new("configure-osc-chatbox")
                    .small()
                    .ghost()
                    .icon(Icon::empty().path("icons/message-square.svg"))
                    .tooltip(i18n::t(self.lang(), hint).to_owned())
                    .disabled(self.state.shutting_down)
                    .on_click(cx.listener(|app, _, window, cx| app.open_chatbox_modal(window, cx))),
            )
            .when(enabled, |button| {
                button.child(
                    div()
                        .absolute()
                        .top(px(3.))
                        .right(px(3.))
                        .size(px(8.))
                        .rounded_full()
                        .border_1()
                        .border_color(cx.theme().background)
                        .bg(if has_error {
                            cx.theme().red
                        } else {
                            cx.theme().green
                        }),
                )
            })
    }

    fn open_chatbox_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let app = cx.entity();
        let language = self.lang();
        let settings = self.state.settings.chatbox.clone();
        let initially_enabled = settings.enabled;
        let input = self
            .next_chatbox_input
            .take()
            .unwrap_or_else(|| new_chatbox_input(&settings.template, window, cx));
        let input_focus = input.focus_handle(cx);
        let code_editor_available = WebCodeEditor::runtime_available();
        let draft = cx.new(|cx| ChatboxDraft::new(settings, &input, code_editor_available, cx));
        let start_in_template = !draft.read(cx).settings.code_mode;
        let switch_focus = cx.focus_handle();

        let close_draft = draft.clone();
        let open_draft = draft.downgrade();
        let open_app = app.downgrade();
        window.open_modal(cx, move |modal, window, cx| {
            let current = draft.read(cx);
            let enabled = current.settings.enabled;
            let code_mode = current.settings.code_mode;
            let runtime_error = app
                .read(cx)
                .chatbox_error()
                .filter(|_| code_mode)
                .map(|error| gpui::SharedString::from(error.to_owned()));
            let available_pane_height = window.viewport_size().height - ERROR_MODAL_RESERVED_HEIGHT;
            let error_details_max_height =
                (available_pane_height - CODE_EDITOR_HEIGHT).clamp(px(112.), px(216.));
            let code_editor_height = if runtime_error.is_some() {
                (available_pane_height - error_details_max_height)
                    .clamp(px(160.), CODE_EDITOR_HEIGHT)
            } else {
                CODE_EDITOR_HEIGHT
            };
            let web_view = current
                .code_editor
                .ready()
                .filter(|_| code_mode)
                .map(|editor| editor.view().clone());
            let editor_loading = code_mode
                && matches!(
                    current.code_editor,
                    EditorState::Idle | EditorState::Loading(_)
                );
            let editor_failed = code_mode && matches!(current.code_editor, EditorState::Failed);
            let theme = cx.theme();
            let length = current.template_length;
            let empty = !code_mode && current.settings.template.trim().is_empty();
            let saving_code = current.saving_code;
            let message = if let Some(feedback) = current.code_feedback {
                Some((feedback, theme.red))
            } else if empty {
                Some((keys::CHATBOX_EMPTY, theme.red))
            } else if !code_mode && current.unknown_variable {
                Some((keys::CHATBOX_UNAVAILABLE_VARIABLE, theme.yellow))
            } else if !code_mode && length > MAX_LENGTH {
                Some((keys::CHATBOX_TOO_LONG, theme.yellow))
            } else {
                None
            };
            let switch_draft = draft.clone();
            let switch_input = input.clone();
            let switch_focus_handle = switch_focus.clone();
            let mode_draft = draft.clone();
            let mode_app = app.clone();
            let mode_input = input.clone();
            let retry_draft = draft.clone();
            let retry_app = app.clone();
            let footer_app = app.clone();
            let footer_draft = draft.clone();
            let close_app = app.clone();
            let close_draft = close_draft.clone();

            let editor = div()
                .w_full()
                .h(if code_mode {
                    code_editor_height
                } else {
                    px(TEXT_EDITOR_HEIGHT)
                })
                .flex_none()
                .font_family(OSC_EDITOR_FONT)
                .text_sm()
                .line_height(px(19.))
                .relative()
                .when_some(web_view, |element, view| {
                    element.border_1().border_color(theme.border).child(view)
                })
                .when(editor_loading, |element| {
                    element
                        .border_1()
                        .border_color(theme.border)
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            div()
                                .opacity(0.55)
                                .child(Indicator::new().icon(IconName::LoaderCircle)),
                        )
                })
                .when(editor_failed, |element| {
                    element
                        .border_1()
                        .border_color(theme.border)
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            v_flex()
                                .items_center()
                                .gap_2()
                                .child(i18n::t(language, keys::CHATBOX_CODE_LOAD_FAILED))
                                .child(
                                    Button::new("retry-chatbox-editor")
                                        .label(i18n::t(language, keys::CHATBOX_CODE_RETRY))
                                        .on_click(move |_, window, cx| {
                                            retry_draft.update(cx, |draft, cx| {
                                                draft.load_code_editor(&retry_app, window, cx)
                                            });
                                        }),
                                ),
                        )
                })
                .when(!code_mode, |element| {
                    element.child(
                        osc_editor(&input)
                            .line_height(px(19.))
                            .disabled(!enabled || saving_code)
                            .tab_index(if enabled && !saving_code { 0 } else { -1 }),
                    )
                })
                .when(!enabled && !code_mode, |div| {
                    div.child(
                        gpui::div()
                            .absolute()
                            .inset_0()
                            .occlude()
                            .cursor_not_allowed(),
                    )
                });
            #[cfg(target_os = "windows")]
            let editor = editor.when(editor_loading, |element| {
                let editor_bounds = current.editor_bounds.clone();
                element.child(
                    gpui::canvas(
                        move |bounds, _, _| {
                            editor_bounds.send_replace(bounds);
                        },
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .size_full(),
                )
            });

            let status = h_flex()
                .h(px(EDITOR_STATUS_HEIGHT))
                .flex_none()
                .items_center()
                .justify_between()
                .gap_2()
                .text_sm()
                .child(div().flex_1().when_some(message, |div, (key, color)| {
                    div.text_color(color).child(i18n::t(language, key))
                }))
                .when(!code_mode, |row| {
                    row.child(
                        div()
                            .flex_none()
                            .text_color(theme.muted_foreground)
                            .child(format!("{length}/{MAX_LENGTH}")),
                    )
                });
            let error_details = runtime_error.map(|error| {
                v_flex()
                    .gap_1()
                    .child(field_label(
                        i18n::t(language, keys::CHATBOX_CODE_RUNTIME_ERROR),
                        cx,
                    ))
                    .child(
                        div()
                            .w_full()
                            .border_1()
                            .border_color(theme.border)
                            .bg(theme.red.opacity(0.08))
                            .child(
                                div()
                                    .relative()
                                    .child(
                                        div()
                                            .id("chatbox-run-error")
                                            .max_h(error_details_max_height - px(2.))
                                            .px_2()
                                            .py_1()
                                            .scrollbar_width(px(12.))
                                            .track_scroll(&current.error_scroll_handle)
                                            .overflow_y_scroll()
                                            .text_xs()
                                            .font_family(OSC_EDITOR_FONT)
                                            .line_height(px(18.))
                                            .child(error),
                                    )
                                    .child(div().absolute().inset_0().child(Scrollbar::vertical(
                                        &current.error_scrollbar_state,
                                        &current.error_scroll_handle,
                                    ))),
                            ),
                    )
            });

            style_osc_modal(modal)
                .title(i18n::t(language, keys::CHATBOX_TITLE).to_owned())
                .child(
                    v_flex()
                        .w_full()
                        .gap_3()
                        // Together with the modal's footer gap, this mirrors the description spacing.
                        .pb_3()
                        .child(
                            osc_modal_description(i18n::t(language, keys::CHATBOX_DESCRIPTION), cx)
                                .truncate(),
                        )
                        .child(
                            v_flex()
                                .id("chatbox-switch-row")
                                .track_focus(&switch_focus)
                                .items_start()
                                .gap_1()
                                .child(field_label(i18n::t(language, keys::CHATBOX_ENABLE), cx))
                                .child(
                                    Switch::new("chatbox-enabled")
                                        .flex_none()
                                        .checked(enabled)
                                        .on_click(move |checked, window, cx| {
                                            switch_draft.update(cx, |draft, cx| {
                                                if draft.saving_code {
                                                    return;
                                                }
                                                draft.settings.enabled = *checked;
                                                if let Some(editor) = draft
                                                    .code_editor
                                                    .ready()
                                                    .filter(|_| draft.settings.code_mode)
                                                {
                                                    editor.set_enabled(*checked, cx);
                                                    if *checked {
                                                        editor.focus(window, cx);
                                                    } else {
                                                        switch_focus_handle.focus(window);
                                                    }
                                                } else if *checked && !draft.settings.code_mode {
                                                    switch_input.focus_handle(cx).focus(window);
                                                } else {
                                                    switch_focus_handle.focus(window);
                                                }
                                                cx.notify();
                                            });
                                        }),
                                ),
                        )
                        .child(
                            v_flex()
                                .w_full()
                                .gap_1()
                                .child(
                                    h_flex()
                                        .items_center()
                                        .justify_between()
                                        .child(field_label(
                                            i18n::t(language, keys::CHATBOX_MESSAGE_CONFIG),
                                            cx,
                                        ))
                                        .child(render_mode_picker(
                                            current,
                                            language,
                                            window,
                                            cx,
                                            move |code_mode, window, cx| {
                                                mode_draft.update(cx, |draft, cx| {
                                                    if draft.saving_code
                                                        || !draft.settings.enabled
                                                        || !draft.set_code_mode(code_mode)
                                                    {
                                                        return;
                                                    }
                                                    if !code_mode {
                                                        draft.hide_code_editor(cx);
                                                        mode_input.focus_handle(cx).focus(window);
                                                    } else if draft.code_editor.ready().is_some() {
                                                        draft.show_code_editor(window, cx);
                                                    } else {
                                                        draft.load_code_editor(
                                                            &mode_app, window, cx,
                                                        );
                                                    }
                                                    cx.notify();
                                                });
                                            },
                                        )),
                                )
                                .child(
                                    // Text mode uses the rest of the fixed editor area for the preview.
                                    v_flex()
                                        .w_full()
                                        .flex_none()
                                        .h(code_editor_height
                                            + px(EDITOR_STATUS_GAP + EDITOR_STATUS_HEIGHT))
                                        .gap(px(EDITOR_STATUS_GAP))
                                        .child(editor)
                                        .child(status)
                                        .when(!code_mode, |pane| {
                                            pane.child(render_template_preview(
                                                &current.template_preview,
                                                language,
                                                cx,
                                            ))
                                        }),
                                )
                                .children(error_details),
                        ),
                )
                .footer(move |_, _, _, _| {
                    let app = footer_app.clone();
                    let cancel_app = app.clone();
                    let draft = footer_draft.clone();
                    let cancel_draft = draft.clone();
                    vec![
                        Button::new("cancel-osc-chatbox")
                            .label(i18n::t(language, keys::CHATBOX_CANCEL))
                            .on_click(move |_, window, cx| {
                                close_code_editor(&cancel_draft, cx);
                                window.close_modal(cx);
                                prepare_next_input(&cancel_app, window, cx);
                            }),
                        Button::new("save-osc-chatbox")
                            .primary()
                            .label(i18n::t(language, keys::CHATBOX_SAVE))
                            .disabled(empty || editor_loading || editor_failed || saving_code)
                            .on_click(move |_, window, cx| {
                                save_draft(&draft, &app, window, cx);
                            }),
                    ]
                })
                .on_ok(|_, _, _| false)
                .on_close(move |_, window, cx| {
                    close_code_editor(&close_draft, cx);
                    prepare_next_input(&close_app, window, cx);
                })
        });

        if initially_enabled && start_in_template {
            input_focus.focus(window);
        }
        if !start_in_template {
            window.defer(cx, move |window, cx| {
                if let Some(app) = open_app.upgrade() {
                    let _ =
                        open_draft.update(cx, |draft, cx| draft.load_code_editor(&app, window, cx));
                }
            });
        }
    }
}

fn save_draft(
    draft: &Entity<ChatboxDraft>,
    app: &Entity<FastHeartApp>,
    window: &mut Window,
    cx: &mut App,
) {
    let current = draft.read(cx);
    if current.saving_code {
        return;
    }
    let mut settings = current.settings.clone();
    let saved_code = app.read(cx).state.settings.chatbox.code.clone();
    let validation_slot = Arc::clone(&app.read(cx).chatbox_validation_slot);
    let runtime = app.read(cx).runtime_handle();
    let editor = current.code_editor.ready();
    if settings.code_mode && editor.is_none() {
        return;
    }
    let Ok(response) = editor.map(|editor| editor.read_source(cx)).transpose() else {
        draft.update(cx, |draft, cx| {
            draft.code_feedback = Some(keys::CHATBOX_CODE_READ_FAILED);
            cx.notify();
        });
        return;
    };
    draft.update(cx, |draft, cx| {
        draft.saving_code = true;
        draft.code_feedback = None;
        if let Some(editor) = draft.code_editor.ready() {
            editor.set_enabled(false, cx);
        }
        cx.notify();
    });
    let weak_draft = draft.downgrade();
    let app = app.downgrade();
    let timeout = cx.background_executor().timer(Duration::from_secs(2));
    let task = window.spawn(cx, async move |cx| {
        let result = async {
            if let Some(mut response) = response {
                let receive = response.recv();
                pin_mut!(receive);
                let reply = match futures::future::select(receive, timeout).await {
                    Either::Left((Some(json), _)) => {
                        serde_json::from_str::<SourceReply>(&json).ok()
                    }
                    _ => None,
                }
                .ok_or(SaveCodeError::Message(keys::CHATBOX_CODE_READ_FAILED))?;
                if reply.too_long {
                    return Err(SaveCodeError::Message(keys::CHATBOX_CODE_TOO_LONG));
                }
                settings.code = reply
                    .code
                    .ok_or(SaveCodeError::Message(keys::CHATBOX_CODE_READ_FAILED))?;
            }
            let Some(code) = code_to_validate(&mut settings, &saved_code)? else {
                return Ok(None);
            };
            validate_code(&runtime, validation_slot, code.to_owned())
                .await
                .map(Some)
        }
        .await;
        let _ = cx.update(|window, cx| {
            let (Some(draft), Some(app)) = (weak_draft.upgrade(), app.upgrade()) else {
                return;
            };
            if !draft.read(cx).saving_code {
                return;
            }
            match result {
                Ok(compiled) => commit_draft(settings, compiled, &draft, &app, window, cx),
                Err(error) => draft.update(cx, |draft, cx| {
                    draft.save_task = None;
                    draft.saving_code = false;
                    draft.code_feedback = Some(match &error {
                        SaveCodeError::Message(message) => *message,
                        SaveCodeError::Syntax(_) => keys::CHATBOX_CODE_SYNTAX_ERROR,
                    });
                    if matches!(&error, SaveCodeError::Syntax(_)) && draft.set_code_mode(true) {
                        draft.show_code_editor(window, cx);
                    }
                    if let Some(editor) = draft.code_editor.ready() {
                        editor.set_enabled(draft.settings.enabled, cx);
                        if let SaveCodeError::Syntax(diagnostic) = &error {
                            editor.focus(window, cx);
                            let _ = editor.show_syntax_error(diagnostic, cx);
                        }
                    }
                    cx.notify();
                }),
            }
        });
    });
    draft.update(cx, |draft, _| draft.save_task = Some(task));
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct SourceReply {
    code: Option<String>,
    #[serde(default)]
    too_long: bool,
}

enum SaveCodeError {
    Message(&'static str),
    Syntax(SyntaxDiagnostic),
}

async fn validate_code(
    runtime: &tokio::runtime::Handle,
    slot: Arc<tokio::sync::Mutex<()>>,
    code: String,
) -> Result<Script, SaveCodeError> {
    let guard = slot.lock_owned().await;
    let cancel = tokio_util::sync::CancellationToken::new();
    let _cancel_on_drop = cancel.clone().drop_guard();
    // On macOS, GPUI's GCD worker stack can overflow during cold WASM translation.
    runtime
        .spawn_blocking(move || {
            let _guard = guard;
            Script::validate_with_cancel(&code, cancel)
                .map_err(|error| SaveCodeError::Syntax(SyntaxDiagnostic::from_error(&error)))
        })
        .await
        .map_err(|error| {
            tracing::error!(%error, "OSC script validation worker failed");
            SaveCodeError::Message(keys::CHATBOX_CODE_VALIDATION_FAILED)
        })?
}

fn code_to_validate<'a>(
    settings: &'a mut ChatboxSettings,
    saved_code: &str,
) -> Result<Option<&'a str>, SaveCodeError> {
    if settings.code.trim().is_empty() {
        if settings.code_mode {
            return Err(SaveCodeError::Message(keys::CHATBOX_CODE_EMPTY));
        }
        settings.code = chatbox::default_code();
        return Ok(None);
    }
    if !settings.code_mode && settings.code == saved_code {
        return Ok(None);
    }
    if settings.code.len() > MAX_CODE_BYTES {
        return Err(SaveCodeError::Message(keys::CHATBOX_CODE_TOO_LONG));
    }
    Ok(Some(&settings.code))
}

fn commit_draft(
    settings: ChatboxSettings,
    compiled: Option<Script>,
    draft: &Entity<ChatboxDraft>,
    app: &Entity<FastHeartApp>,
    window: &mut Window,
    cx: &mut App,
) {
    app.update(cx, |app, cx| {
        app.save_chatbox(settings, compiled);
        cx.notify();
    });
    close_code_editor(draft, cx);
    window.close_modal(cx);
    prepare_next_input(app, window, cx);
}

fn close_code_editor(draft: &Entity<ChatboxDraft>, cx: &mut App) {
    draft.update(cx, |draft, cx| {
        draft.saving_code = false;
        draft.editor_task = None;
        draft.save_task = None;
        draft.hide_pending_editor(cx);
        if let EditorState::Ready(editor) =
            std::mem::replace(&mut draft.code_editor, EditorState::Idle)
        {
            editor.close(cx);
        }
    });
}

fn field_label(label: &str, cx: &App) -> gpui::Div {
    div()
        .text_sm()
        .font_semibold()
        .text_color(cx.theme().foreground)
        .child(label.to_owned())
}

fn preview_text(template: &str) -> SharedString {
    ChatTemplate::compile(template)
        .render(PREVIEW_BPM)
        .unwrap_or_default()
        .into()
}

fn render_template_preview(
    preview: &SharedString,
    language: Language,
    cx: &App,
) -> impl IntoElement {
    let theme = cx.theme();
    let empty = preview.trim().is_empty();
    v_flex()
        .w_full()
        .flex_1()
        .min_h(px(0.))
        .mt_2()
        .gap_1()
        .child(field_label(i18n::t(language, keys::CHATBOX_PREVIEW), cx).flex_none())
        .child(
            div()
                .w_full()
                .flex_1()
                .min_h(px(0.))
                .rounded(theme.radius)
                .border_1()
                .border_color(theme.border)
                .bg(theme.list_head)
                .child(
                    div()
                        .id("chatbox-preview-message")
                        .w_full()
                        .px_3()
                        .py_2()
                        .text_sm()
                        .line_height(px(19.))
                        .whitespace_normal()
                        .when(empty, |text| {
                            text.text_color(theme.muted_foreground)
                                .child(i18n::t(language, keys::CHATBOX_PREVIEW_EMPTY))
                        })
                        .when(!empty, |text| {
                            // Center the lines within the text's own width.
                            text.v_flex()
                                .items_start()
                                .text_center()
                                .child(preview.clone())
                        })
                        .scrollable(ScrollbarAxis::Vertical),
                ),
        )
}

fn render_mode_picker(
    draft: &ChatboxDraft,
    language: Language,
    window: &Window,
    cx: &App,
    select: impl Fn(bool, &mut Window, &mut App) + Clone + 'static,
) -> impl IntoElement {
    let (position, animating) = draft.mode_position(Instant::now());
    if animating {
        window.request_animation_frame();
    }

    let disabled = !draft.settings.enabled || draft.saving_code;
    let theme = cx.theme();
    let foreground = theme.foreground;
    let ring = theme.ring;
    let segment_width = px(94.);
    let segment_height = px(26.);
    let inset = px(3.);
    let gap = px(2.);
    let radius = theme.radius;

    h_flex()
        .id("chatbox-mode-picker")
        .relative()
        .flex_none()
        .gap(gap)
        .p(inset)
        .rounded(radius)
        .bg(theme.tab_bar_segmented)
        .when(disabled, |picker| picker.opacity(0.65))
        .child(
            div()
                .absolute()
                .top(inset)
                .left(inset + (segment_width + gap) * position)
                .w(segment_width)
                .h(segment_height)
                .rounded(radius - px(1.))
                .bg(theme.background)
                .shadow_xs(),
        )
        .children(
            [
                (false, keys::CHATBOX_TEXT_MODE),
                (true, keys::CHATBOX_CODE_MODE),
            ]
            .map(|(code_mode, label)| {
                let select = select.clone();
                let unavailable = code_mode && !draft.code_editor_available;
                h_flex()
                    .id(label)
                    .flex_none()
                    .w(segment_width)
                    .h(segment_height)
                    .justify_center()
                    .rounded(radius - px(1.))
                    .border_1()
                    .border_color(theme.transparent)
                    .text_sm()
                    .font_semibold()
                    .text_color(if code_mode == draft.settings.code_mode {
                        foreground
                    } else {
                        theme.muted_foreground
                    })
                    .child(i18n::t(language, label))
                    .when(unavailable, |segment| {
                        segment.opacity(0.55).tooltip(move |window, cx| {
                            Tooltip::new(i18n::t(language, keys::CHATBOX_WEBVIEW2_UNAVAILABLE))
                                .build(window, cx)
                        })
                    })
                    .when(!disabled && !unavailable, |segment| {
                        segment
                            .tab_index(0)
                            .cursor_pointer()
                            .hover(move |style| style.text_color(foreground))
                            .focus(move |style| style.border_color(ring))
                            .on_click(move |_, window, cx| select(code_mode, window, cx))
                    })
                    .when(disabled || unavailable, |segment| {
                        segment.cursor_not_allowed()
                    })
            }),
        )
}

fn prepare_next_input(app: &Entity<FastHeartApp>, window: &mut Window, cx: &mut App) {
    let app = app.downgrade();
    window.defer(cx, move |window, cx| {
        let _ = app.update(cx, |app, cx| {
            if app.next_chatbox_input.is_none() {
                app.next_chatbox_input = Some(new_chatbox_input(
                    &app.state.settings.chatbox.template,
                    window,
                    cx,
                ));
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::{code_to_validate, keys, validate_code, Arc, ChatboxSettings, SaveCodeError};
    use crate::chatbox::{HIGHLIGHT_QUERY, SUPPORTED_STYLE, UNKNOWN_STYLE};
    use gpui_component::highlighter::HighlightTheme;
    use tree_sitter::{Parser, Query, QueryCursor, StreamingIterator};

    #[tokio::test]
    async fn rejects_invalid_source_and_allows_the_next_save() {
        let runtime = tokio::runtime::Handle::current();
        let slot = Arc::default();
        let invalid = "function main() {\n  const value = ;\n}";
        let Err(SaveCodeError::Syntax(diagnostic)) =
            validate_code(&runtime, Arc::clone(&slot), invalid.into()).await
        else {
            panic!("expected a syntax diagnostic");
        };
        let diagnostic = serde_json::to_value(diagnostic).unwrap();
        assert_eq!(diagnostic["line"], 2);
        assert!(diagnostic["message"]
            .as_str()
            .unwrap()
            .contains("SyntaxError"));
        assert!(validate_code(&runtime, slot, "function main() {}".into())
            .await
            .is_ok());
    }

    #[test]
    fn empty_code_resets_to_default_only_when_saving_text_mode() {
        let saved = "function main(ctx) { ctx.send_osc({ path: '/pulse', params: [] }); }";
        let mut settings = ChatboxSettings::default();
        for empty in ["", " \t\n"] {
            settings.code = empty.into();
            settings.code_mode = true;
            assert!(matches!(
                code_to_validate(&mut settings, saved),
                Err(SaveCodeError::Message(keys::CHATBOX_CODE_EMPTY))
            ));
            assert_eq!(settings.code, empty);
            settings.code_mode = false;
            assert!(matches!(code_to_validate(&mut settings, saved), Ok(None)));
            assert_eq!(settings.code, crate::chatbox::default_code());
        }
        settings.code = saved.into();
        assert!(matches!(code_to_validate(&mut settings, saved), Ok(None)));
        assert_eq!(settings.code, saved);
        assert!(matches!(
            code_to_validate(&mut settings, "function main() {}"),
            Ok(Some(code)) if code == saved
        ));
    }

    #[test]
    fn colors_only_unescaped_placeholders() {
        let source = r"{{bpm}} 心率 {{ bpm }} {{bpn}} \{{bpm}} \\{{bpm}} {{bpn}";
        let language = tree_sitter_handlebars::LANGUAGE.into();
        let mut parser = Parser::new();
        parser.set_language(&language).unwrap();
        let tree = parser.parse(source, None).unwrap();
        let query = Query::new(&language, &HIGHLIGHT_QUERY).unwrap();
        let mut cursor = QueryCursor::new();
        let mut captures = cursor.captures(&query, tree.root_node(), source.as_bytes());
        let mut styled = Vec::new();
        while let Some((query_match, index)) = captures.next() {
            let capture = query_match.captures[*index];
            let name = query.capture_names()[capture.index as usize];
            if matches!(name, SUPPORTED_STYLE | UNKNOWN_STYLE) {
                styled.push((&source[capture.node.byte_range()], name));
            }
        }
        assert_eq!(
            styled,
            [
                ("{{bpm}}", SUPPORTED_STYLE),
                ("{{ bpm }}", SUPPORTED_STYLE),
                ("{{bpn}}", UNKNOWN_STYLE),
                ("{{bpm}}", SUPPORTED_STYLE),
            ]
        );
    }

    #[test]
    fn unavailable_variables_have_red_foreground_in_both_default_themes() {
        for theme in [
            HighlightTheme::default_light(),
            HighlightTheme::default_dark(),
        ] {
            let style = theme.style(UNKNOWN_STYLE).unwrap();
            let color = gpui::Rgba::from(style.color.unwrap());
            assert!(color.r > color.g && color.r > color.b);
            assert!(style.underline.is_none());
        }
    }
}
