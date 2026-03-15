package main

import (
	"bytes"
	"errors"
	"flag"
	"fmt"
	"hash/fnv"
	"html"
	"html/template"
	"io/fs"
	"log"
	"net/http"
	"os"
	"path/filepath"
	"regexp"
	"sort"
	"strings"
	"sync"
	"time"

	"github.com/go-chi/chi/v5"
	"github.com/yuin/goldmark"
	"github.com/yuin/goldmark/extension"
	gmhtml "github.com/yuin/goldmark/renderer/html"
)

type Page struct {
	Title    string
	Body     template.HTML
	LoreMode bool
}

type NavItem struct {
	Title string
	URL   string
}

type ListPage struct {
	Title        string
	Eyebrow      string
	Items        []NavItem
	EmptyMessage string
}

type contentFile struct {
	Path string
	Slug string
}

type linkResolverStore struct {
	mu sync.RWMutex
	fn func(string) string
}

type contentBroadcaster struct {
	mu          sync.Mutex
	subscribers map[int]chan uint64
	nextID      int
	version     uint64
}

func newContentBroadcaster() *contentBroadcaster {
	return &contentBroadcaster{subscribers: map[int]chan uint64{}}
}

func (b *contentBroadcaster) Subscribe() (int, <-chan uint64, uint64) {
	b.mu.Lock()
	defer b.mu.Unlock()

	id := b.nextID
	b.nextID++
	ch := make(chan uint64, 1)
	b.subscribers[id] = ch
	return id, ch, b.version
}

func (b *contentBroadcaster) Unsubscribe(id int) {
	b.mu.Lock()
	defer b.mu.Unlock()

	ch, ok := b.subscribers[id]
	if !ok {
		return
	}
	delete(b.subscribers, id)
	close(ch)
}

func (b *contentBroadcaster) NotifyReload() {
	b.mu.Lock()
	defer b.mu.Unlock()

	b.version++
	for _, ch := range b.subscribers {
		select {
		case ch <- b.version:
		default:
		}
	}
}

func (s *linkResolverStore) Get() func(string) string {
	s.mu.RLock()
	defer s.mu.RUnlock()
	return s.fn
}

func (s *linkResolverStore) Set(fn func(string) string) {
	s.mu.Lock()
	defer s.mu.Unlock()
	s.fn = fn
}

var (
	markdownRenderer = goldmark.New(
		goldmark.WithExtensions(extension.GFM),
		goldmark.WithRendererOptions(gmhtml.WithUnsafe(), gmhtml.WithHardWraps()),
	)
	errUnpublished = errors.New("unpublished content")
)

