use std::{convert::Infallible, ops::Range, time::Duration};

use axum::{
    Router,
    extract::{Request, State},
    http::{Method, StatusCode, header},
    response::{
        IntoResponse, Response,
        sse::{Event, KeepAlive, Sse},
    },
    routing::get,
};
use futures_util::stream;
use percent_encoding::percent_decode_str;
use tokio::sync::watch;

use super::Snapshot;

type Site = watch::Receiver<Snapshot>;

pub(super) fn router(site: Site, live_reload: bool) -> Router {
    let mut routes = Router::new()
        .route(
            "/",
            get(|State(site): State<Site>| async move {
                let home = site.borrow().home;
                (StatusCode::FOUND, [(header::LOCATION, home)])
            }),
        )
        .fallback(get(file));
    if live_reload {
        routes = routes.route("/_events/content", get(events));
    }
    routes.with_state(site)
}

// Decode one segment at a time. An encoded slash must never change which
// directory is requested. Never map a URL to a filesystem path.
fn key(path: &str) -> Option<String> {
    let relative = path.strip_prefix('/')?;
    let mut key = String::new();
    for segment in relative.strip_suffix('/').unwrap_or(relative).split('/') {
        let segment = percent_decode_str(segment).decode_utf8().ok()?;
        if matches!(segment.as_ref(), "" | "." | "..")
            || segment.contains(['/', '\\', '%', ':'])
            || segment.chars().any(char::is_control)
        {
            return None;
        }
        if !key.is_empty() {
            key.push('/');
        }
        key.push_str(&segment);
    }
    Some(key)
}

fn mime(path: &str) -> &'static str {
    match mime_guess::from_path(path).first_raw() {
        Some("text/html") => "text/html; charset=utf-8",
        Some("text/css") => "text/css; charset=utf-8",
        Some("audio/m4a") => "audio/mp4",
        Some(other) => other,
        None => "application/octet-stream",
    }
}

// Media players typically seek with a single bounded, open-ended or suffix
// range. Ignore unsupported units and multipart requests, returning a full
// response. An empty range indicates a valid but unsatisfiable request.
fn byte_range(request: &Request, len: usize) -> Option<Range<usize>> {
    let headers = request.headers();
    if request.method() != Method::GET || len == 0 || headers.contains_key(header::IF_RANGE) {
        return None;
    }
    let (unit, spec) = headers.get(header::RANGE)?.to_str().ok()?.split_once('=')?;
    if !unit.eq_ignore_ascii_case("bytes") {
        return None;
    }
    let number = |value: &str| {
        (!value.is_empty() && value.bytes().all(|c| c.is_ascii_digit()))
            .then(|| value.parse::<usize>().unwrap_or(usize::MAX))
    };
    let (first, last) = spec.split_once('-')?;
    if first.is_empty() {
        return Some(len.saturating_sub(number(last)?)..len);
    }
    let start = number(first)?;
    let end = if last.is_empty() {
        len
    } else {
        number(last)?.saturating_add(1).min(len)
    };
    Some(start..end)
}

async fn file(State(site): State<Site>, request: Request) -> Response {
    let path = request.uri().path();
    let Some(mut key) = key(path) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let bytes = {
        let snapshot = site.borrow();
        if path.ends_with('/') || !snapshot.files.contains_key(&key) {
            key.push_str("/index.html");
        }
        snapshot.files.get(&key).cloned()
    };
    let Some(bytes) = bytes else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let headers = [
        (header::CONTENT_TYPE, mime(&key)),
        (header::CACHE_CONTROL, "no-store"),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
    ];
    if !key.starts_with("assets/") {
        return (headers, bytes).into_response();
    }
    let support = [(header::ACCEPT_RANGES, "bytes")];
    let len = bytes.len();
    let Some(range) = byte_range(&request, len) else {
        return (headers, support, bytes).into_response();
    };
    if range.is_empty() {
        return (
            StatusCode::RANGE_NOT_SATISFIABLE,
            [(header::CONTENT_RANGE, format!("bytes */{len}"))],
        )
            .into_response();
    }
    let selected = format!("bytes {}-{}/{len}", range.start, range.end - 1);
    (
        StatusCode::PARTIAL_CONTENT,
        headers,
        support,
        [(header::CONTENT_RANGE, selected)],
        bytes.slice(range),
    )
        .into_response()
}

async fn events(State(mut site): State<Site>) -> impl IntoResponse {
    // Capture the version at subscription, before the first body poll.
    // Updates in between must still result in a reload event.
    let initial = site.borrow_and_update().version;
    let events = stream::unfold((site, Some(initial)), |(mut site, ready)| async move {
        let (name, version) = match ready {
            Some(version) => ("ready", version),
            None => {
                site.changed().await.ok()?;
                ("reload", site.borrow_and_update().version)
            }
        };
        let event = Event::default().event(name).data(version.to_string());
        Some((Ok::<_, Infallible>(event), (site, None)))
    });
    let keepalive = KeepAlive::new()
        .interval(Duration::from_secs(20))
        .text("keepalive");
    Sse::new(events).keep_alive(keepalive)
}
