use std::sync::Arc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, px, rgb, App, AppContext as _, Context, Entity, Focusable as _, InteractiveElement as _,
    ParentElement as _, Render, SharedString, Styled as _, Subscription, Window,
};
use gpui_component::{
    button::{Button, ButtonVariants as _},
    h_flex,
    highlighter::{LanguageConfig, LanguageRegistry},
    input::{InputEvent, InputState},
    switch::Switch,
    v_flex, ActiveTheme as _, ContextModal as _, Disableable as _, Icon, Sizable as _, Theme,
};

use crate::app::FastHeartApp;
use crate::chatbox::{
    self, ChatTemplate, ChatboxSettings, TemplateError, BPM_VARIABLE, MAX_LENGTH,
};
use crate::gui::{osc_editor, osc_modal_description, style_osc_modal, OSC_EDITOR_FONT};
use crate::i18n::{self, keys};

const CHATBOX_HIGHLIGHTER: &str = "osc-chatbox";
const SUPPORTED_STYLE: &str = "link_text";
const UNKNOWN_STYLE: &str = "hint";

pub fn prepare_highlighting() {
    LanguageRegistry::singleton().register(
        CHATBOX_HIGHLIGHTER,
        &LanguageConfig::new(
            CHATBOX_HIGHLIGHTER,
            tree_sitter_handlebars::LANGUAGE.into(),
            vec![],
            &highlight_query(),
            "",
            "",
        ),
    );
    chatbox::warm_up();
}

