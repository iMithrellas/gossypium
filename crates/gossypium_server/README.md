# Gossypium HTTP server

`gossypium_server` builds an Axum router over a profile-filtered website.
It never mounts a directory. Only the files produced by the HTML renderer
and the reachable media from that compilation enter the HTTP snapshot.
The [CLI](../gossypium_cli/README.md) provides the `gossypium serve` command.

## Embed a server

```rust,no_run
use gossypium::{Compiler, Profile};
use gossypium_html::{Renderer, Theme};
use gossypium_server::{Options, Server};
use tokio::net::TcpListener;

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let compiler = Compiler::new(Profile::default());
    let renderer = Renderer::new(Theme::default());
    let options = Options {
        strict: true,
        ..Options::default()
    };
    let server = Server::new("content", compiler, renderer, options)?;
    let listener = TcpListener::bind("127.0.0.1:8080").await?;
    server.serve(listener).await?;
    Ok(())
}
```

Register custom syntax on the compiler or HTML node callbacks on the
renderer before passing them to `Server::new`. Initial compilation and
rendering are synchronous. If initialization fails, no site is published.
`Server::diagnostics()` returns the last successful build's warnings.
`check(&compilation, strict)` exposes the same validation rule to callers.

`Options::default()` allows warnings and polls every two seconds. Use
`reload: None` to serve a fixed snapshot without a poller, browser
EventSource code or the event endpoint. Set `strict: true` to block on
warnings too. The CLI reports diagnostics locally. HTTP clients receive no
compiler errors, source paths or unfiltered diagnostics.

## Routing and updates

- `/` redirects to the same section as the static home page. The reader
  layout prefers `/chapters` and the wiki layout prefers `/wiki`. A single
  populated section always takes priority. Both sections have index pages.
  A detail page such as `/wiki/anvil` also accepts `/wiki/anvil/` and
  `/wiki/anvil/index.html`. Basic navigation works without JavaScript.
- Generated CSS, scripts and media are served by exact URL with their MIME
  types. Players can seek in media with a single HTTP byte range. Only GET
  and HEAD are supported. Unknown and excluded paths return 404.
  Decoding applies separately to each URL component, so encoded
  separators and dot traversal cannot select a different path.
- In development, `GET /_events/content` opens an SSE stream. A `ready`
  event carries the current numeric version. A change to published bytes emits
  `reload` with the new version. Private-only edits produce no event.
  Slow readers can skip superseded versions.
  A comment every 20 seconds keeps idle streams active.
- `Server::serve` runs `Compiler::compile_if_changed` on a blocking worker
  between polls. A complete new file map and its version replace the old
  map together. Failures leave the last successful site available. Cancel
  the serving future to stop polling and accepting requests.

To compose routes with an existing application, use `Server::router()`.
It returns an Axum router subscribed to the same snapshot. The host can
keep the server in a blocking worker and call `Server::refresh()` after a
filesystem event. It returns `Ok(true)` on publication, `Ok(false)` when
unchanged, or an error without changing the current site. The router itself
does no polling or filesystem I/O.

Use one server per audience. Only bind an internal profile to a trusted
network or place it behind your own access controls. The server does not
implement authentication, annotations or a source editor.
