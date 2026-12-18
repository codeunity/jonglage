use crate::{identity::Identity, relay};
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
    pub relay: relay::Relay,
    pub identity: Option<Arc<Identity>>,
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
            identity: None,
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
        .route("/api/device", axum::routing::post(enroll))
        .fallback(get(file))
        .layer(middleware::from_fn_with_state(app.clone(), guard))
        .with_state(app)
}

// The QR secret lasts one process. Exchange it once, over the phone TLS
// listener, for a host-only camera credential that JavaScript cannot read.
async fn enroll(
    AppState(state): AppState<Arc<State>>,
    headers: HeaderMap,
    Query(params): Query<Connect>,
) -> Response {
    let Some(identity) = state.identity.as_ref().filter(|_| state.phone) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if headers
        .get(header::ORIGIN)
        .is_none_or(|o| o != format!("https://{}", state.hosts[0]).as_str())
        || !valid_id(&params.id)
    {
        return StatusCode::FORBIDDEN.into_response();
    }
    let mut res = StatusCode::NO_CONTENT.into_response();
    if params.forget != "1" && !headers.contains_key(header::AUTHORIZATION) {
        return if remembered(&state, &headers, &params.id) {
            res
        } else {
            StatusCode::UNAUTHORIZED.into_response()
        };
    }
    let cookie = if params.forget == "1" {
        if !remembered(&state, &headers, &params.id) {
            return StatusCode::UNAUTHORIZED.into_response();
        }
        "__Host-jonglage=; Secure; HttpOnly; SameSite=Strict; Path=/; Max-Age=0".to_owned()
    } else {
        if headers
            .get(header::AUTHORIZATION)
            .is_none_or(|h| h != format!("Bearer {}", state.pairing.token).as_str())
        {
            return StatusCode::UNAUTHORIZED.into_response();
        }
        format!(
            "__Host-jonglage={}; Secure; HttpOnly; SameSite=Strict; Path=/; Max-Age=31536000",
            identity.sign(&params.id)
        )
    };
    res.headers_mut()
        .insert(header::SET_COOKIE, HeaderValue::from_str(&cookie).unwrap());
    res
}

fn valid_id(id: &str) -> bool {
    id.len() == 32
        && id
            .bytes()
            .all(|c| c.is_ascii_digit() || matches!(c, b'a'..=b'f'))
}

fn remembered(state: &State, headers: &HeaderMap, id: &str) -> bool {
    state.phone
        && valid_id(id)
        && state.identity.as_ref().is_some_and(|identity| {
            headers
                .get_all(header::COOKIE)
                .iter()
                .filter_map(|v| v.to_str().ok())
                .flat_map(|v| v.split(';'))
                .any(|part| {
                    part.trim()
                        .strip_prefix("__Host-jonglage=")
                        .is_some_and(|tag| identity.verify(id, tag))
                })
        })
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
            "camera=(self), microphone=(), speaker-selection=(self)"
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
    forget: String,
}

// Both the camera control socket and its independent preview socket use
// the same pairing, including after a bookmark reopens without a token.
fn paired_socket(state: &State, uri: &Uri, headers: &HeaderMap, params: &Connect) -> bool {
    let scheme = if state.phone { "https" } else { "http" };
    let origin = format!("{scheme}://{}", host(uri, headers).unwrap_or_default());
    (!state.phone || valid_id(&params.id))
        && headers
            .get(header::ORIGIN)
            .is_some_and(|h| h == origin.as_str())
        && (params.token == state.pairing.token || remembered(state, headers, &params.id))
}