func main() {
	cfg := resolveConfig()
	contentRoot := cfg.ContentRoot

	linkResolver, err := rebuildContentState(contentRoot, cfg.Validate, cfg.Strict)
	if err != nil {
		log.Fatal(err)
	}

	resolverStore := &linkResolverStore{}
	resolverStore.Set(linkResolver)
	broadcaster := newContentBroadcaster()
	go watchContentChanges(contentRoot, 2*time.Second, cfg.Validate, cfg.Strict, resolverStore, broadcaster)

	r := chi.NewRouter()

	r.Get("/", func(w http.ResponseWriter, r *http.Request) {
		http.Redirect(w, r, "/chapters", http.StatusFound)
	})

	r.Get("/chapters", func(w http.ResponseWriter, r *http.Request) {
		items, err := loadPublishedPageList(contentRoot, "chapters", "/chapters/")
		if err != nil {
			http.Error(w, err.Error(), http.StatusInternalServerError)
			return
		}
		render(w, "list", ListPage{
			Title:        "Chapters",
			Eyebrow:      "Story",
			Items:        items,
			EmptyMessage: "No published chapters yet.",
		})
	})

	r.Get("/chapters/{slug}", func(w http.ResponseWriter, r *http.Request) {
		slug := chi.URLParam(r, "slug")
		page, err := loadPageBySlug(contentRoot, "chapters", slug, resolverStore.Get())
		if err != nil {
			if errors.Is(err, errUnpublished) || errors.Is(err, os.ErrNotExist) {
				http.NotFound(w, r)
				return
			}
			http.Error(w, err.Error(), http.StatusInternalServerError)
			return
		}
		render(w, "chapter", page)
	})

	r.Get("/wiki", func(w http.ResponseWriter, r *http.Request) {
		items, err := loadPublishedPageList(contentRoot, "wiki", "/wiki/")
		if err != nil {
			http.Error(w, err.Error(), http.StatusInternalServerError)
			return
		}
		render(w, "list", ListPage{
			Title:        "Wiki",
			Eyebrow:      "Reference",
			Items:        items,
			EmptyMessage: "No published wiki entries yet.",
		})
	})

	r.Get("/wiki/{slug}", func(w http.ResponseWriter, r *http.Request) {
		slug := chi.URLParam(r, "slug")
		page, err := loadPageBySlug(contentRoot, "wiki", slug, resolverStore.Get())
		if err != nil {
			if errors.Is(err, errUnpublished) || errors.Is(err, os.ErrNotExist) {
				http.NotFound(w, r)
				return
			}
			http.Error(w, err.Error(), http.StatusInternalServerError)
			return
		}
		render(w, "wiki", page)
	})

	r.Get("/notes", func(w http.ResponseWriter, r *http.Request) {
		render(w, "chapter", Page{
			Title: "Notes",
			Body:  template.HTML("<p>Notes UI will render here.</p>"),
		})
	})

	r.Get("/_events/content", func(w http.ResponseWriter, r *http.Request) {
		handleContentEvents(w, r, broadcaster)
	})

	r.Handle("/static/*", http.StripPrefix("/static/", http.FileServer(http.Dir("static"))))

	log.Printf("serving markdown from %s on %s", contentRoot, cfg.Addr)
	if err := http.ListenAndServe(cfg.Addr, r); err != nil {
		log.Fatal(err)
	}
}

type config struct {
	ContentRoot string
	Addr        string
	Validate    bool
	Strict      bool
}

func resolveConfig() config {
	contentFlag := flag.String("content", "", "path to markdown content root")
	addrFlag := flag.String("addr", ":8080", "http listen address")
	validateFlag := flag.Bool("validate-links", false, "validate unresolved Obsidian links on startup")
	flag.Parse()

	contentRoot := ""
	if *contentFlag != "" {
		contentRoot = *contentFlag
	} else if flag.NArg() > 0 {
		contentRoot = flag.Arg(0)
	} else if env := os.Getenv("GOSSYPIUM_CONTENT_DIR"); env != "" {
		contentRoot = env
	} else {
		contentRoot = "content"
	}

	strict := os.Getenv("GOSSYPIUM_STRICT_LINKS") == "1"
	validate := *validateFlag || strict
	return config{ContentRoot: contentRoot, Addr: *addrFlag, Validate: validate, Strict: strict}
}

func rebuildContentState(contentRoot string, validate bool, strict bool) (func(string) string, error) {
	linkResolver, err := buildObsidianLinkResolver(contentRoot)
	if err != nil {
		return nil, err
	}

	if !validate {
		return linkResolver, nil
	}

	if err := validateContentLinks(contentRoot); err != nil {
		if strict {
			return nil, err
		}
		log.Printf("warning: %v", err)
	}

	return linkResolver, nil
}

func watchContentChanges(contentRoot string, interval time.Duration, validate bool, strict bool, store *linkResolverStore, broadcaster *contentBroadcaster) {
	lastFingerprint, err := contentFingerprint(contentRoot)
	if err != nil {
		log.Printf("warning: initial content fingerprint failed: %v", err)
	}

	ticker := time.NewTicker(interval)
	defer ticker.Stop()

	for range ticker.C {
		nextFingerprint, err := contentFingerprint(contentRoot)
		if err != nil {
			log.Printf("warning: content fingerprint failed: %v", err)
			continue
		}
		if nextFingerprint == lastFingerprint {
			continue
		}

		linkResolver, err := rebuildContentState(contentRoot, validate, strict)
		if err != nil {
			if strict {
				log.Printf("warning: content reload blocked: %v", err)
				continue
			}
			log.Printf("warning: content reload partial: %v", err)
			continue
		}

		store.Set(linkResolver)
		lastFingerprint = nextFingerprint
		log.Printf("content reloaded from %s", contentRoot)
		broadcaster.NotifyReload()
	}
}

