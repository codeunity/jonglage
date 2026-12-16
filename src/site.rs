use crate::relay;
use axum::{
    Json, Router,
    body::Body,
    extract::{Query, Request, State as AppState, WebSocketUpgrade},
    http::{HeaderMap, HeaderValue, StatusCode, Uri, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::get,
};
use serde::{Deserialize, Serialize};
use std::{io, net::SocketAddrV4, path::PathBuf, sync::Arc};
use tokio::{fs::File, io::AsyncReadExt};
use tokio_util::io::ReaderStream;

#[derive(Clone, Serialize)]
pub struct Pairing {
    pub token: String,
    pub url: Option<String>,
    pub qr: Option<String>,
}

#[derive(Clone)]
pub struct State {
    pub pairing: Pairing,
    hosts: Vec<String>,
    phone: bool,
    public: PathBuf,
    relay: relay::Relay,
}

impl State {
    pub fn laptop(port: u16, token: String) -> io::Result<Self> {
        Ok(Self {
            pairing: Pairing {
                token,
                url: None,
                qr: None,
            },
            hosts: vec![format!("localhost:{port}"), format!("127.0.0.1:{port}")],
            phone: false,
            public: std::fs::canonicalize("public")?,
            relay: relay::Relay::default(),
        })
    }

    pub fn for_phone(&self, host: SocketAddrV4) -> Self {
        Self {
            phone: true,
            hosts: vec![host.to_string()],
            ..self.clone()
        }
    }
}

pub fn router(state: State) -> Router {
    let app = Arc::new(state);
    Router::new()
        .route("/ws", get(upgrade))
        .fallback(get(file))
        .layer(middleware::from_fn_with_state(app.clone(), guard))
        .with_state(app)
}

// HTTP/2 places the authority in the URI instead of the Host header.
fn host<'a>(uri: &'a Uri, headers: &'a HeaderMap) -> Option<&'a str> {
    let mut values = headers.get_all(header::HOST).iter();
    let authority = uri.authority().map(|s| s.as_str());
    if let Some(first) = values.next() {
        let host = first.to_str().ok()?;
        if values.next().is_some() || authority.is_some_and(|a| a != host) {
            return None;
        }
        return Some(host);
    }
    authority
}

async fn guard(AppState(state): AppState<Arc<State>>, req: Request, next: Next) -> Response {
    let scoreboard = !state.phone && matches!(req.uri().path(), "/" | "/index.html");
    let mut res = if host(req.uri(), req.headers())
        .is_some_and(|host| state.hosts.iter().any(|h| h == host))
    {
        next.run(req).await
    } else {
        StatusCode::FORBIDDEN.into_response()
    };
    let headers = res.headers_mut();
    headers
        .entry(header::CACHE_CONTROL)
        .or_insert(HeaderValue::from_static("no-store"));
    headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    headers.insert(
        "cross-origin-resource-policy",
        HeaderValue::from_static("same-origin"),
    );
    headers.insert(
        "permissions-policy",
        HeaderValue::from_static(if scoreboard {
            "camera=(self), microphone=(self), speaker-selection=(self)"
        } else {
            "camera=(self), microphone=(), speaker-selection=()"
        }),
    );
    res
}

fn media_type(path: &str) -> Option<&'static str> {
    let valid = |c: u8| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_');
    let mut parts = path.rsplit('/');
    let name = parts.next()?;
    if !name.bytes().next().is_some_and(valid)
        || !name.bytes().all(|c| valid(c) || c == b'.')
        || !parts.all(|p| !p.is_empty() && p.bytes().all(valid))
    {
        return None;
    }
    Some(match name.rsplit_once('.')?.1 {
        "html" => "text/html; charset=utf-8",
        "txt" => "text/plain; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "wasm" => "application/wasm",
        "task" => "application/octet-stream",
        "mp3" => "audio/mpeg",
        "css" => "text/css; charset=utf-8",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "webp" => "image/webp",
        "jpg" => "image/jpeg",
        "ico" => "image/x-icon",
        "woff2" => "font/woff2",
        _ => return None,
    })
}

