use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, px, App, AppContext as _, Context, Entity, Focusable as _, InteractiveElement as _,
    IntoElement, ParentElement as _, Render, Styled as _, Subscription, Window,
};
use gpui_component::{
    button::{Button, ButtonVariants as _},
    h_flex,
    highlighter::{LanguageConfig, LanguageRegistry},
    input::{InputEvent, InputState},
    switch::Switch,
    v_flex, ActiveTheme as _, ContextModal as _, Disableable as _, Icon, Sizable as _,
    StyledExt as _,
};

use crate::app::FastHeartApp;
use crate::chatbox::{
    self, ChatboxSettings, ChatboxSyntax, HIGHLIGHT_QUERY, MAX_CODE_BYTES, MAX_LENGTH,
};
use crate::gui::{osc_editor, osc_modal_description, style_osc_modal, OSC_EDITOR_FONT};
use crate::heart_rate::BPM_HISTORY_LENGTH;
use crate::i18n::{self, keys};

const CHATBOX_HIGHLIGHTER: &str = "osc-chatbox";
const CODE_HIGHLIGHTER: &str = "osc-chatbox-javascript";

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
    LanguageRegistry::singleton().register(
        CODE_HIGHLIGHTER,
        &LanguageConfig::new(
            CODE_HIGHLIGHTER,
            tree_sitter_javascript::LANGUAGE.into(),
            vec![],
            tree_sitter_javascript::HIGHLIGHT_QUERY,
            "",
            tree_sitter_javascript::LOCALS_QUERY,
        ),
    );
    chatbox::warm_up();
}

pub(crate) struct ChatboxInputs {
    template: Entity<InputState>,
    code: Entity<InputState>,
}

impl ChatboxInputs {
    pub(crate) fn new(settings: &ChatboxSettings, window: &mut Window, cx: &mut App) -> Self {
        Self {
            template: new_chatbox_input(&settings.template, false, window, cx),
            code: new_chatbox_input(&settings.code, true, window, cx),
        }
    }

    fn active(&self, code_mode: bool) -> &Entity<InputState> {
        if code_mode {
            &self.code
        } else {
            &self.template
        }
    }
}

fn new_chatbox_input(
    source: &str,
    code_mode: bool,
    window: &mut Window,
    cx: &mut App,
) -> Entity<InputState> {
    let highlighter = if code_mode {
        CODE_HIGHLIGHTER
    } else {
        CHATBOX_HIGHLIGHTER
    };
    cx.new(|cx| {
        let mut input = InputState::new(window, cx)
            .code_editor(highlighter)
            .line_number(code_mode)
            .searchable(false)
            .soft_wrap(true)
            .default_value(source.to_owned());
        // Initialize the parser on this input before it is used in the slide-in.
        let _ = input.render(window, cx);
        input
    })
}

struct ChatboxDraft {
    settings: ChatboxSettings,
    template_length: usize,
    unknown_variable: bool,
    syntax: ChatboxSyntax,
    _input_changes: [Subscription; 2],
}

impl ChatboxDraft {
    fn new(
        settings: ChatboxSettings,
        inputs: &ChatboxInputs,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let template_changes = cx.subscribe_in(
            &inputs.template,
            window,
            move |draft, input, event, window, cx| {
                if !matches!(event, InputEvent::Change) {
                    return;
                }
                let source = input.read(cx).value();
                let length = chatbox::character_count(&source);
                if source.as_ref() == draft.settings.template {
                    return;
                }
                if length > MAX_LENGTH && length >= draft.template_length {
                    input.update(cx, |input, cx| {
                        input.set_value(draft.settings.template.clone(), window, cx);
                    });
                    return;
                }
                draft.unknown_variable = draft.syntax.has_unknown_variable(&source);
                draft.template_length = length;
                draft.settings.template = source.to_string();
                cx.notify();
            },
        );
        let code_changes = cx.subscribe(&inputs.code, |draft, input, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                draft.settings.code = input.read(cx).value().to_string();
                cx.notify();
            }
        });
        let template_length = chatbox::character_count(&settings.template);
        let mut syntax = ChatboxSyntax::new();
        Self {
            unknown_variable: syntax.has_unknown_variable(&settings.template),
            syntax,
            settings,
            template_length,
            _input_changes: [template_changes, code_changes],
        }
    }
}