func handleContentEvents(w http.ResponseWriter, r *http.Request, broadcaster *contentBroadcaster) {
	flusher, ok := w.(http.Flusher)
	if !ok {
		http.Error(w, "streaming unsupported", http.StatusInternalServerError)
		return
	}

	w.Header().Set("Content-Type", "text/event-stream")
	w.Header().Set("Cache-Control", "no-cache")
	w.Header().Set("Connection", "keep-alive")

	id, ch, version := broadcaster.Subscribe()
	defer broadcaster.Unsubscribe(id)

	if _, err := fmt.Fprintf(w, "event: ready\ndata: %d\n\n", version); err != nil {
		return
	}
	flusher.Flush()

	heartbeat := time.NewTicker(20 * time.Second)
	defer heartbeat.Stop()

	for {
		select {
		case <-r.Context().Done():
			return
		case version := <-ch:
			if _, err := fmt.Fprintf(w, "event: reload\ndata: %d\n\n", version); err != nil {
				return
			}
			flusher.Flush()
		case <-heartbeat.C:
			if _, err := fmt.Fprint(w, ": keepalive\n\n"); err != nil {
				return
			}
			flusher.Flush()
		}
	}
}

func contentFingerprint(contentRoot string) (uint64, error) {
	hasher := fnv.New64a()

	err := filepath.WalkDir(contentRoot, func(path string, d fs.DirEntry, walkErr error) error {
		if walkErr != nil {
			return walkErr
		}
		if d.IsDir() {
			return nil
		}
		if filepath.Ext(d.Name()) != ".md" {
			return nil
		}

		info, err := d.Info()
		if err != nil {
			return err
		}

		rel, err := filepath.Rel(contentRoot, path)
		if err != nil {
			return err
		}

		_, _ = hasher.Write([]byte(filepath.ToSlash(rel)))
		_, _ = hasher.Write([]byte("\n"))
		_, _ = hasher.Write([]byte(fmt.Sprintf("%d:%d\n", info.ModTime().UnixNano(), info.Size())))
		return nil
	})
	if err != nil {
		if errors.Is(err, os.ErrNotExist) {
			return 0, nil
		}
		return 0, err
	}

	return hasher.Sum64(), nil
}

func render(w http.ResponseWriter, name string, data any) {
	files := []string{
		filepath.Join("templates", "base.html"),
		filepath.Join("templates", name+".html"),
		filepath.Join("templates", "partials", "notes.html"),
	}

	tmpl, err := template.ParseFiles(files...)
	if err != nil {
		http.Error(w, err.Error(), http.StatusInternalServerError)
		return
	}

	if err := tmpl.ExecuteTemplate(w, "base", data); err != nil {
		http.Error(w, err.Error(), http.StatusInternalServerError)
	}
}

func titleFromSlug(slug string) string {
	if slug == "" {
		return "Untitled"
	}
	parts := strings.Split(slug, "-")
	for i, part := range parts {
		if part == "" {
			continue
		}
		parts[i] = strings.ToUpper(part[:1]) + part[1:]
	}
	return strings.Join(parts, " ")
}

type frontmatter struct {
	Publish bool
	Type    string
	Title   string
}

func loadPageFromFile(path string, fallbackTitle string, resolveLinkURL func(string) string) (Page, error) {
	raw, err := os.ReadFile(path)
	if err != nil {
		return Page{}, fmt.Errorf("read markdown: %w", err)
	}

	fm, body := splitFrontmatter(string(raw))
	if !fm.Publish {
		return Page{}, errUnpublished
	}

	body = replaceObsidianLinksResolved(body, resolveLinkURL)
	title, body := splitTitleFromMarkdown(body)
	if title == "" {
		if fm.Title != "" {
			title = fm.Title
		} else {
			title = fallbackTitle
		}
	}

	rendered, err := renderMarkdown(body)
	if err != nil {
		return Page{}, fmt.Errorf("render markdown: %w", err)
	}

	return Page{
		Title: title,
		Body:  template.HTML(rendered),
	}, nil
}