async fn upgrade(
    AppState(state): AppState<Arc<State>>,
    uri: Uri,
    headers: HeaderMap,
    Query(params): Query<Connect>,
    ws: WebSocketUpgrade,
) -> Response {
    let paired = paired_socket(&state, &uri, &headers, &params);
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
    use tower::ServiceExt;

    const CAMERA: &str = "0123456789abcdef0123456789abcdef";
    const OTHER: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
    const ORIGIN: &str = "https://127.0.0.1:4174";

    async fn post(
        state: &State,
        query: &str,
        origin: &str,
        bearer: &str,
        cookie: &str,
    ) -> Response {
        let mut req =
            Request::post(format!("/api/device?id={query}")).header(header::HOST, &state.hosts[0]);
        if !origin.is_empty() {
            req = req.header(header::ORIGIN, origin);
        }
        if !bearer.is_empty() {
            req = req.header(header::AUTHORIZATION, format!("Bearer {bearer}"));
        }
        if !cookie.is_empty() {
            req = req.header(header::COOKIE, cookie);
        }
        router(state.clone())
            .oneshot(req.body(Body::empty()).unwrap())
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn only_same_origin_phone_can_enroll_reopen_and_forget() {
        let dir = std::env::temp_dir().join(format!("jonglage-enroll-test-{}", std::process::id()));
        let path = dir.join("identity.json");
        let host: SocketAddrV4 = "127.0.0.1:4174".parse().unwrap();
        let mut laptop = State::laptop(4173, "invite".into()).unwrap();
        laptop.identity = Some(Arc::new(Identity::load(&path, *host.ip(), true).unwrap()));
        let phone = laptop.for_phone(host);
        assert_eq!(
            post(&laptop, CAMERA, "http://localhost:4173", "invite", "")
                .await
                .status(),
            StatusCode::NOT_FOUND
        );
        for (id, origin, bearer, denied) in [
            (CAMERA, "", "invite", StatusCode::FORBIDDEN),
            (
                CAMERA,
                "https://other.invalid",
                "invite",
                StatusCode::FORBIDDEN,
            ),
            ("bad-id", ORIGIN, "invite", StatusCode::FORBIDDEN),
            (CAMERA, ORIGIN, "obsolete", StatusCode::UNAUTHORIZED),
            (CAMERA, ORIGIN, "", StatusCode::UNAUTHORIZED),
        ] {
            let res = post(&phone, id, origin, bearer, "").await;
            assert_eq!(res.status(), denied);
            assert!(!res.headers().contains_key(header::SET_COOKIE));
        }
        let res = post(&phone, CAMERA, ORIGIN, "invite", "").await;
        assert_eq!(res.status(), StatusCode::NO_CONTENT);
        let set = res.headers()[header::SET_COOKIE].to_str().unwrap();
        assert!(set.starts_with("__Host-jonglage=") && !set.contains("Domain="));
        for attr in [
            "Secure",
            "HttpOnly",
            "SameSite=Strict",
            "Path=/",
            "Max-Age=31536000",
        ] {
            assert!(set.split("; ").any(|s| s == attr));
        }
        let cookie = format!("another=1; {}", set.split(';').next().unwrap());

        // Restart with a fresh QR code and the saved identity. The browser
        // now only has the clean bookmark, local camera id and signed cookie.
        let mut next = State::laptop(4173, "next".into()).unwrap().for_phone(host);
        next.identity = Some(Arc::new(Identity::load(&path, *host.ip(), false).unwrap()));
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(dir).unwrap();
        assert_eq!(
            post(&next, CAMERA, ORIGIN, "invite", "").await.status(),
            StatusCode::UNAUTHORIZED
        );
        assert_eq!(
            post(&next, CAMERA, ORIGIN, "", &cookie).await.status(),
            StatusCode::NO_CONTENT
        );
        assert_eq!(
            post(&next, OTHER, ORIGIN, "", &cookie).await.status(),
            StatusCode::UNAUTHORIZED
        );
        assert_eq!(
            post(&next, CAMERA, "null", "", &cookie).await.status(),
            StatusCode::FORBIDDEN
        );
        let mut headers = HeaderMap::new();
        headers.insert(header::HOST, next.hosts[0].parse().unwrap());
        headers.insert(header::ORIGIN, ORIGIN.parse().unwrap());
        headers.insert(header::COOKIE, cookie.parse().unwrap());
        for path in [
            format!("/ws?id={CAMERA}"),
            format!("/ws?id={CAMERA}&preview=1"),
        ] {
            let uri = path.parse().unwrap();
            let Query(mut params) = Query::<Connect>::try_from_uri(&uri).unwrap();
            assert!(params.token.is_empty());
            assert!(paired_socket(&next, &uri, &headers, &params));
            let mut foreign = headers.clone();
            foreign.insert(header::ORIGIN, "https://other.invalid".parse().unwrap());
            assert!(!paired_socket(&next, &uri, &foreign, &params));
            params.id = OTHER.into();
            assert!(!paired_socket(&next, &uri, &headers, &params));
        }

        let wrong = post(&next, &format!("{OTHER}&forget=1"), ORIGIN, "", &cookie).await;
        assert_eq!(wrong.status(), StatusCode::UNAUTHORIZED);
        let clear = post(&next, &format!("{CAMERA}&forget=1"), ORIGIN, "", &cookie).await;
        assert_eq!(clear.status(), StatusCode::NO_CONTENT);
        let deletion = clear.headers()[header::SET_COOKIE].to_str().unwrap();
        assert!(deletion.starts_with("__Host-jonglage=;") && deletion.contains("Max-Age=0"));
        assert_eq!(
            post(&next, CAMERA, ORIGIN, "", "").await.status(),
            StatusCode::UNAUTHORIZED
        );
    }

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
