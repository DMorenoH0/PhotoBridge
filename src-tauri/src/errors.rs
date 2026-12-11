//! Error type shared by commands, backends and the transfer engine.

use serde::{Serialize, Serializer};
use std::fmt;

#[derive(Debug, Clone)]
pub struct AppError {
    pub code: &'static str,
    pub message: String,
    pub detail: Option<String>,
}

impl AppError {
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            detail: None,
        }
    }

    pub fn with_detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    pub fn database(err: impl fmt::Display) -> Self {
        Self::new("database", "The local database operation failed").with_detail(err.to_string())
    }

    pub fn io(err: impl fmt::Display) -> Self {
        Self::new("io", "A file operation failed").with_detail(err.to_string())
    }

    pub fn device(msg: impl Into<String>) -> Self {
        Self::new("device_error", msg)
    }

    pub fn device_not_found(id: &str) -> Self {
        Self::new(
            "device_not_found",
            format!("Device {id} is not connected or is not managed by PhotoBridge"),
        )
    }

    pub fn device_offline(name: &str) -> Self {
        Self::new("device_offline", format!("{name} is no longer connected"))
    }

    pub fn unauthorized(msg: impl Into<String>) -> Self {
        Self::new("unauthorized", msg)
    }

    pub fn unsupported(msg: impl Into<String>) -> Self {
        Self::new("unsupported", msg)
    }

    pub fn invalid(msg: impl Into<String>) -> Self {
        Self::new("invalid_input", msg)
    }

    pub fn integrity(msg: impl Into<String>) -> Self {
        Self::new("integrity", msg)
    }

    pub fn canceled() -> Self {
        Self::new("canceled", "The operation was canceled")
    }

    pub fn backend_unavailable(msg: impl Into<String>) -> Self {
        Self::new("backend_unavailable", msg)
    }

    pub fn internal(msg: impl Into<String>) -> Self {
        Self::new("internal", msg)
    }
}

impl fmt::Display for AppError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "[{}] {}", self.code, self.message)?;
        if let Some(detail) = &self.detail {
            write!(f, ": {detail}")?;
        }
        Ok(())
    }
}

impl std::error::Error for AppError {}

impl Serialize for AppError {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        let mut state = serializer.serialize_struct("AppError", 3)?;
        state.serialize_field("code", self.code)?;
        state.serialize_field("message", &self.message)?;
        state.serialize_field("detail", &self.detail)?;
        state.end()
    }
}

impl From<std::io::Error> for AppError {
    fn from(value: std::io::Error) -> Self {
        AppError::io(value)
    }
}

impl From<rusqlite::Error> for AppError {
    fn from(value: rusqlite::Error) -> Self {
        AppError::database(value)
    }
}

impl From<serde_json::Error> for AppError {
    fn from(value: serde_json::Error) -> Self {
        AppError::internal(format!("JSON error: {value}"))
    }
}

impl From<serde_json::Value> for AppError {
    fn from(value: serde_json::Value) -> Self {
        AppError::internal(value.to_string())
    }
}

impl From<tauri::Error> for AppError {
    fn from(value: tauri::Error) -> Self {
        AppError::internal(format!("Tauri error: {value}"))
    }
}

impl From<windows::core::Error> for AppError {
    fn from(value: windows::core::Error) -> Self {
        AppError::device(format!("Windows API error: {value}"))
    }
}

impl From<tokio::task::JoinError> for AppError {
    fn from(value: tokio::task::JoinError) -> Self {
        AppError::internal(format!("Task error: {value}"))
    }
}

pub type AppResult<T> = Result<T, AppError>;