func loadPublishedPageList(contentRoot string, section string, urlPrefix string) ([]NavItem, error) {
	sectionRoot, err := resolveSectionRoot(contentRoot, section)
	if err != nil {
		return nil, err
	}
	if sectionRoot == "" {
		return nil, nil
	}

	files, err := listMarkdownFiles(sectionRoot)
	if err != nil {
		return nil, err
	}

	items := make([]NavItem, 0, len(files))
	for _, file := range files {
		page, err := loadPageFromFile(file.Path, titleFromSlug(file.Slug), nil)
		if err != nil {
			if errors.Is(err, errUnpublished) {
				continue
			}
			return nil, err
		}

		items = append(items, NavItem{Title: page.Title, URL: urlPrefix + file.Slug})
	}

	sort.Slice(items, func(i, j int) bool {
		return items[i].Title < items[j].Title
	})

	return items, nil
}

func loadPageBySlug(contentRoot string, section string, slug string, resolveLinkURL func(string) string) (Page, error) {
	sectionRoot, err := resolveSectionRoot(contentRoot, section)
	if err != nil {
		return Page{}, err
	}
	if sectionRoot == "" {
		return Page{}, os.ErrNotExist
	}

	files, err := listMarkdownFiles(sectionRoot)
	if err != nil {
		return Page{}, err
	}

	for _, file := range files {
		if file.Slug != slug {
			continue
		}
		page, err := loadPageFromFile(file.Path, titleFromSlug(slug), resolveLinkURL)
		if err != nil {
			return Page{}, err
		}
		return page, nil
	}

	return Page{}, os.ErrNotExist
}

func resolveSectionRoot(contentRoot string, section string) (string, error) {
	candidates := sectionCandidates(section)
	for _, name := range candidates {
		path := filepath.Join(contentRoot, name)
		info, err := os.Stat(path)
		if err == nil && info.IsDir() {
			return path, nil
		}
		if err != nil && !errors.Is(err, os.ErrNotExist) {
			return "", fmt.Errorf("stat section %q: %w", path, err)
		}
	}

	entries, err := os.ReadDir(contentRoot)
	if err != nil {
		if errors.Is(err, os.ErrNotExist) {
			return "", nil
		}
		return "", fmt.Errorf("read content root %q: %w", contentRoot, err)
	}

	candidateSet := map[string]struct{}{}
	for _, candidate := range candidates {
		candidateSet[strings.ToLower(candidate)] = struct{}{}
	}

	for _, entry := range entries {
		if entry.IsDir() {
			if _, ok := candidateSet[strings.ToLower(entry.Name())]; ok {
				return filepath.Join(contentRoot, entry.Name()), nil
			}
			continue
		}
	}

	if section == "wiki" {
		return contentRoot, nil
	}

	return "", nil
}

func listMarkdownFiles(sectionRoot string) ([]contentFile, error) {
	files := make([]contentFile, 0)
	err := filepath.WalkDir(sectionRoot, func(path string, d fs.DirEntry, walkErr error) error {
		if walkErr != nil {
			return walkErr
		}
		if d.IsDir() {
			return nil
		}
		if filepath.Ext(d.Name()) != ".md" {
			return nil
		}

		slug := fileSlug(d.Name())
		if slug == "" {
			return nil
		}
		files = append(files, contentFile{Path: path, Slug: slug})
		return nil
	})
	if err != nil {
		return nil, fmt.Errorf("scan markdown files in %q: %w", sectionRoot, err)
	}

	sort.Slice(files, func(i, j int) bool {
		if files[i].Slug == files[j].Slug {
			return files[i].Path < files[j].Path
		}
		return files[i].Slug < files[j].Slug
	})

	return files, nil
}

func sectionCandidates(section string) []string {
	switch section {
	case "chapters":
		return []string{"chapters", "chapter", "story"}
	case "wiki":
		return []string{"wiki"}
	default:
		return []string{section}
	}
}

func splitFrontmatter(input string) (frontmatter, string) {
	lines := strings.Split(input, "\n")
	if len(lines) == 0 || strings.TrimSpace(lines[0]) != "---" {
		return frontmatter{}, input
	}

	end := -1
	for i := 1; i < len(lines); i++ {
		if strings.TrimSpace(lines[i]) == "---" {
			end = i
			break
		}
	}
	if end == -1 {
		return frontmatter{}, input
	}

	fm := parseFrontmatterLines(lines[1:end])
	body := strings.Join(lines[end+1:], "\n")
	return fm, body
}

