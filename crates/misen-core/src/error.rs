use thiserror::Error;

#[derive(Debug, Error)]
pub enum MisenError {
    #[error("{line}:{col}: {message}{}", hint.as_ref().map(|h| format!("\n  hint: {h}")).unwrap_or_default())]
    Syntax {
        line: usize,
        col: usize,
        message: String,
        hint: Option<String>,
    },

    #[error("semantic error: {message}{}", hint.as_ref().map(|h| format!("\n  hint: {h}")).unwrap_or_default())]
    Semantic {
        message: String,
        hint: Option<String>,
    },

    #[error("missing {kind} asset '{id}'{}", suggestion.as_ref().map(|s| format!("; did you mean '{s}'?")).unwrap_or_default())]
    MissingAsset {
        kind: &'static str,
        id: String,
        suggestion: Option<String>,
    },

    #[error("render error: {0}")]
    Render(String),

    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
}

impl MisenError {
    pub fn exit_code(&self) -> i32 {
        match self {
            Self::Syntax { .. } | Self::Semantic { .. } => 2,
            Self::MissingAsset { .. } => 3,
            Self::Render(_) | Self::Io(_) => 4,
        }
    }
}
