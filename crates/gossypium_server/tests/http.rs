use std::{fs, path::Path, time::Duration};

use axum::{
    Router,
    body::{Body, BodyDataStream, Bytes, to_bytes},
    http::{Request, StatusCode, header},
    response::Response,
};
use futures_util::StreamExt;
use gossypium::{Compiler, Profile};
use gossypium_html::{Renderer, Theme};
use gossypium_server::{Options, Server};
use tempfile::tempdir;
use tokio::{net::TcpListener, time::timeout};
use tower::ServiceExt;

fn server(root: &Path, options: Options) -> Server {
    Server::new(
        root,
        Compiler::new(Profile::default()),
        Renderer::new(Theme::default()),
        options,
    )
    .unwrap()
}

fn write(root: &Path, page: &str, body: &str) {
    fs::write(
        root.join(page),
        format!("---\npublish: true\n---\n{body}\n"),
    )
    .unwrap();
}

async fn request(app: &Router, method: &str, path: &str) -> Response {
    app.clone()
        .oneshot(
            Request::builder()
                .method(method)
                .uri(path)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap()
}

async fn get(app: &Router, path: &str) -> Response {
    request(app, "GET", path).await
}

async fn bytes(response: Response) -> Bytes {
    to_bytes(response.into_body(), 2_000_000).await.unwrap()
}

async fn html(app: &Router, path: &str) -> String {
    let response = get(app, path).await;
    assert_eq!(response.status(), StatusCode::OK, "{path}");
    assert_eq!(
        response.headers()[header::CONTENT_TYPE],
        "text/html; charset=utf-8"
    );
    String::from_utf8(bytes(response).await.to_vec()).unwrap()
}

async fn event(stream: &mut BodyDataStream) -> String {
    let bytes = timeout(Duration::from_secs(5), stream.next())
        .await
        .expect("timed out waiting for SSE event")
        .unwrap()
        .unwrap();
    String::from_utf8(bytes.to_vec()).unwrap()
}

#[tokio::test]
async fn landing_page_follows_the_published_sections_and_private_edits_stay_silent() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    write(root, "Glossary.md", "A wiki-only vault");
    let mut site = server(root, Options::default());
    let app = site.router();
    assert_eq!(get(&app, "/").await.headers()[header::LOCATION], "/wiki");

    fs::create_dir(root.join("Story")).unwrap();
    fs::write(root.join("Story/Chapter.md"), "Draft").unwrap();
    assert!(!site.refresh().unwrap());
    fs::write(root.join("Story/Chapter.md"), "A second private draft").unwrap();
    assert!(!site.refresh().unwrap());
    assert_eq!(get(&app, "/").await.headers()[header::LOCATION], "/wiki");

    write(root, "Story/Chapter.md", "Published chapter");
    assert!(site.refresh().unwrap());
    assert_eq!(
        get(&app, "/").await.headers()[header::LOCATION],
        "/chapters"
    );
    let mut events = get(&app, "/_events/content")
        .await
        .into_body()
        .into_data_stream();
    assert_eq!(event(&mut events).await, "event: ready\ndata: 1\n\n");

    let wiki_first = Server::new(
        root,
        Compiler::new(Profile::default()),
        Renderer::new(Theme {
            layout: "wiki".into(),
            ..Theme::default()
        }),
        Options::default(),
    )
    .unwrap();
    assert_eq!(
        get(&wiki_first.router(), "/").await.headers()[header::LOCATION],
        "/wiki"
    );
}