func parseFrontmatterLines(lines []string) frontmatter {
	fm := frontmatter{}
	for _, line := range lines {
		trimmed := strings.TrimSpace(line)
		if trimmed == "" {
			continue
		}
		parts := strings.SplitN(trimmed, ":", 2)
		if len(parts) != 2 {
			continue
		}
		key := strings.TrimSpace(strings.ToLower(parts[0]))
		value := strings.TrimSpace(parts[1])
		switch key {
		case "publish":
			fm.Publish = strings.EqualFold(value, "true")
		case "type":
			fm.Type = value
		case "title":
			fm.Title = value
		}
	}
	return fm
}

func splitTitleFromMarkdown(input string) (string, string) {
	lines := strings.Split(input, "\n")
	index := 0
	for index < len(lines) && strings.TrimSpace(lines[index]) == "" {
		index++
	}
	if index < len(lines) {
		trimmed := strings.TrimSpace(lines[index])
		if strings.HasPrefix(trimmed, "# ") {
			title := strings.TrimSpace(strings.TrimPrefix(trimmed, "# "))
			bodyLines := append([]string{}, lines[:index]...)
			bodyLines = append(bodyLines, lines[index+1:]...)
			body := strings.Join(bodyLines, "\n")
			body = strings.TrimLeft(body, "\n")
			return title, body
		}
	}
	return "", input
}

func validateContentLinks(root string) error {
	wikiRoot, err := resolveSectionRoot(root, "wiki")
	if err != nil {
		return err
	}

	targets := map[string]struct{}{}
	references := map[string][]string{}

	err = filepath.WalkDir(root, func(path string, d fs.DirEntry, walkErr error) error {
		if walkErr != nil {
			return walkErr
		}
		if d.IsDir() {
			return nil
		}
		if filepath.Ext(path) != ".md" {
			return nil
		}

		rel, err := filepath.Rel(root, path)
		if err != nil {
			return fmt.Errorf("resolve path %q: %w", path, err)
		}
		if strings.HasPrefix(rel, "..") {
			return nil
		}

		raw, err := os.ReadFile(path)
		if err != nil {
			return fmt.Errorf("read markdown %q: %w", path, err)
		}

		fm, body := splitFrontmatter(string(raw))
		if !fm.Publish {
			return nil
		}

		if wikiRoot != "" && isWithinDir(wikiRoot, path) {
			slug := fileSlug(filepath.Base(path))
			if slug != "" {
				targets[slug] = struct{}{}
			}
		}

		refs := extractObsidianLinkTargets(body)
		if len(refs) > 0 {
			references[filepath.ToSlash(path)] = refs
		}

		return nil
	})
	if err != nil {
		return fmt.Errorf("scan content: %w", err)
	}

	missingSet := map[string]struct{}{}
	for source, refs := range references {
		for _, ref := range refs {
			slug := slugFromTitle(ref)
			if slug == "" {
				continue
			}
			if _, ok := targets[slug]; ok {
				continue
			}
			missingSet[fmt.Sprintf("%s -> [[%s]] (expected wiki/%s.md)", source, ref, slug)] = struct{}{}
		}
	}

	missing := make([]string, 0, len(missingSet))
	for item := range missingSet {
		missing = append(missing, item)
	}

	if len(missing) == 0 {
		return nil
	}

	sort.Strings(missing)
	return fmt.Errorf("broken obsidian links:\n- %s", strings.Join(missing, "\n- "))
}

func isWithinDir(dir string, path string) bool {
	rel, err := filepath.Rel(dir, path)
	if err != nil {
		return false
	}
	return rel != "." && !strings.HasPrefix(rel, "..")
}

func fileSlug(name string) string {
	base := strings.TrimSuffix(name, filepath.Ext(name))
	return slugFromTitle(base)
}