impl FastHeartApp {
    pub(crate) fn render_chatbox_button(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let enabled = self.state.settings.chatbox.enabled;
        let hint = if enabled {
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
                        .bg(cx.theme().green),
                )
            })
    }

    fn open_chatbox_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let app = cx.entity();
        let language = self.lang();
        let settings = self.state.settings.chatbox.clone();
        let initially_enabled = settings.enabled;
        let inputs = self
            .next_chatbox_inputs
            .take()
            .unwrap_or_else(|| ChatboxInputs::new(&settings, window, cx));
        let input_focus = inputs.active(settings.code_mode).focus_handle(cx);
        let draft = cx.new(|cx| ChatboxDraft::new(settings, &inputs, window, cx));
        let switch_focus = cx.focus_handle();

        window.open_modal(cx, move |modal, _, cx| {
            let current = draft.read(cx);
            let enabled = current.settings.enabled;
            let code_mode = current.settings.code_mode;
            let input = inputs.active(code_mode).clone();
            let theme = cx.theme();
            let length = current.template_length;
            let source = if code_mode {
                &current.settings.code
            } else {
                &current.settings.template
            };
            let empty = source.trim().is_empty();
            let code_too_long = code_mode && source.len() > MAX_CODE_BYTES;
            let message = if code_mode && empty {
                Some((keys::CHATBOX_CODE_EMPTY, theme.red))
            } else if empty {
                Some((keys::CHATBOX_EMPTY, theme.red))
            } else if code_too_long {
                Some((keys::CHATBOX_CODE_TOO_LONG, theme.red))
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
            let footer_app = app.clone();
            let footer_draft = draft.clone();
            let close_app = app.clone();

            style_osc_modal(modal)
                .title(i18n::t(language, keys::CHATBOX_TITLE).to_owned())
                .child(
                    v_flex()
                        .w_full()
                        .gap_3()
                        // Together with the modal's footer gap, this mirrors the description spacing.
                        .pb_3()
                        .child(osc_modal_description(
                            i18n::t(language, keys::CHATBOX_DESCRIPTION),
                            cx,
                        ))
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
                                                draft.settings.enabled = *checked;
                                                cx.notify();
                                            });
                                            if *checked {
                                                switch_input.focus_handle(cx).focus(window);
                                            } else {
                                                switch_focus_handle.focus(window);
                                            }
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
                                            i18n::t(
                                                language,
                                                if code_mode {
                                                    keys::CHATBOX_CODE
                                                } else {
                                                    keys::CHATBOX_TEXT
                                                },
                                            ),
                                            cx,
                                        ))
                                        .child(
                                            Switch::new("chatbox-code-mode")
                                                .checked(code_mode)
                                                .label(i18n::t(language, keys::CHATBOX_CODE_MODE))
                                                .disabled(!enabled)
                                                .on_click(move |checked, _, cx| {
                                                    mode_draft.update(cx, |draft, cx| {
                                                        draft.settings.code_mode = *checked;
                                                        cx.notify();
                                                    });
                                                }),
                                        ),
                                )
                                .when(code_mode, |field| {
                                    field.child(
                                        div().text_sm().text_color(theme.muted_foreground).child(
                                            i18n::tf(
                                                language,
                                                keys::CHATBOX_CODE_HINT,
                                                &[
                                                    ("count", BPM_HISTORY_LENGTH.to_string()),
                                                    ("limit", MAX_LENGTH.to_string()),
                                                ],
                                            ),
                                        ),
                                    )
                                })
                                .child(
                                    div()
                                        .w_full()
                                        .h(px(if code_mode { 245. } else { 121. }))
                                        .flex_none()
                                        .font_family(OSC_EDITOR_FONT)
                                        .text_sm()
                                        .line_height(px(19.))
                                        .relative()
                                        .child(
                                            osc_editor(&input)
                                                .line_height(px(19.))
                                                .disabled(!enabled)
                                                .tab_index(if enabled { 0 } else { -1 }),
                                        )
                                        .when(!enabled, |div| {
                                            div.child(
                                                gpui::div()
                                                    .absolute()
                                                    .inset_0()
                                                    .occlude()
                                                    .cursor_not_allowed(),
                                            )
                                        }),
                                )
                                .child(
                                    h_flex()
                                        .h(px(20.))
                                        .items_center()
                                        .justify_between()
                                        .gap_2()
                                        .text_sm()
                                        .child(div().flex_1().when_some(
                                            message,
                                            |div, (key, color)| {
                                                div.text_color(color).child(i18n::t(language, key))
                                            },
                                        ))
                                        .when(!code_mode, |row| {
                                            row.child(
                                                div()
                                                    .flex_none()
                                                    .text_color(theme.muted_foreground)
                                                    .child(format!("{length}/{MAX_LENGTH}")),
                                            )
                                        }),
                                ),
                        ),
                )
                .footer(move |_, _, _, _| {
                    let app = footer_app.clone();
                    let cancel_app = app.clone();
                    let draft = footer_draft.clone();
                    vec![
                        Button::new("cancel-osc-chatbox")
                            .label(i18n::t(language, keys::CHATBOX_CANCEL))
                            .on_click(move |_, window, cx| {
                                window.close_modal(cx);
                                prepare_next_input(&cancel_app, window, cx);
                            }),
                        Button::new("save-osc-chatbox")
                            .primary()
                            .label(i18n::t(language, keys::CHATBOX_SAVE))
                            .disabled(empty || code_too_long)
                            .on_click(move |_, window, cx| {
                                let settings = draft.read(cx).settings.clone();
                                app.update(cx, |app, cx| {
                                    app.save_chatbox(settings);
                                    cx.notify();
                                });
                                window.close_modal(cx);
                                prepare_next_input(&app, window, cx);
                            }),
                    ]
                })
                .on_ok(|_, _, _| false)
                .on_close(move |_, window, cx| prepare_next_input(&close_app, window, cx))
        });

        if initially_enabled {
            input_focus.focus(window);
        }
    }
}

