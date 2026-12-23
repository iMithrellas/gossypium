# Migration progress

## Completed

- Audited the Go server, tests, templates, stylesheet and kanban at `f46010f`. See [Go baseline](go-baseline.md).
- Checked stable Rust, host Bevy version and upstream APIs. Defined the [architecture and work split](architecture.md).

## In progress

- Establish the runtime data model, versioned reader, compiler boundary and shared fixture.

## Remaining verification

- End-to-end static site and native plugin using one vault, CLI and HTTP reload.
- Profile isolation, existing behavior, compiler and renderer tests, benchmarks, documentation and CI.
- Record limitations and release readiness. The Go implementation stays in place during comparison.