#[tokio::test]
async fn legacy_indexes_details_redirects_and_no_vault_access() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/shared");
    let site = server(
        &root,
        Options {
            reload: None,
            strict: false,
        },
    );
    let app = site.router();
    let redirect = get(&app, "/").await;
    assert_eq!(redirect.status(), StatusCode::FOUND);
    assert_eq!(redirect.headers()[header::LOCATION], "/chapters");
    for path in ["/chapters", "/chapters/", "/chapters/index.html"] {
        let index = html(&app, path).await;
        assert!(index.contains("Arrival") && index.contains("<a "));
        assert!(!index.contains("/_events/content"));
    }
    let arrival = html(&app, "/chapters/arrival").await;
    assert!(arrival.contains("old forge") && arrival.contains("a pair of tongs"));
    assert!(!arrival.contains("HIDDEN_VISITOR"));
    assert_eq!(
        html(&app, "/chapters/arriv%61l/?query=ignored").await,
        arrival
    );
    let wiki = html(&app, "/wiki").await;
    assert!(wiki.contains("The Anvil") && !wiki.contains("HIDDEN_"));
    assert_eq!(
        html(&app, "/wiki/anvil").await,
        html(&app, "/wiki/anvil/index.html").await
    );
    let css = get(&app, "/static/app.css").await;
    assert_eq!(
        css.headers()[header::CONTENT_TYPE],
        "text/css; charset=utf-8"
    );
    assert_eq!(
        get(&app, "/static/app.js").await.headers()[header::CONTENT_TYPE],
        "text/javascript"
    );

    for path in [
        "/wiki/private",
        "/Wiki/Private.md",
        "/Story/Arrival.md",
        "/missing",
        "/index.gossypium",
        "/documents/anvil.gdoc",
        "/_events/content",
        "/wiki//anvil",
        "/wiki/../wiki/anvil",
        "/wiki/%2E%2e/wiki/anvil",
        "/wiki%2Fanvil",
        "/wiki%5canvil",
        "/wiki%252Fanvil",
        "/wiki/%00",
        "/wiki/%FF",
        "/static/app.css/",
    ] {
        assert_eq!(
            get(&app, path).await.status(),
            StatusCode::NOT_FOUND,
            "{path}"
        );
    }
    let head = request(&app, "HEAD", "/wiki/anvil").await;
    assert_eq!(head.status(), StatusCode::OK);
    assert!(bytes(head).await.is_empty());
    assert_eq!(
        request(&app, "POST", "/wiki").await.status(),
        StatusCode::METHOD_NOT_ALLOWED
    );
}

#[tokio::test]
async fn only_reachable_media_is_served_and_stale_media_disappears() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let cases = [
        ("picture.png", "image/png"),
        ("animated.gif", "image/gif"),
        ("timing.apng", "image/apng"),
        ("bell.wav", "audio/wav"),
        ("song.ogg", "audio/ogg"),
        ("audio.mp3", "audio/mpeg"),
        ("movie.mp4", "video/mp4"),
        ("clip.webm", "video/webm"),
    ];
    let mut body = String::new();
    for (name, _) in cases {
        fs::write(root.join(name), name).unwrap();
        body.push_str(&format!("![[{name}]]\n\n"));
    }
    write(root, "Guide.md", &body);
    fs::write(root.join("private.png"), "hidden").unwrap();
    let initial = Compiler::new(Profile::default()).compile(root).unwrap();
    assert_eq!(initial.assets.len(), cases.len());
    let mut site = server(root, Options::default());
    let app = site.router();
    for (path, data) in &initial.assets {
        let (_, mime) = cases
            .iter()
            .find(|(name, _)| name.as_bytes() == data.as_slice())
            .unwrap();
        let response = get(&app, &format!("/{path}")).await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.headers()[header::CONTENT_TYPE], *mime);
        assert_eq!(
            response.headers()[header::X_CONTENT_TYPE_OPTIONS],
            "nosniff"
        );
        assert_eq!(&bytes(response).await[..], data);
    }
    assert_eq!(
        get(&app, "/private.png").await.status(),
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        get(&app, "/assets/private.png").await.status(),
        StatusCode::NOT_FOUND
    );
    write(root, "Guide.md", "Now text only.");
    assert!(site.refresh().unwrap());
    for path in initial.assets.keys() {
        assert_eq!(
            get(&app, &format!("/{path}")).await.status(),
            StatusCode::NOT_FOUND
        );
    }
}

#[tokio::test]
async fn strict_errors_keep_last_good_until_successful_refresh_then_notify_all_readers() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    write(root, "Café.md", "# Initial");
    let strict = Options {
        strict: true,
        ..Options::default()
    };
    let mut site = server(root, strict);
    let app = site.router();
    let response = get(&app, "/_events/content").await;
    assert_eq!(
        response.headers()[header::CONTENT_TYPE],
        "text/event-stream"
    );
    assert_eq!(response.headers()[header::CACHE_CONTROL], "no-cache");
    let mut stream = response.into_body().into_data_stream();
    assert_eq!(event(&mut stream).await, "event: ready\ndata: 0\n\n");
    let original = html(&app, "/wiki/caf%C3%A9").await;
    assert!(original.contains("Initial") && original.contains("/_events/content"));
    assert!(!site.refresh().unwrap());

    write(root, "Café.md", ":::only public\nUnclosed");
    assert!(site.refresh().is_err());
    write(root, "Café.md", "[[Unresolved]]");
    let error = site.refresh().unwrap_err().to_string();
    assert!(error.contains("Warning") && error.contains("Café.md"));
    assert_eq!(html(&app, "/wiki/caf%C3%A9").await, original);
    let mut second = get(&app, "/_events/content")
        .await
        .into_body()
        .into_data_stream();
    write(root, "Café.md", "# Repaired\n\nNew body");
    assert!(site.refresh().unwrap());
    assert_eq!(event(&mut stream).await, "event: reload\ndata: 1\n\n");
    assert!(html(&app, "/wiki/caf%C3%A9").await.contains("New body"));
    // The second subscriber had not polled its body when the refresh occurred.
    assert_eq!(event(&mut second).await, "event: ready\ndata: 0\n\n");
    assert_eq!(event(&mut second).await, "event: reload\ndata: 1\n\n");

    fs::remove_file(root.join("Café.md")).unwrap();
    assert!(site.refresh().unwrap());
    assert_eq!(event(&mut stream).await, "event: reload\ndata: 2\n\n");
    assert_eq!(
        get(&app, "/wiki/caf%C3%A9").await.status(),
        StatusCode::NOT_FOUND
    );
    assert!(!html(&app, "/wiki").await.contains("Repaired"));
}