pub(crate) fn apply_chatbox_highlight_color(cx: &mut App) {
    let theme = Arc::make_mut(&mut Theme::global_mut(cx).highlight_theme);
    theme.style.syntax.hint = Some(
        serde_json::from_str(r##"{"color":"#a13f4b"}"##).expect("valid chatbox highlight color"),
    );
}

pub(crate) fn new_chatbox_input(
    source: String,
    window: &mut Window,
    cx: &mut App,
) -> Entity<InputState> {
    cx.new(|cx| {
        let mut input = InputState::new(window, cx)
            .code_editor(CHATBOX_HIGHLIGHTER)
            .line_number(false)
            .searchable(false)
            .soft_wrap(true)
            .default_value(source);
        // Initialize the parser on this input before it is used in the slide-in.
        let _ = input.render(window, cx);
        input
    })
}

fn highlight_query() -> String {
    let supported = format!(r"^\{{\{{\s*{BPM_VARIABLE}\s*\}}\}}$");
    let escaped = r"(^|[^\\])(?:\\\\)*\\$";
    let complete = r"^\{\{(?:[^{}]*|\{[^{}]*\})\}\}$";
    // Capture normal text as well so GPUI keeps separated variables in
    // separate colored runs.
    let mut query = String::from("(text) @plain\n");
    for (capture, nodes, predicate, complete_only) in [
        (SUPPORTED_STYLE, "(expression)", "#match?", String::new()),
        (
            UNKNOWN_STYLE,
            "[(expression) (raw_expression) (comment) (partial) (ERROR)]",
            "#not-match?",
            format!("(#match? @{UNKNOWN_STYLE} {complete:?})"),
        ),
    ] {
        query.push_str(&format!(
            "((template . {nodes} @{capture})
               {complete_only}
               ({predicate} @{capture} {supported:?}))
             ((template (_) @previous . {nodes} @{capture})
               (#not-match? @previous {escaped:?})
               {complete_only}
               ({predicate} @{capture} {supported:?}))\n"
        ));
    }
    query
}

struct ChatboxDraft {
    enabled: bool,
    source: SharedString,
    length: usize,
    validation: Result<(), TemplateError>,
    _input_changes: Subscription,
}

impl ChatboxDraft {
    fn new(
        settings: ChatboxSettings,
        input: &Entity<InputState>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let input_changes =
            cx.subscribe_in(input, window, move |draft, input, event, window, cx| {
                if !matches!(event, InputEvent::Change) {
                    return;
                }
                let source = input.read(cx).value();
                let length = chatbox::character_count(&source);
                if source == draft.source {
                    return;
                }
                if length > MAX_LENGTH && length >= draft.length {
                    input.update(cx, |input, cx| {
                        input.set_value(draft.source.clone(), window, cx);
                    });
                    return;
                }
                draft.validation = chatbox::check_draft(&source, length);
                draft.length = length;
                draft.source = source;
                cx.notify();
            });
        let length = chatbox::character_count(&settings.template);
        Self {
            enabled: settings.enabled,
            length,
            validation: chatbox::check_draft(&settings.template, length),
            source: settings.template.into(),
            _input_changes: input_changes,
        }
    }
}

impl FastHeartApp {
    pub(crate) fn render_chatbox_button(&self, cx: &mut Context<Self>) -> Button {
        let enabled = self.state.settings.chatbox.enabled;
        let hint = if enabled {
            keys::CHATBOX_ENABLED_HINT
        } else {
            keys::CHATBOX_HINT
        };
        Button::new("configure-osc-chatbox")
            .small()
            .ghost()
            .icon(
                Icon::empty()
                    .path("icons/message-square.svg")
                    .when(enabled, |icon| icon.text_color(rgb(0x54a678))),
            )
            .tooltip(i18n::t(self.lang(), hint).to_owned())
            .disabled(self.state.shutting_down)
            .on_click(cx.listener(|app, _, window, cx| app.open_chatbox_modal(window, cx)))
    }

    fn open_chatbox_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let app = cx.entity();
        let language = self.lang();
        let settings = self.state.settings.chatbox.clone();
        let initially_enabled = settings.enabled;
        let input = self
            .next_chatbox_input
            .take()
            .unwrap_or_else(|| new_chatbox_input(settings.template.clone(), window, cx));
        let input_focus = input.focus_handle(cx);
        let draft = cx.new(|cx| ChatboxDraft::new(settings, &input, window, cx));
        let switch_focus = cx.focus_handle();

        window.open_modal(cx, move |modal, _, cx| {
            let current = draft.read(cx);
            let enabled = current.enabled;
            let theme = cx.theme();
            let length = current.length;
            let issue = current.validation.err();
            let message = issue.and_then(|issue| {
                let key = match issue {
                    TemplateError::Empty => keys::CHATBOX_EMPTY,
                    TemplateError::TooLong => keys::CHATBOX_TOO_LONG,
                    TemplateError::Incomplete => return None,
                    TemplateError::UnknownVariable => keys::CHATBOX_UNAVAILABLE_VARIABLE,
                    TemplateError::Invalid => keys::CHATBOX_INVALID,
                };
                Some(i18n::t(language, key))
            });
            let message_color = match issue {
                Some(TemplateError::UnknownVariable | TemplateError::Invalid) => {
                    rgb(0x866100).into()
                }
                _ => theme.red,
            };
            let switch_draft = draft.clone();
            let switch_input = input.clone();
            let switch_focus_handle = switch_focus.clone();
            let footer_app = app.clone();
            let footer_draft = draft.clone();
            let close_app = app.clone();

            style_osc_modal(modal)
                .title(i18n::t(language, keys::CHATBOX_TITLE).to_owned())
                .child(
                    v_flex()
                        .w_full()
                        .gap_3()
                        .child(osc_modal_description(
                            i18n::t(language, keys::CHATBOX_DESCRIPTION),
                            cx,
                        ))
                        .child(
                            h_flex()
                                .id("chatbox-switch-row")
                                .track_focus(&switch_focus)
                                .items_center()
                                .gap_2()
                                .child(
                                    Switch::new("chatbox-enabled")
                                        .flex_none()
                                        .checked(enabled)
                                        .on_click(move |checked, window, cx| {
                                            switch_draft.update(cx, |draft, cx| {
                                                draft.enabled = *checked;
                                                cx.notify();
                                            });
                                            if *checked {
                                                switch_input.focus_handle(cx).focus(window);
                                            } else {
                                                switch_focus_handle.focus(window);
                                            }
                                        }),
                                )
                                .child(
                                    div()
                                        .text_sm()
                                        .child(i18n::t(language, keys::CHATBOX_ENABLE)),
                                ),
                        )
                        .child(
                            v_flex()
                                .w_full()
                                .gap_1()
                                .child(
                                    div()
                                        .w_full()
                                        .h(px(116.))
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
                                        .text_xs()
                                        .child(
                                            div()
                                                .flex_1()
                                                .text_color(message_color)
                                                .when_some(message, |div, message| {
                                                    div.child(message)
                                                }),
                                        )
                                        .child(
                                            div()
                                                .flex_none()
                                                .text_color(theme.muted_foreground)
                                                .child(format!("{length}/{MAX_LENGTH}")),
                                        ),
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
                            .disabled(issue.is_some())
                            .on_click(move |_, window, cx| {
                                let current = draft.read(cx);
                                let settings = ChatboxSettings {
                                    enabled: current.enabled,
                                    template: current.source.to_string(),
                                };
                                let template = match ChatTemplate::compile(&settings.template) {
                                    Ok(template) => Arc::new(template),
                                    Err(error) => {
                                        draft.update(cx, |draft, cx| {
                                            draft.validation = Err(error);
                                            cx.notify();
                                        });
                                        return;
                                    }
                                };
                                app.update(cx, |app, cx| {
                                    app.save_chatbox(settings, template);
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

fn prepare_next_input(app: &Entity<FastHeartApp>, window: &mut Window, cx: &mut App) {
    let app = app.downgrade();
    window.defer(cx, move |window, cx| {
        let _ = app.update(cx, |app, cx| {
            if app.next_chatbox_input.is_none() {
                let source = app.state.settings.chatbox.template.clone();
                app.next_chatbox_input = Some(new_chatbox_input(source, window, cx));
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::{highlight_query, SUPPORTED_STYLE, UNKNOWN_STYLE};
    use tree_sitter::{Parser, Query, QueryCursor, StreamingIterator};

    #[test]
    fn colors_only_unescaped_placeholders() {
        let source = r"{{bpm}} 心率 {{ bpm }} {{bpn}} \{{bpm}} \\{{bpm}} {{bpn}";
        let language = tree_sitter_handlebars::LANGUAGE.into();
        let mut parser = Parser::new();
        parser.set_language(&language).unwrap();
        let tree = parser.parse(source, None).unwrap();
        let query = Query::new(&language, &highlight_query()).unwrap();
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
}