func buildObsidianLinkResolver(contentRoot string) (func(string) string, error) {
	publishedWikiSlugs, err := loadPublishedSlugSet(contentRoot, "wiki")
	if err != nil {
		return nil, err
	}
	publishedChapterSlugs, err := loadPublishedSlugSet(contentRoot, "chapters")
	if err != nil {
		return nil, err
	}
	allWikiSlugs, err := loadSlugSet(contentRoot, "wiki", false)
	if err != nil {
		return nil, err
	}
	allChapterSlugs, err := loadSlugSet(contentRoot, "chapters", false)
	if err != nil {
		return nil, err
	}

	return func(target string) string {
		slug := slugFromTitle(target)
		if slug == "" {
			return ""
		}
		if _, ok := publishedChapterSlugs[slug]; ok {
			return "/chapters/" + slug
		}
		if _, ok := publishedWikiSlugs[slug]; ok {
			return "/wiki/" + slug
		}
		if _, ok := allChapterSlugs[slug]; ok {
			return ""
		}
		if _, ok := allWikiSlugs[slug]; ok {
			return ""
		}
		return "/wiki/" + slug
	}, nil
}

func loadPublishedSlugSet(contentRoot string, section string) (map[string]struct{}, error) {
	return loadSlugSet(contentRoot, section, true)
}

func loadSlugSet(contentRoot string, section string, onlyPublished bool) (map[string]struct{}, error) {
	set := map[string]struct{}{}
	sectionRoot, err := resolveSectionRoot(contentRoot, section)
	if err != nil {
		return nil, err
	}
	if sectionRoot == "" {
		return set, nil
	}

	files, err := listMarkdownFiles(sectionRoot)
	if err != nil {
		return nil, err
	}

	for _, file := range files {
		raw, err := os.ReadFile(file.Path)
		if err != nil {
			return nil, fmt.Errorf("read markdown %q: %w", file.Path, err)
		}
		fm, _ := splitFrontmatter(string(raw))
		if !onlyPublished || fm.Publish {
			set[file.Slug] = struct{}{}
		}
	}

	return set, nil
}

func renderMarkdown(input string) (string, error) {
	var buf bytes.Buffer
	if err := markdownRenderer.Convert([]byte(input), &buf); err != nil {
		return "", err
	}
	return buf.String(), nil
}

var obsidianLinkPattern = regexp.MustCompile(`\[\[([^\]|]+)(\|([^\]]+))?\]\]`)

func replaceObsidianLinks(input string) string {
	return replaceObsidianLinksResolved(input, nil)
}

func replaceObsidianLinksResolved(input string, resolveLinkURL func(string) string) string {
	return obsidianLinkPattern.ReplaceAllStringFunc(input, func(match string) string {
		parts := obsidianLinkPattern.FindStringSubmatch(match)
		if len(parts) < 2 {
			return match
		}
		target := strings.TrimSpace(parts[1])
		if target == "" {
			return match
		}
		display := target
		if len(parts) > 3 && strings.TrimSpace(parts[3]) != "" {
			display = strings.TrimSpace(parts[3])
		}
		slug := slugFromTitle(target)
		if slug == "" {
			return display
		}
		url := "/wiki/" + slug
		if resolveLinkURL != nil {
			resolved := resolveLinkURL(target)
			if resolved == "" {
				return fmt.Sprintf(`<span class="lore-link lore-link-disabled">%s</span>`, html.EscapeString(display))
			}
			url = resolved
		}
		return fmt.Sprintf(`<a class="lore-link" href="%s">%s</a>`, url, html.EscapeString(display))
	})
}

func extractObsidianLinkTargets(input string) []string {
	matches := obsidianLinkPattern.FindAllStringSubmatch(input, -1)
	targets := make([]string, 0, len(matches))
	for _, match := range matches {
		if len(match) < 2 {
			continue
		}
		target := strings.TrimSpace(match[1])
		if target == "" {
			continue
		}
		targets = append(targets, target)
	}
	return targets
}

func slugFromTitle(title string) string {
	trimmed := strings.TrimSpace(strings.ToLower(title))
	if trimmed == "" {
		return ""
	}

	var builder strings.Builder
	builder.Grow(len(trimmed))
	lastDash := false
	for _, r := range trimmed {
		if r >= 'a' && r <= 'z' || r >= '0' && r <= '9' {
			builder.WriteRune(r)
			lastDash = false
			continue
		}
		if r == ' ' || r == '-' || r == '_' {
			if builder.Len() == 0 || lastDash {
				continue
			}
			builder.WriteByte('-')
			lastDash = true
		}
	}

	return strings.Trim(builder.String(), "-")
}
