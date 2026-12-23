# Migration progress

## Completed

- Audited the Go server, tests, templates, stylesheet and kanban at `f46010f`. The original Go tests and vet pass. See [Go baseline](go-baseline.md).
- Checked stable Rust, host Bevy version and upstream APIs. Defined the [architecture and work split](architecture.md).
- Implemented shared semantic types, versioned JSON reader and writer, inverted search index and mixed Story/Wiki [fixture](../fixtures/shared).
- Implemented recursive discovery, an in-memory source API, incremental parse cache, YAML metadata, nested audience sections, references, transclusion checks, diagnostic positions, asset dependency tracking and custom syntax.
- Exercised round trips, Go behavior, edits, cycles and exclusion in the first core integration suite. Changes to private content alone leave published bytes unchanged in the isolation fixture.
- Added working example vaults for a novel, a tabletop campaign and a game. Compiler tests cover all three, including separate player and GM builds.
- Documented the wire format and exercised its independent reader with default features disabled. The API examples are doctests. Criterion runs cover parsing, indexing, compilation, queries and edits.

## In progress

- Independent Bevy, HTML and server/CLI worktrees. Parent checkout owns the compiler, integration builds, examples and CI.
- Cross-backend fixtures, benchmark checks and manual end-to-end verification.

## Decisions and known limits under review

- Compiler cache entries are bound to one profile and held only in memory. An edit currently reuses unchanged parser output and recomputes the visible graph and index. No source writes.
- Version 1 uses separate JSON files for lazy loading. The default profile still requires an explicit `publish: true`. Custom metadata needs an explicit export list.
- No OAuth, sessions or annotations. Separate profile artifacts and stable IDs leave room for these later. Retain the Go implementation during parity checks.