#[tokio::test]
async fn startup_respects_warning_policy_and_serve_polls_without_manual_refresh() {
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpStream,
    };

    async fn fetch(addr: std::net::SocketAddr) -> String {
        timeout(Duration::from_secs(5), async {
            let mut socket = TcpStream::connect(addr).await.unwrap();
            socket
                .write_all(
                    b"GET /wiki/entry HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
                )
                .await
                .unwrap();
            let mut response = String::new();
            socket.read_to_string(&mut response).await.unwrap();
            assert!(response.starts_with("HTTP/1.1 200 OK"));
            response
        })
        .await
        .expect("loopback server did not respond")
    }

    let dir = tempdir().unwrap();
    let root = dir.path();
    write(root, "Entry.md", "# Before\n\n[[Broken]]");
    let options = Options {
        strict: true,
        reload: Some(Duration::from_millis(25)),
    };
    assert!(
        Server::new(
            root,
            Compiler::new(Profile::default()),
            Renderer::new(Theme::default()),
            options
        )
        .is_err()
    );
    let site = server(
        root,
        Options {
            strict: false,
            ..options
        },
    );
    assert!(!site.diagnostics().is_empty());
    let mut stream = get(&site.router(), "/_events/content")
        .await
        .into_body()
        .into_data_stream();
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let addr = listener.local_addr().unwrap();
    let task = tokio::spawn(site.serve(listener));
    assert_eq!(event(&mut stream).await, "event: ready\ndata: 0\n\n");
    assert!(fetch(addr).await.contains("Before"));

    // Replace the source in one operation so polling cannot see a half-write.
    write(root, "replacement.tmp", "# After\n\nUpdated automatically.");
    fs::rename(root.join("replacement.tmp"), root.join("Entry.md")).unwrap();
    assert_eq!(event(&mut stream).await, "event: reload\ndata: 1\n\n");
    let updated = fetch(addr).await;
    assert!(updated.contains("Updated automatically.") && !updated.contains("Before"));
    task.abort();
    assert!(task.await.unwrap_err().is_cancelled());
}

#[tokio::test]
async fn players_can_seek_in_published_media() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    write(root, "Player.md", "![[song.mp3]]");
    fs::write(root.join("song.mp3"), b"0123456789").unwrap();
    let publication = Compiler::new(Profile::default()).compile(root).unwrap();
    let path = format!("/{}", publication.assets.keys().next().unwrap());
    let site = server(root, Options::default());
    let app = site.router();
    for (spec, content_range, expected) in [
        ("bytes=2-5", "bytes 2-5/10", "2345"),
        ("bytes=7-", "bytes 7-9/10", "789"),
        ("bytes=-2", "bytes 8-9/10", "89"),
        ("bytes=8-999999999999999999999999", "bytes 8-9/10", "89"),
        ("bytes=10-", "bytes */10", ""),
    ] {
        let request = Request::get(&path)
            .header(header::RANGE, spec)
            .body(Body::empty())
            .unwrap();
        let response = app.clone().oneshot(request).await.unwrap();
        if expected.is_empty() {
            assert_eq!(response.status(), StatusCode::RANGE_NOT_SATISFIABLE);
        } else {
            assert_eq!(response.status(), StatusCode::PARTIAL_CONTENT);
            assert_eq!(response.headers()[header::ACCEPT_RANGES], "bytes");
            assert_eq!(response.headers()[header::CONTENT_TYPE], "audio/mpeg");
        }
        assert_eq!(response.headers()[header::CONTENT_RANGE], content_range);
        assert_eq!(bytes(response).await.as_ref(), expected.as_bytes());
    }
}
