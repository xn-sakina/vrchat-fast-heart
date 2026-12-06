use std::{
    num::NonZeroU16,
    ops::Range,
    sync::{Arc, LazyLock},
    time::{Duration, Instant},
};

use handlebars::{template::TemplateElement, Handlebars, RenderError, Template};
use rquickjs::{Array, CatchResultExt, Context, Function, Object, Runtime};
use serde::{Deserialize, Serialize};
use serde_json::json;
use tree_sitter::{Parser, Query, QueryCursor, StreamingIterator};

use crate::heart_rate::HeartRateSnapshot;

pub const MAX_LENGTH: usize = 144;
pub(crate) const MAX_CODE_BYTES: usize = 32 * 1024;
const SCRIPT_TIME_LIMIT: Duration = Duration::from_millis(50);
const SCRIPT_MEMORY_LIMIT: usize = 8 * 1024 * 1024;
const SCRIPT_STACK_LIMIT: usize = 256 * 1024;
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
    #[serde(default)]
    pub code_mode: bool,
    #[serde(default = "default_code")]
    pub code: String,
}

impl Default for ChatboxSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            template: DEFAULT_TEMPLATE.into(),
            code_mode: false,
            code: default_code(),
        }
    }
}

fn default_code() -> String {
    include_str!("chatbox_default.js").to_owned()
}

pub(crate) enum ChatboxProgram {
    Template(Box<ChatTemplate>),
    Code(Arc<str>),
}

impl ChatboxProgram {
    pub(crate) fn from_settings(settings: &ChatboxSettings) -> Option<Arc<Self>> {
        settings.enabled.then(|| {
            Arc::new(if settings.code_mode {
                Self::Code(Arc::from(settings.code.as_str()))
            } else {
                Self::Template(Box::new(ChatTemplate::compile(&settings.template)))
            })
        })
    }

    pub(crate) async fn render(
        &self,
        bpm: NonZeroU16,
        snapshot: HeartRateSnapshot,
    ) -> anyhow::Result<String> {
        match self {
            Self::Template(template) => Ok(template.render(bpm)?),
            Self::Code(source) => {
                let source = source.clone();
                tokio::task::spawn_blocking(move || {
                    render_code(&source, bpm.get(), snapshot.bpm_history())
                })
                .await?
            }
        }
    }
}

fn render_code(source: &str, bpm: u16, bpm_history: &[u16]) -> anyhow::Result<String> {
    anyhow::ensure!(
        source.len() <= MAX_CODE_BYTES,
        "JavaScript source exceeds 32 KiB"
    );
    let runtime = Runtime::new()?;
    runtime.set_memory_limit(SCRIPT_MEMORY_LIMIT);
    runtime.set_max_stack_size(SCRIPT_STACK_LIMIT);
    let context = Context::full(&runtime)?;
    let deadline = Instant::now() + SCRIPT_TIME_LIMIT;
    runtime.set_interrupt_handler(Some(Box::new(move || Instant::now() >= deadline)));

    let output = context.with(|ctx| {
        let result = (|| {
            let render: Function = ctx.eval(format!("{source}\n;render"))?;
            let inputs = Object::new(ctx.clone())?;
            let history = Array::new(ctx.clone())?;
            for (index, &sample) in bpm_history.iter().enumerate() {
                history.set(index, sample)?;
            }
            inputs.set("bpm", bpm)?;
            inputs.set("bpm_history", history)?;
            render.call::<_, String>((inputs,))
        })();
        result.catch(&ctx).map_err(|error| {
            anyhow::Error::msg(error.to_string().chars().take(512).collect::<String>())
        })
    });
    anyhow::ensure!(Instant::now() < deadline, "JavaScript execution timed out");
    output.map(limit_message)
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
        self.0
            .render(TEMPLATE_NAME, &json!({ (BPM_VARIABLE): bpm.get() }))
            .map(limit_message)
    }
}

fn limit_message(mut message: String) -> String {
    // Keep the wire payload within VRChat's length limit and OSC's string format.
    let mut length = 0;
    message.retain(|ch| {
        if ch == '\0' {
            return false;
        }
        length += ch.len_utf16();
        length <= MAX_LENGTH
    });
    message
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

    #[test]
    fn legacy_chatbox_settings_keep_template_mode_and_get_default_code() {
        let settings: ChatboxSettings =
            serde_json::from_str(r#"{"enabled":true,"template":"BPM {{bpm}}"}"#).unwrap();
        assert!(settings.enabled);
        assert!(!settings.code_mode);
        assert_eq!(settings.template, "BPM {{bpm}}");
        assert_eq!(settings.code, include_str!("chatbox_default.js"));
    }

    #[test]
    fn default_code_handles_ranges_random_options_and_recent_trends() {
        let cases: &[(u16, &[u16], f64, &str)] = &[
            (69, &[69], 0.0, "♡ 69"),
            (70, &[68, 69, 70], 0.0, "❤️ 70↑"),
            (79, &[81, 80, 79], 0.0, "❤️ 79↓"),
            (80, &[76, 79, 79, 80], 0.0, "💕 80 💕"),
            (99, &[101, 98, 99], 0.0, "💕 99 💕"),
            (100, &[98, 99, 100], 0.0, "❤️❤️❤️ 100↑ ❤️❤️❤️"),
            (149, &[149], 0.9, "💕💕💕 149 💕💕💕"),
            (150, &[148, 149, 150], 0.0, "❤️❤️❤️❤️ 150↑ ❤️❤️❤️❤️"),
            (150, &[150], 0.5, "💕💕💕💕 150 💕💕💕💕"),
            (150, &[152, 151, 150], 0.9, "LOVE ❤️ 150↓ ❤️ LOVE"),
        ];
        for &(bpm, history, random, expected) in cases {
            let source = format!("Math.random = () => {random};\n{}", default_code());
            assert_eq!(render_code(&source, bpm, history).unwrap(), expected);
        }
    }

    #[test]
    fn code_return_value_is_bounded_and_execution_can_be_interrupted() {
        let oversized = r#"function render() { return "a".repeat(143) + "\0💓tail"; }"#;
        assert_eq!(render_code(oversized, 82, &[82]).unwrap(), "a".repeat(143));
        assert!(render_code("function render() { return 82; }", 82, &[82]).is_err());
        let error = render_code("function render() { while (true) {} }", 82, &[82]).unwrap_err();
        assert_eq!(error.to_string(), "JavaScript execution timed out");
    }
}
