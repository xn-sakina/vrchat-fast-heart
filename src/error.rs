use thiserror::Error;

#[derive(Debug, Error)]
pub enum UserError {
    #[error("{0}")]
    Message(String),
}

impl UserError {
    pub fn msg(message: impl Into<String>) -> Self {
        Self::Message(message.into())
    }
}
