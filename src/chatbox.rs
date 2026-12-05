use std::{num::NonZeroU16, ops::Range, sync::LazyLock};

use handlebars::{template::TemplateElement, Handlebars, RenderError, Template};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::json;

pub const MAX_LENGTH: usize = 144;
const DEFAULT_TEMPLATE: &str = "♡ {{bpm}}";
const TEMPLATE_NAME: &str = "chatbox";
pub(crate) const BPM_VARIABLE: &str = "bpm";
static PLACEHOLDER: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\\.|(\{\{([^{}]*)\}\})").expect("valid placeholder pattern"));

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
    Invalid,
}

pub struct ChatTemplate(Handlebars<'static>);

impl ChatTemplate {
    pub fn compile(source: &str) -> Result<Self, TemplateError> {
        if source.trim().is_empty() {
            return Err(TemplateError::Empty);
        }
        if character_count(source) > MAX_LENGTH {
            return Err(TemplateError::TooLong);
        }
        if source.contains('\0') {
            return Err(TemplateError::Invalid);
        }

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
        if !supported || placeholders(source).any(|(_, supported)| !supported) {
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

pub fn warm_up() {
    let _ = ChatTemplate::compile(DEFAULT_TEMPLATE);
}

pub fn placeholders(source: &str) -> impl Iterator<Item = (Range<usize>, bool)> + '_ {
    PLACEHOLDER.captures_iter(source).filter_map(|captures| {
        let token = captures.get(1)?;
        let name = captures.get(2)?;
        Some((token.range(), name.as_str().trim() == BPM_VARIABLE))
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
            Some(TemplateError::Invalid)
        );
        assert_eq!(
            ChatTemplate::compile("{{#if bpm}}ok{{/if}}").err(),
            Some(TemplateError::Invalid)
        );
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
