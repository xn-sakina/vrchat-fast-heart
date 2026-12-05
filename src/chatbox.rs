use std::{num::NonZeroU16, sync::LazyLock};

use handlebars::{template::TemplateElement, Handlebars, RenderError, Template};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::json;

pub const MAX_LENGTH: usize = 144;
const DEFAULT_TEMPLATE: &str = "♡ {{bpm}}";
const TEMPLATE_NAME: &str = "chatbox";
pub(crate) const BPM_VARIABLE: &str = "bpm";
static TEMPLATE_TOKEN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\\(?s:.)|(\{\{\{[^{}]*\}\}\}|\{\{([^{}]*)\}\})|(\{\{)")
        .expect("valid template token pattern")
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

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TemplateError {
    Empty,
    TooLong,
    Incomplete,
    UnknownVariable,
    Invalid,
}

pub struct ChatTemplate(Handlebars<'static>);

impl ChatTemplate {
    pub fn compile(source: &str) -> Result<Self, TemplateError> {
        check_draft(source, character_count(source))?;

        let parsed = Template::compile(source).map_err(|_| TemplateError::Invalid)?;
        let supported = parsed.elements.iter().all(|element| match element {
            TemplateElement::RawString(_) => true,
            TemplateElement::Expression(expression) => {
                expression.name.as_name() == Some(BPM_VARIABLE)
                    && expression.params.is_empty()
                    && expression.hash.is_empty()
            }
            _ => false,
        });
        if !supported {
            return Err(TemplateError::Invalid);
        }

        let mut engine = Handlebars::new();
        engine.set_strict_mode(true);
        engine.register_template(TEMPLATE_NAME, parsed);
        Ok(Self(engine))
    }

    pub fn render(&self, bpm: NonZeroU16) -> Result<String, RenderError> {
        self.0
            .render(TEMPLATE_NAME, &json!({ (BPM_VARIABLE): bpm.get() }))
    }
}

pub fn character_count(source: &str) -> usize {
    source.encode_utf16().count()
}

pub(crate) fn check_draft(source: &str, length: usize) -> Result<(), TemplateError> {
    if length > MAX_LENGTH {
        return Err(TemplateError::TooLong);
    }
    if source.trim().is_empty() {
        return Err(TemplateError::Empty);
    }
    if source.contains('\0') {
        return Err(TemplateError::Invalid);
    }

    let mut incomplete = false;
    for captures in TEMPLATE_TOKEN.captures_iter(source) {
        if captures.get(1).is_some() && !is_bpm(captures.get(2)) {
            return Err(TemplateError::UnknownVariable);
        }
        incomplete |= captures.get(3).is_some();
    }
    if incomplete {
        Err(TemplateError::Incomplete)
    } else {
        Ok(())
    }
}

pub(crate) fn warm_up() {
    LazyLock::force(&TEMPLATE_TOKEN);
}

fn is_bpm(name: Option<regex::Match<'_>>) -> bool {
    name.is_some_and(|name| name.as_str().trim() == BPM_VARIABLE)
}

#[cfg(test)]
fn placeholders(source: &str) -> impl Iterator<Item = (std::ops::Range<usize>, bool)> + '_ {
    TEMPLATE_TOKEN.captures_iter(source).filter_map(|captures| {
        let token = captures.get(1)?;
        Some((token.range(), is_bpm(captures.get(2))))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_repeated_bpm_and_preserves_multiline_text() {
        let template = ChatTemplate::compile("♡ {{bpm}}\n心率 {{ bpm }}").unwrap();
        let bpm = NonZeroU16::new(82).unwrap();
        assert_eq!(template.render(bpm).unwrap(), "♡ 82\n心率 82");
    }

    #[test]
    fn distinguishes_supported_and_unknown_variables() {
        let source = "♡ {{bpm}} {{bpn}}";
        let tokens = placeholders(source)
            .map(|(range, valid)| (&source[range], valid))
            .collect::<Vec<_>>();
        assert_eq!(tokens, [("{{bpm}}", true), ("{{bpn}}", false)]);
        assert_eq!(
            ChatTemplate::compile(source).err(),
            Some(TemplateError::UnknownVariable)
        );
        assert_eq!(
            ChatTemplate::compile("{{#if bpm}}ok{{/if}}").err(),
            Some(TemplateError::UnknownVariable)
        );
    }

    #[test]
    fn waits_for_the_complete_variable_before_flagging_it() {
        for source in ["♡ {{", "{{b", "{{bpn", "{{bpn}"] {
            assert_eq!(
                check_draft(source, character_count(source)),
                Err(TemplateError::Incomplete)
            );
        }
        for source in ["{{bpn}}", "{{}}", "{{{bpm}}}", "{{bpn}} {{"] {
            assert_eq!(
                check_draft(source, character_count(source)),
                Err(TemplateError::UnknownVariable)
            );
        }
        for source in [r"\{{bpn}}", "{{ bpm }}", "plain text"] {
            assert!(check_draft(source, character_count(source)).is_ok());
        }
    }
    #[test]
    fn rejects_empty_or_oversized_templates() {
        assert_eq!(
            ChatTemplate::compile(" \n").err(),
            Some(TemplateError::Empty)
        );
        assert!(ChatTemplate::compile(&"心".repeat(MAX_LENGTH)).is_ok());
        assert!(ChatTemplate::compile(&"❤️".repeat(MAX_LENGTH / 2)).is_ok());
        assert_eq!(
            ChatTemplate::compile(&"💓".repeat(MAX_LENGTH / 2 + 1)).err(),
            Some(TemplateError::TooLong)
        );
    }
}
