use std::{num::NonZeroU16, ops::Range, sync::LazyLock};

use handlebars::{template::TemplateElement, Handlebars, RenderError, Template};
use serde::{Deserialize, Serialize};
use serde_json::json;
use tree_sitter::{Parser, Query, QueryCursor, StreamingIterator};

pub const MAX_LENGTH: usize = 144;
const DEFAULT_TEMPLATE: &str = "♡ {{bpm}}";
const TEMPLATE_NAME: &str = "chatbox";
const BPM_VARIABLE: &str = "bpm";
pub(crate) const SUPPORTED_STYLE: &str = "link_text";
pub(crate) const UNKNOWN_STYLE: &str = "variable.special";
pub(crate) static HIGHLIGHT_QUERY: LazyLock<String> = LazyLock::new(highlight_query);
static PLACEHOLDER_QUERY: LazyLock<Query> = LazyLock::new(|| {
    Query::new(&tree_sitter_handlebars::LANGUAGE.into(), &HIGHLIGHT_QUERY)
        .expect("valid chatbox highlight query")
});

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatboxSettings {
    pub enabled: bool,
    pub template: String,
}

impl Default for ChatboxSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            template: DEFAULT_TEMPLATE.into(),
        }
    }
}

pub struct ChatTemplate(Handlebars<'static>);

impl ChatTemplate {
    pub fn compile(source: &str) -> Self {
        let parsed = Template::compile(source)
            .ok()
            .filter(|template| {
                template.elements.iter().all(|element| match element {
                    TemplateElement::RawString(_) => true,
                    TemplateElement::Expression(expression) => {
                        expression.name.as_name() == Some(BPM_VARIABLE)
                            && expression.params.is_empty()
                            && expression.hash.is_empty()
                    }
                    _ => false,
                })
            })
            .unwrap_or_else(|| compile_with_literals(source));
        let mut engine = Handlebars::new();
        engine.set_strict_mode(true);
        engine.register_template(TEMPLATE_NAME, parsed);
        Self(engine)
    }

    pub fn render(&self, bpm: NonZeroU16) -> Result<String, RenderError> {
        let mut message = self
            .0
            .render(TEMPLATE_NAME, &json!({ (BPM_VARIABLE): bpm.get() }))?;
        // Preserve the saved draft, while keeping the wire payload within
        // VRChat's length limit and OSC's null-terminated string format.
        let mut length = 0;
        message.retain(|ch| {
            if ch == '\0' {
                return false;
            }
            length += ch.len_utf16();
            length <= MAX_LENGTH
        });
        Ok(message)
    }
}

pub fn character_count(source: &str) -> usize {
    source.encode_utf16().count()
}

pub(crate) struct ChatboxSyntax {
    parser: Parser,
    cursor: QueryCursor,
}

impl ChatboxSyntax {
    pub(crate) fn new() -> Self {
        let mut parser = Parser::new();
        parser
            .set_language(&tree_sitter_handlebars::LANGUAGE.into())
            .expect("compatible Handlebars grammar");
        Self {
            parser,
            cursor: QueryCursor::new(),
        }
    }

    pub(crate) fn has_unknown_variable(&mut self, source: &str) -> bool {
        source.contains("{{") && self.variables(source, UNKNOWN_STYLE, |_| true)
    }

    fn variables(
        &mut self,
        source: &str,
        style: &str,
        mut found: impl FnMut(Range<usize>) -> bool,
    ) -> bool {
        let Some(tree) = self.parser.parse(source, None) else {
            return false;
        };
        let query = &*PLACEHOLDER_QUERY;
        let style_index = query
            .capture_index_for_name(style)
            .expect("known placeholder style");
        let mut captures = self
            .cursor
            .captures(query, tree.root_node(), source.as_bytes());
        while let Some((matched, index)) = captures.next() {
            let capture = matched.captures[*index];
            if capture.index == style_index && found(capture.node.byte_range()) {
                return true;
            }
        }
        false
    }
}

fn compile_with_literals(source: &str) -> Template {
    // Handlebars renders the supported expressions. Keep surrounding source
    // as literal text so malformed or unavailable expressions survive intact.
    let mut template = Template::default();
    let bpm = Template::compile("{{bpm}}").expect("valid heart-rate placeholder");
    let mut offset = 0;
    ChatboxSyntax::new().variables(source, SUPPORTED_STYLE, |range| {
        if range.start < offset {
            return false;
        }
        template.elements.push(TemplateElement::RawString(
            source[offset..range.start].to_owned(),
        ));
        template.elements.extend(bpm.elements.iter().cloned());
        offset = range.end;
        false
    });
    template
        .elements
        .push(TemplateElement::RawString(source[offset..].to_owned()));
    template
}

pub(crate) fn warm_up() {
    LazyLock::force(&PLACEHOLDER_QUERY);
}

fn highlight_query() -> String {
    let supported = format!(r"^\{{\{{\s*{BPM_VARIABLE}\s*\}}\}}$");
    let escaped = r"(^|[^\\])(?:\\\\)*\\$";
    let complete = r"^\{\{(?:[^{}]*|\{[^{}]*\})\}\}$";
    // Capture plain text so GPUI keeps adjacent highlights as separate runs.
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_repeated_bpm_and_preserves_multiline_text() {
        let template = ChatTemplate::compile("♡ {{bpm}}\n心率 {{ bpm }}");
        let bpm = NonZeroU16::new(82).unwrap();
        assert_eq!(template.render(bpm).unwrap(), "♡ 82\n心率 82");
    }

    #[test]
    fn unavailable_or_unfinished_expressions_are_sent_literally() {
        let bpm = NonZeroU16::new(82).unwrap();
        for (source, expected) in [
            ("♡ {{bpm}} {{ bpn }}", "♡ 82 {{ bpn }}"),
            ("{{bpn}} {{bpm}} {{", "{{bpn}} 82 {{"),
            ("{{#if bpm}}ok{{/if}}", "{{#if bpm}}ok{{/if}}"),
            (r"\{{bpm}}", "{{bpm}}"),
        ] {
            assert_eq!(ChatTemplate::compile(source).render(bpm).unwrap(), expected);
        }
    }

    #[test]
    fn waits_for_the_complete_variable_before_flagging_it() {
        let mut syntax = ChatboxSyntax::new();
        for source in ["{{bpn}}", "{{{bpm}}}", "{{bpn}} {{"] {
            assert!(syntax.has_unknown_variable(source), "{source}");
        }
        for source in [
            "♡ {{",
            "{{bpn",
            "{{bpn}",
            r"\{{bpn}}",
            "{{ bpm }}",
            "plain text",
        ] {
            assert!(!syntax.has_unknown_variable(source), "{source}");
        }
    }

    #[test]
    fn rendered_text_respects_osc_string_and_vrchat_length_limits() {
        let bpm = NonZeroU16::new(82).unwrap();
        let source = format!("{}\0💓tail", "心".repeat(MAX_LENGTH - 1));
        assert_eq!(
            ChatTemplate::compile(&source).render(bpm).unwrap(),
            "心".repeat(MAX_LENGTH - 1)
        );
    }
}
