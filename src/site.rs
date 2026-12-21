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

#[cfg(feature = "desktop")]
mod camera_status;
#[cfg(feature = "desktop")]
mod requests;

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
    #[cfg(feature = "desktop")]
    requests: Arc<std::sync::Mutex<requests::Requests>>,
    #[cfg(feature = "desktop")]
    camera_status: Arc<std::sync::Mutex<camera_status::Log>>,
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
            #[cfg(feature = "desktop")]
            requests: Default::default(),
            #[cfg(feature = "desktop")]
            camera_status: Default::default(),
        })
    }

    #[cfg(feature = "desktop")]
    pub fn enable_phone_requests(&self) {
        self.requests.lock().unwrap().native = true;
    }

    #[cfg(feature = "desktop")]
    pub fn pending_phones(&self) -> Vec<(u64, std::net::IpAddr)> {
        self.requests
            .lock()
            .unwrap()
            .pending(std::time::Instant::now())
    }

    #[cfg(feature = "desktop")]
    pub fn decide_phone(&self, number: u64, allow: bool) {
        self.requests
            .lock()
            .unwrap()
            .decide(number, allow, std::time::Instant::now())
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
    let routes = Router::new()
        .route("/ws", get(upgrade))
        .route("/api/device", axum::routing::post(enroll));
    #[cfg(feature = "desktop")]
    let routes = routes.route(
        "/api/camera-status",
        axum::routing::post(camera_status::record),
    );
    routes
        .fallback(get(file))
        .layer(middleware::from_fn_with_state(app.clone(), guard))
        .with_state(app)
}

fn unpaired(_state: &State) -> Response {
    let response = StatusCode::UNAUTHORIZED.into_response();
    #[cfg(feature = "desktop")]
    if _state.requests.lock().unwrap().native {
        return ([("x-jonglage-pairing", "request")], response).into_response();
    }
    response
}

fn paired(identity: &Identity, id: &str, issue: bool) -> Response {
    let mut res = (
        StatusCode::NO_CONTENT,
        [("x-jonglage-camera", id.to_owned())],
    )
        .into_response();
    if issue {
        let cookie = format!(
            "__Host-jonglage={id}.{}; Secure; HttpOnly; SameSite=Strict; Path=/; Max-Age=31536000",
            identity.sign(id)
        );
        res.headers_mut()
            .insert(header::SET_COOKIE, HeaderValue::from_str(&cookie).unwrap());
    }
    res
}

// For browsers that refuse cookies. This grants access to the camera's
// two sockets only, and expires with the current process's invitation.
fn session_scope(state: &State, id: &str) -> String {
    format!("camera-session:{}:{id}", state.pairing.token)
}

// Exchange a QR invitation or explicit desktop approval for a host-only
// credential. Never put the request or long-lived credential in a URL.
async fn enroll(
    AppState(state): AppState<Arc<State>>,
    #[cfg(feature = "desktop")] peer: Option<
        axum::Extension<axum::extract::ConnectInfo<std::net::SocketAddr>>,
    >,
    headers: HeaderMap,
    Query(params): Query<Connect>,
) -> Response {
    let Some(identity) = state.identity.as_ref().filter(|_| state.phone) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if headers
        .get(header::ORIGIN)
        .is_none_or(|o| o != format!("https://{}", state.hosts[0]).as_str())
    {
        return StatusCode::FORBIDDEN.into_response();
    }
    let authorization = headers.get(header::AUTHORIZATION);
    let recover = params.id.is_empty() && params.forget != "1" && authorization.is_none();
    if !recover && !valid_id(&params.id) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let id = params.id.as_str();
    if params.forget == "1" || authorization.is_none() {
        let Some((verified, legacy)) = remembered(&state, &headers, (!recover).then_some(id))
        else {
            return unpaired(&state);
        };
        if params.forget == "1" {
            let clear = "__Host-jonglage=; Secure; HttpOnly; SameSite=Strict; Path=/; Max-Age=0";
            return (StatusCode::NO_CONTENT, [(header::SET_COOKIE, clear)]).into_response();
        }
        return paired(identity, verified, legacy);
    }
    let Some(auth) = authorization.and_then(|h| h.to_str().ok()) else {
        return unpaired(&state);
    };
    if auth == format!("Bearer {}", state.pairing.token) {
        return paired(identity, id, true);
    }
    #[cfg(feature = "desktop")]
    if let Some((verb @ ("Request" | "Cancel"), secret)) = auth.split_once(' ') {
        use requests::Reply;
        let Some(axum::Extension(axum::extract::ConnectInfo(addr))) = peer else {
            return StatusCode::FORBIDDEN.into_response();
        };
        let result = state.requests.lock().unwrap().poll(
            addr.ip(),
            id,
            secret,
            verb == "Cancel",
            std::time::Instant::now(),
        );
        match result {
            Reply::Denied => return StatusCode::FORBIDDEN.into_response(),
            Reply::Pending => return StatusCode::ACCEPTED.into_response(),
            Reply::Cancelled => return StatusCode::NO_CONTENT.into_response(),
            Reply::Full => {
                return (StatusCode::TOO_MANY_REQUESTS, [(header::RETRY_AFTER, "60")])
                    .into_response();
            }
            Reply::Granted => {
                let session = identity.sign(&session_scope(&state, id));
                return (
                    [("x-jonglage-session", session)],
                    paired(identity, id, true),
                )
                    .into_response();
            }
        }
    }
    unpaired(&state)
}

