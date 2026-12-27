use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Structured error codes returned across the typed Rust IPC bridge.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum BridgeErrorCode {
    InvalidParams,
    Unauthorized,
    SecurityViolation,
    UnknownMethod,
    Conflict,
    NotFound,
    Timeout,
    Cancelled,
    Unavailable,
    Internal,
}

#[derive(Debug, Error)]
#[error("{message}")]
pub struct BridgeError {
    pub code: BridgeErrorCode,
    pub message: String,
}

impl BridgeError {
    pub fn new(code: BridgeErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }

    pub fn invalid_params(msg: impl Into<String>) -> Self {
        Self::new(BridgeErrorCode::InvalidParams, msg)
    }

    pub fn unauthorized(msg: impl Into<String>) -> Self {
        Self::new(BridgeErrorCode::Unauthorized, msg)
    }

    pub fn security(msg: impl Into<String>) -> Self {
        Self::new(BridgeErrorCode::SecurityViolation, msg)
    }

    pub fn unknown_method(method: &str) -> Self {
        Self::new(
            BridgeErrorCode::UnknownMethod,
            format!("unknown bridge method: {method}"),
        )
    }

    pub fn conflict(msg: impl Into<String>) -> Self {
        Self::new(BridgeErrorCode::Conflict, msg)
    }

    pub fn timeout(msg: impl Into<String>) -> Self {
        Self::new(BridgeErrorCode::Timeout, msg)
    }

    pub fn cancelled(msg: impl Into<String>) -> Self {
        Self::new(BridgeErrorCode::Cancelled, msg)
    }

    pub fn internal(msg: impl Into<String>) -> Self {
        Self::new(BridgeErrorCode::Internal, msg)
    }

    /// Classifies an untyped `anyhow::Error` into the most accurate structured code.
    pub fn classify(err: anyhow::Error) -> Self {
        let raw_msg = err.to_string();
        let lower = raw_msg.to_ascii_lowercase();
        let msg = zenkai_core::security::redact_secrets(&raw_msg);
        let code = if lower.contains("unknown bridge method") {
            BridgeErrorCode::UnknownMethod
        } else if lower.contains("unauthorized") || lower.contains("denied") {
            BridgeErrorCode::Unauthorized
        } else if lower.contains("disallowed")
            || lower.contains("blocked")
            || lower.contains("escapes allowed root")
            || lower.contains("ssrf")
            || lower.contains("unsafe")
            || lower.contains("traversal")
            || lower.contains("cannot target system")
            || lower.contains("cannot target sensitive")
            || lower.contains("cannot target windows system")
            || lower.contains("invalid api path")
        {
            BridgeErrorCode::SecurityViolation
        } else if lower.contains("missing ")
            || lower.contains("invalid ")
            || lower.contains("empty ")
            || lower.contains("must be")
            || lower.contains("cannot be empty")
        {
            BridgeErrorCode::InvalidParams
        } else if lower.contains("already active")
            || lower.contains("already in progress")
            || lower.contains("duplicate ")
        {
            BridgeErrorCode::Conflict
        } else if lower.contains("cancelled") {
            BridgeErrorCode::Cancelled
        } else if lower.contains("timed out") || lower.contains("timeout") {
            BridgeErrorCode::Timeout
        } else if lower.contains("not loaded") || lower.contains("not available") {
            BridgeErrorCode::Unavailable
        } else {
            BridgeErrorCode::Internal
        };
        Self { code, message: msg }
    }
}
