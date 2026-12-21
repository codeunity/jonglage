//! A phone can fail before opening its tracking socket. Accept only fixed
//! outcomes from a paired browser and timestamp them on the laptop.
use super::{AppState, Arc, HeaderMap, Query, State, StatusCode, header, remembered};
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

#[derive(Clone, Copy, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Status {
    Permission,
    AccessTimeout,
    Busy,
    Unavailable,
    PreviewTimeout,
    Playback,
    Ended,
    NoFrames,
    StartFailed,
    Started,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Report {
    status: Status,
}

#[derive(Default)]
pub(super) struct Log {
    recent: Vec<(Instant, Status)>,
    #[cfg(test)]
    rows: Vec<serde_json::Value>,
}

impl Log {
    fn append(&mut self, status: Status) -> std::io::Result<()> {
        // Allow all four phones to start together, without retaining any
        // identifiers. Bound a retry loop to four equal events per two seconds.
        let now = Instant::now();
        self.recent
            .retain(|(t, _)| now.duration_since(*t) < Duration::from_secs(2));
        if self.recent.iter().filter(|(_, s)| *s == status).count() >= 4 {
            return Ok(());
        }
        self.recent.push((now, status));
        let at = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis();
        let row = serde_json::json!({"at": at, "status": status});
        #[cfg(not(test))]
        crate::desktop::append_log("camera-start", &row)?;
        #[cfg(test)]
        self.rows.push(row);
        Ok(())
    }
}

pub(super) async fn record(
    AppState(state): AppState<Arc<State>>,
    headers: HeaderMap,
    Query(report): Query<Report>,
) -> StatusCode {
    if !state.phone || !state.requests.lock().unwrap().native {
        return StatusCode::NOT_FOUND;
    }
    if headers
        .get(header::ORIGIN)
        .is_none_or(|o| o != format!("https://{}", state.hosts[0]).as_str())
    {
        return StatusCode::FORBIDDEN;
    }
    if remembered(&state, &headers, None).is_none() {
        return StatusCode::UNAUTHORIZED;
    }
    // Serialize writes and rotation off the camera relay's runtime threads.
    let result = tokio::task::spawn_blocking(move || {
        state.camera_status.lock().unwrap().append(report.status)
    })
    .await;
    match result {
        Ok(Ok(())) => StatusCode::NO_CONTENT,
        _ => StatusCode::INTERNAL_SERVER_ERROR,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{identity::Identity, site::router};
    use axum::{body::Body, http::Request};
    use tower::ServiceExt;

    const ORIGIN: &str = "https://127.0.0.1:4174";

    #[test]
    fn limit_repeated_outcomes_without_suppressing_other_phones() {
        let mut log = Log::default();
        for _ in 0..8 {
            log.append(Status::Permission).unwrap();
        }
        log.append(Status::Started).unwrap();
        assert_eq!(log.rows.len(), 5);
    }

    async fn report(state: &State, status: &str, origin: &str, cookie: &str) -> StatusCode {
        let request = Request::post(format!("/api/camera-status?status={status}"))
            .header(header::HOST, &state.hosts[0])
            .header(header::ORIGIN, origin)
            .header(header::COOKIE, cookie)
            .body(Body::empty())
            .unwrap();
        router(state.clone())
            .oneshot(request)
            .await
            .unwrap()
            .status()
    }

    #[tokio::test]
    async fn only_paired_native_phones_can_report_fixed_outcomes() {
        let host: std::net::SocketAddrV4 = "127.0.0.1:4174".parse().unwrap();
        let dir = std::env::temp_dir().join(format!("jonglage-status-test-{}", std::process::id()));
        let path = dir.join("identity.json");
        let identity = Identity::load(&path, *host.ip(), true).unwrap();
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(dir).unwrap();
        let id = "0123456789abcdef0123456789abcdef";
        let cookie = format!("__Host-jonglage={id}.{}", identity.sign(id));
        let mut laptop = State::laptop(4173, "invite".into()).unwrap();
        laptop.identity = Some(Arc::new(identity));
        let phone = laptop.for_phone(host);
        assert_eq!(
            report(&phone, "started", ORIGIN, &cookie).await,
            StatusCode::NOT_FOUND
        );
        laptop.enable_phone_requests();
        assert_eq!(
            report(&laptop, "started", ORIGIN, &cookie).await,
            StatusCode::NOT_FOUND
        );
        for (status, origin, credential, expected) in [
            ("started", ORIGIN, "", StatusCode::UNAUTHORIZED),
            (
                "started",
                ORIGIN,
                "__Host-jonglage=wrong",
                StatusCode::UNAUTHORIZED,
            ),
            (
                "permission",
                "https://other.invalid",
                cookie.as_str(),
                StatusCode::FORBIDDEN,
            ),
            (
                "user-text",
                ORIGIN,
                cookie.as_str(),
                StatusCode::BAD_REQUEST,
            ),
            (
                "started&name=device",
                ORIGIN,
                cookie.as_str(),
                StatusCode::BAD_REQUEST,
            ),
        ] {
            assert_eq!(report(&phone, status, origin, credential).await, expected);
        }
        assert!(laptop.camera_status.lock().unwrap().rows.is_empty());
        for outcome in ["access_timeout", "started"] {
            assert_eq!(
                report(&phone, outcome, ORIGIN, &cookie).await,
                StatusCode::NO_CONTENT
            );
        }
        let log = laptop.camera_status.lock().unwrap();
        assert_eq!(log.rows.len(), 2);
        for (row, outcome) in log.rows.iter().zip(["access_timeout", "started"]) {
            assert_eq!(row.as_object().unwrap().len(), 2);
            assert!(row["at"].as_u64().unwrap() > 1_000_000_000_000);
            assert_eq!(row["status"], outcome);
        }
    }
}