fn valid_id(id: &str) -> bool {
    id.len() == 32
        && id
            .bytes()
            .all(|c| c.is_ascii_digit() || matches!(c, b'a'..=b'f'))
}

// A signed cookie now carries the camera ID so shortcuts can recover it
// after site storage loss. Old tag-only cookies need their original ID.
fn remembered<'a>(
    state: &State,
    headers: &'a HeaderMap,
    expected: Option<&'a str>,
) -> Option<(&'a str, bool)> {
    let identity = state.identity.as_ref().filter(|_| state.phone)?;
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .find_map(|part| {
            let value = part.trim().strip_prefix("__Host-jonglage=")?;
            let (id, tag, legacy) = match value.split_once('.') {
                Some((id, tag)) => (id, tag, false),
                None => (expected?, value, true),
            };
            (valid_id(id) && expected.is_none_or(|hint| hint == id) && identity.verify(id, tag))
                .then_some((id, legacy))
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
    // Never serve private teaching artifacts, even with a misplaced data home.
    if path.split('/').any(|p| p.eq_ignore_ascii_case("learning")) {
        return None;
    }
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
    if !full.starts_with(&state.public)
        || full.strip_prefix(&state.public).is_ok_and(|relative| {
            relative
                .iter()
                .any(|part| part.eq_ignore_ascii_case("learning"))
        })
    {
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
        && (params.token == state.pairing.token
            || remembered(state, headers, Some(&params.id)).is_some()
            || (state.phone
                && !params.token.is_empty()
                && state.identity.as_ref().is_some_and(|identity| {
                    identity.verify(&session_scope(state, &params.id), &params.token)
                })))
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
    // A paired phone can return one high-resolution JPEG on explicit request.
    // The relay retains the small limit for ordinary observation packets.
    let limit = if preview {
        192 * 1024
    } else if paired && state.phone {
        2 * 1024 * 1024
    } else {
        32768
    };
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
        let auth = (!bearer.is_empty()).then(|| format!("Bearer {bearer}"));
        device(state, query, origin, auth.as_deref(), cookie).await
    }

    async fn device(
        state: &State,
        query: &str,
        origin: &str,
        auth: Option<&str>,
        cookie: &str,
    ) -> Response {
        let path = if query.is_empty() {
            "/api/device".to_owned()
        } else {
            format!("/api/device?id={query}")
        };
        let peer: std::net::SocketAddr = "192.0.2.24:55577".parse().unwrap();
        let mut req = Request::post(path)
            .extension(axum::extract::ConnectInfo(peer))
            .header("x-forwarded-for", "198.51.100.10")
            .header(header::HOST, &state.hosts[0]);
        if !origin.is_empty() {
            req = req.header(header::ORIGIN, origin);
        }
        if let Some(auth) = auth {
            req = req.header(header::AUTHORIZATION, auth);
        }
        if !cookie.is_empty() {
            req = req.header(header::COOKIE, cookie);
        }
        router(state.clone())
            .oneshot(req.body(Body::empty()).unwrap())
            .await
            .unwrap()
    }

    #[cfg(feature = "desktop")]
    #[tokio::test]
    async fn shortcut_requests_require_desktop_approval_and_bind_both_camera_sockets() {
        let host: SocketAddrV4 = "127.0.0.1:4174".parse().unwrap();
        let mut laptop = State::laptop(4173, "invite".into()).unwrap();
        let dir =
            std::env::temp_dir().join(format!("jonglage-approval-test-{}", std::process::id()));
        let path = dir.join("identity.json");
        laptop.identity = Some(Arc::new(Identity::load(&path, *host.ip(), true).unwrap()));
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(dir).unwrap();
        let phone = laptop.for_phone(host);
        let auth = Some("Request 1234567890abcdef1234567890abcdef");
        assert!(
            !post(&phone, "", ORIGIN, "", "")
                .await
                .headers()
                .contains_key("x-jonglage-pairing")
        );
        assert_eq!(
            device(&phone, CAMERA, ORIGIN, auth, "").await.status(),
            StatusCode::FORBIDDEN
        );
        laptop.enable_phone_requests();
        let unpaired = post(&phone, "", ORIGIN, "", "").await;
        assert_eq!(unpaired.status(), StatusCode::UNAUTHORIZED);
        assert_eq!(unpaired.headers()["x-jonglage-pairing"], "request");
        for (origin, credentials) in [("null", auth), (ORIGIN, Some("Request invalid"))] {
            assert_eq!(
                device(&phone, CAMERA, origin, credentials, "")
                    .await
                    .status(),
                StatusCode::FORBIDDEN
            );
        }
        assert!(laptop.pending_phones().is_empty());
        for _ in 0..2 {
            let res = device(&phone, CAMERA, ORIGIN, auth, "").await;
            assert_eq!(res.status(), StatusCode::ACCEPTED);
            assert!(!res.headers().contains_key(header::SET_COOKIE));
            assert!(!res.headers().contains_key("x-jonglage-session"));
        }
        let pending = laptop.pending_phones();
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0].1.to_string(), "192.0.2.24");
        let second = Some("Request aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
        let full = device(&phone, OTHER, ORIGIN, second, "").await;
        assert_eq!(full.status(), StatusCode::TOO_MANY_REQUESTS);
        assert!(full.headers().contains_key(header::RETRY_AFTER));
        laptop.decide_phone(pending[0].0, true);
        assert!(laptop.pending_phones().is_empty());
        assert_eq!(
            device(&phone, OTHER, ORIGIN, auth, "").await.status(),
            StatusCode::FORBIDDEN
        );
        let granted = device(&phone, CAMERA, ORIGIN, auth, "").await;
        assert_eq!(granted.status(), StatusCode::NO_CONTENT);
        assert_eq!(granted.headers()["x-jonglage-camera"], CAMERA);
        assert!(granted.headers().contains_key(header::SET_COOKIE));
        assert_eq!(
            device(&phone, CAMERA, ORIGIN, auth, "").await.status(),
            StatusCode::FORBIDDEN
        );
        let session = granted.headers()["x-jonglage-session"].to_str().unwrap();
        let mut headers = HeaderMap::new();
        headers.insert(header::HOST, phone.hosts[0].parse().unwrap());
        headers.insert(header::ORIGIN, ORIGIN.parse().unwrap());
        let mut next = phone.clone();
        next.pairing.token = "next".into();
        for other in ["", "&preview=1"] {
            let uri = format!("/ws?id={CAMERA}&token={session}{other}")
                .parse()
                .unwrap();
            let Query(mut params) = Query::<Connect>::try_from_uri(&uri).unwrap();
            assert!(paired_socket(&phone, &uri, &headers, &params));
            assert!(!paired_socket(&next, &uri, &headers, &params));
            params.id = OTHER.into();
            assert!(!paired_socket(&phone, &uri, &headers, &params));
        }
        assert_eq!(
            device(&phone, OTHER, ORIGIN, second, "").await.status(),
            StatusCode::ACCEPTED
        );
        let cancel = Some("Cancel aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
        let cancelled = device(&phone, OTHER, ORIGIN, cancel, "").await;
        assert_eq!(cancelled.status(), StatusCode::NO_CONTENT);
        assert!(!cancelled.headers().contains_key(header::SET_COOKIE));
        assert_eq!(
            device(&phone, OTHER, ORIGIN, second, "").await.status(),
            StatusCode::FORBIDDEN
        );
        assert!(laptop.pending_phones().is_empty());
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
        // Local storage can disappear even when the secure cookie survives.
        let restored = post(&next, "", ORIGIN, "", &cookie).await;
        assert_eq!(restored.status(), StatusCode::NO_CONTENT);
        assert_eq!(restored.headers()["x-jonglage-camera"], CAMERA);
        assert!(!restored.headers().contains_key(header::SET_COOKIE));
        let tampered = cookie.replace(CAMERA, OTHER);
        assert_eq!(
            post(&next, "", ORIGIN, "", &tampered).await.status(),
            StatusCode::UNAUTHORIZED
        );
        assert_eq!(
            post(&next, "", "null", "", &cookie).await.status(),
            StatusCode::FORBIDDEN
        );
        // A pre-upgrade tag cannot reveal the id. Upgrade that cookie in
        // place after a successful check of the matching local camera id.
        let old = cookie.replace(&format!("{CAMERA}."), "");
        assert_eq!(
            post(&next, "", ORIGIN, "", &old).await.status(),
            StatusCode::UNAUTHORIZED
        );
        assert_eq!(
            post(&next, OTHER, ORIGIN, "", &old).await.status(),
            StatusCode::UNAUTHORIZED
        );
        let upgraded = post(&next, CAMERA, ORIGIN, "", &old).await;
        assert_eq!(upgraded.status(), StatusCode::NO_CONTENT);
        assert_eq!(upgraded.headers()[header::SET_COOKIE], set);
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
        assert_eq!(media_type("example/LEARNING/bursts/1/000.png"), None);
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
