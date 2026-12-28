//! JSON API for the interface.
mod preview;
mod settings;
mod share;
mod tasks;
mod workspace;

use crate::App;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::{Json, Router};
use serde_json::{json, Value};
use std::sync::Arc;

type S = State<Arc<App>>;
type R = Result<Json<Value>, Fail>;

/// An error with a message the user can act on.
pub struct Fail(pub StatusCode, pub String);

impl IntoResponse for Fail {
    fn into_response(self) -> Response {
        (self.0, Json(json!({"error": self.1}))).into_response()
    }
}

impl<E: Into<anyhow::Error>> From<E> for Fail {
    fn from(e: E) -> Self {
        Fail(StatusCode::BAD_REQUEST, format!("{:#}", e.into()))
    }
}

fn fail<T>(text: String) -> Result<T, Fail> {
    Err(Fail(StatusCode::BAD_REQUEST, text))
}

fn ok() -> R {
    Ok(Json(json!({"ok": true})))
}

pub fn router() -> Router<Arc<App>> {
    settings::router()
        .merge(tasks::router())
        .merge(workspace::router())
        .merge(preview::router())
        .merge(share::router())
}