async fn file(AppState(state): AppState<Arc<State>>, uri: Uri) -> Result<Response, StatusCode> {
    let missing = StatusCode::NOT_FOUND;
    let path = match uri.path() {
        "/api/pair" if !state.phone => return Ok(Json(&state.pairing).into_response()),
        "/api/replay" if !state.phone => return replay().await,
        "/" if state.phone => "phone.html",
        "/" => "index.html",
        p => p.strip_prefix('/').ok_or(missing)?,
    };
    let kind = media_type(path).ok_or(missing)?;
    if state.phone && path.ends_with(".html") && path != "phone.html" {
        return Err(missing);
    }
    let full = tokio::fs::canonicalize(state.public.join(path))
        .await
        .map_err(|_| missing)?;
    if !full.starts_with(&state.public) {
        return Err(missing);
    }
    let file = File::open(full).await.map_err(|_| missing)?;
    let mut res = stream(file, kind, None).await?;
    if path.starts_with("mediapipe/") {
        res.headers_mut().insert(
            header::CACHE_CONTROL,
            HeaderValue::from_static("private, max-age=86400"),
        );
    }
    Ok(res)
}

// Recordings are outside the public directory. Do not expose a path parameter.
async fn replay() -> Result<Response, StatusCode> {
    match File::open("recordings/latest.json").await {
        Ok(file) => stream(file, "application/json", Some(32 * 1024 * 1024)).await,
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Json(()).into_response()),
        Err(_) => Err(StatusCode::INTERNAL_SERVER_ERROR),
    }
}

async fn stream(
    file: File,
    kind: &'static str,
    limit: Option<u64>,
) -> Result<Response, StatusCode> {
    let meta = file.metadata().await.map_err(|_| StatusCode::NOT_FOUND)?;
    if !meta.is_file() {
        return Err(StatusCode::NOT_FOUND);
    }
    if limit.is_some_and(|max| meta.len() > max) {
        return Err(StatusCode::PAYLOAD_TOO_LARGE);
    }
    // Stream heavy model and WebAssembly files without per-client full copies.
    let mut res = Response::new(Body::from_stream(ReaderStream::with_capacity(
        file.take(meta.len()),
        64 * 1024,
    )));
    res.headers_mut()
        .insert(header::CONTENT_TYPE, HeaderValue::from_static(kind));
    res.headers_mut()
        .insert(header::CONTENT_LENGTH, meta.len().into());
    Ok(res)
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Connect {
    token: String,
    id: String,
    preview: String,
}

async fn upgrade(
    AppState(state): AppState<Arc<State>>,
    uri: Uri,
    headers: HeaderMap,
    Query(params): Query<Connect>,
    ws: WebSocketUpgrade,
) -> Response {
    let scheme = if state.phone { "https" } else { "http" };
    let origin = format!("{scheme}://{}", host(&uri, &headers).unwrap_or_default());
    let paired = params.token == state.pairing.token
        && headers
            .get(header::ORIGIN)
            .is_some_and(|h| h == origin.as_str());
    let preview = params.preview == "1";
    let limit = if preview { 192 * 1024 } else { 32768 };
    ws.max_message_size(limit)
        .max_frame_size(limit)
        .on_upgrade(move |socket| async move {
            if !paired {
                return relay::reject(socket, 4401, "Invalid pairing").await;
            }
            state
                .relay
                .connect(socket, state.phone, preview, params.id)
                .await;
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allow_only_public_asset_paths() {
        assert_eq!(media_type("tracker.wasm"), Some("application/wasm"));
        assert_eq!(
            media_type("mediapipe/vision_bundle.mjs"),
            Some("text/javascript; charset=utf-8")
        );
        for path in [
            "../secret.js",
            "/evil.js",
            "x\\..\\secrets.js",
            "a//x.mp3",
            ".env",
            "%2e%2e/index.html",
            "x.rs",
            "C:evil.js",
        ] {
            assert_eq!(media_type(path), None, "{path}");
        }
    }
}
