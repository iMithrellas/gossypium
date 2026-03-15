---

kanban-plugin: board

---

## TODO

- [ ] Fetch Obsidian repo from git
- [ ] Create Dockerfile
- [ ] Create build pipeline

- [ ] Define content pipeline from Obsidian to static output
- [ ] Detect broken links during build
- [ ] Force client refresh when content changes (SSE/polling)


## INPRO



## DONE

- [x] Scaffold
- [x] HTTP Server
- [x] Implement Markdown reader for Obsidian output directory
- [x] Parse frontmatter for publish/type fields
- [x] Filter publishable files
- [x] Build Obsidian-style link resolver
- [x] Transform Obsidian links into internal URLs
- [x] Add lore link markup to rendered HTML
- [x] Implement lore-mode body class toggle
- [x] Wire optional keyboard shortcut for lore toggle
- [x] Add chapter navigation (arcs/chapters list)
- [x] Add wiki navigation (index/list)
- [x] Support external vault path via CLI
- [x] Support nested Story/Wiki vault layout
- [x] Disable links to unpublished targets
- [x] Auto-reload content resolver on vault markdown changes
- [x] Improve lore toggle state UI and dark theme polish


## NTH

- [ ] Implement HTMX fragments for notes overlay (beta readers)
- [ ] Implement HTMX fragments for auth overlay
- [ ] Add OAuth login flow (Google)
- [ ] Add OAuth login flow (GitHub)
- [ ] Add OAuth login flow (GitLab)
- [ ] Implement allowlist-based access control
- [ ] Create session cookies
- [ ] Add SQLite schema for notes
- [ ] Add notes CRUD (overlay only, beta readers)
- [ ] Ensure notes never modify Markdown




%% kanban:settings
```
{"kanban-plugin":"board"}
```
%%