fn field_label(label: &str, cx: &App) -> gpui::Div {
    div()
        .text_sm()
        .font_semibold()
        .text_color(cx.theme().foreground)
        .child(label.to_owned())
}

fn prepare_next_input(app: &Entity<FastHeartApp>, window: &mut Window, cx: &mut App) {
    let app = app.downgrade();
    window.defer(cx, move |window, cx| {
        let _ = app.update(cx, |app, cx| {
            if app.next_chatbox_inputs.is_none() {
                app.next_chatbox_inputs =
                    Some(ChatboxInputs::new(&app.state.settings.chatbox, window, cx));
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::{prepare_highlighting, CODE_HIGHLIGHTER};
    use crate::chatbox::{HIGHLIGHT_QUERY, SUPPORTED_STYLE, UNKNOWN_STYLE};
    use gpui_component::highlighter::{HighlightTheme, LanguageRegistry};
    use tree_sitter::{Parser, Query, QueryCursor, StreamingIterator};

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

    #[test]
    fn code_mode_registers_javascript_highlighting_for_the_default_script() {
        prepare_highlighting();
        let config = LanguageRegistry::singleton()
            .language(CODE_HIGHLIGHTER)
            .unwrap();
        let source = include_str!("chatbox_default.js");
        let mut parser = Parser::new();
        parser.set_language(&config.language).unwrap();
        let tree = parser.parse(source, None).unwrap();
        assert!(!tree.root_node().has_error());
        let query = Query::new(
            &config.language,
            &format!("{}{}", config.locals, config.highlights),
        )
        .unwrap();
        let mut cursor = QueryCursor::new();
        let mut captures = cursor.captures(&query, tree.root_node(), source.as_bytes());
        let mut styled = Vec::new();
        while let Some((matched, index)) = captures.next() {
            let capture = matched.captures[*index];
            styled.push((
                &source[capture.node.byte_range()],
                query.capture_names()[capture.index as usize],
            ));
        }
        assert!(styled.contains(&("return", "keyword")));
        assert!(styled.contains(&("\"↑\"", "string")));
    }
}
