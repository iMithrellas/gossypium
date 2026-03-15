package main

import (
	"os"
	"path/filepath"
	"strings"
	"testing"
	"time"
)

func TestContentBroadcasterNotifyReload(t *testing.T) {
	b := newContentBroadcaster()
	id, ch, version := b.Subscribe()
	defer b.Unsubscribe(id)

	if version != 0 {
		t.Fatalf("initial version = %d, want 0", version)
	}

	b.NotifyReload()

	select {
	case got := <-ch:
		if got != 1 {
			t.Fatalf("reload version = %d, want 1", got)
		}
	case <-time.After(100 * time.Millisecond):
		t.Fatal("timed out waiting for reload event")
	}
}

func TestSplitFrontmatter(t *testing.T) {
	tests := []struct {
		name     string
		input    string
		wantFM   frontmatter
		wantBody string
	}{
		{
			name:     "parses publish and type",
			input:    "---\npublish: true\ntype: wiki\n---\n\n# Hello\n",
			wantFM:   frontmatter{Publish: true, Type: "wiki"},
			wantBody: "\n# Hello\n",
		},
		{
			name:     "returns input when no frontmatter",
			input:    "# Hello\n",
			wantFM:   frontmatter{},
			wantBody: "# Hello\n",
		},
		{
			name:     "returns input when frontmatter is unclosed",
			input:    "---\npublish: true\n# Hello\n",
			wantFM:   frontmatter{},
			wantBody: "---\npublish: true\n# Hello\n",
		},
	}

	for _, tt := range tests {
		t.Run(tt.name, func(t *testing.T) {
			gotFM, gotBody := splitFrontmatter(tt.input)
			if gotFM != tt.wantFM {
				t.Fatalf("splitFrontmatter() frontmatter = %#v, want %#v", gotFM, tt.wantFM)
			}
			if gotBody != tt.wantBody {
				t.Fatalf("splitFrontmatter() body = %q, want %q", gotBody, tt.wantBody)
			}
		})
	}
}

func TestSplitTitleFromMarkdown(t *testing.T) {
	tests := []struct {
		name      string
		input     string
		wantTitle string
		wantBody  string
	}{
		{
			name:      "extracts h1 title",
			input:     "# Intro\n\nBody\n",
			wantTitle: "Intro",
			wantBody:  "Body\n",
		},
		{
			name:      "extracts h1 after leading blank lines",
			input:     "\n\n# Intro\n\nBody\n",
			wantTitle: "Intro",
			wantBody:  "Body\n",
		},
		{
			name:      "does not treat h2 as title",
			input:     "## Intro\n\nBody\n",
			wantTitle: "",
			wantBody:  "## Intro\n\nBody\n",
		},
	}

	for _, tt := range tests {
		t.Run(tt.name, func(t *testing.T) {
			gotTitle, gotBody := splitTitleFromMarkdown(tt.input)
			if gotTitle != tt.wantTitle {
				t.Fatalf("splitTitleFromMarkdown() title = %q, want %q", gotTitle, tt.wantTitle)
			}
			if gotBody != tt.wantBody {
				t.Fatalf("splitTitleFromMarkdown() body = %q, want %q", gotBody, tt.wantBody)
			}
		})
	}
}

func TestReplaceObsidianLinks(t *testing.T) {
	tests := []struct {
		name  string
		input string
		want  string
	}{
		{
			name:  "replaces plain link",
			input: "See [[Calendar System]].",
			want:  "See <a class=\"lore-link\" href=\"/wiki/calendar-system\">Calendar System</a>.",
		},
		{
			name:  "replaces piped link",
			input: "See [[Calendar System|the calendar]].",
			want:  "See <a class=\"lore-link\" href=\"/wiki/calendar-system\">the calendar</a>.",
		},
		{
			name:  "escapes rendered label",
			input: "See [[Calendar System|<b>unsafe</b>]].",
			want:  "See <a class=\"lore-link\" href=\"/wiki/calendar-system\">&lt;b&gt;unsafe&lt;/b&gt;</a>.",
		},
	}

	for _, tt := range tests {
		t.Run(tt.name, func(t *testing.T) {
			got := replaceObsidianLinks(tt.input)
			if got != tt.want {
				t.Fatalf("replaceObsidianLinks() = %q, want %q", got, tt.want)
			}
		})
	}
}

func TestReplaceObsidianLinksResolvedDisablesUnpublished(t *testing.T) {
	got := replaceObsidianLinksResolved("See [[Hidden Page]].", func(target string) string {
		if target == "Hidden Page" {
			return ""
		}
		return "/wiki/hidden-page"
	})
	want := "See <span class=\"lore-link lore-link-disabled\">Hidden Page</span>."
	if got != want {
		t.Fatalf("replaceObsidianLinksResolved() = %q, want %q", got, want)
	}
}

func TestSlugFromTitle(t *testing.T) {
	tests := []struct {
		name  string
		input string
		want  string
	}{
		{name: "simple title", input: "Calendar System", want: "calendar-system"},
		{name: "trim and collapse separators", input: "  A__B -- C  ", want: "a-b-c"},
		{name: "strips punctuation", input: "Purge of Faith!", want: "purge-of-faith"},
		{name: "empty input", input: "   ", want: ""},
	}

	for _, tt := range tests {
		t.Run(tt.name, func(t *testing.T) {
			got := slugFromTitle(tt.input)
			if got != tt.want {
				t.Fatalf("slugFromTitle() = %q, want %q", got, tt.want)
			}
		})
	}
}

func TestValidateContentLinks(t *testing.T) {
	root := t.TempDir()

	mustWriteFile(t, filepath.Join(root, "wiki", "calendar-system.md"), "---\npublish: true\ntype: wiki\n---\n# Calendar System\n")
	mustWriteFile(t, filepath.Join(root, "wiki", "continent-a.md"), "---\npublish: false\ntype: wiki\n---\n# Continent A\n")
	mustWriteFile(t, filepath.Join(root, "chapters", "intro.md"), "---\npublish: true\ntype: chapter\n---\n# Intro\nSee [[Calendar System]] and [[Continent A]].\n")

	err := validateContentLinks(root)
	if err == nil {
		t.Fatal("validateContentLinks() error = nil, want error")
	}

	msg := err.Error()
	if !strings.Contains(msg, "chapters/intro.md") {
		t.Fatalf("validateContentLinks() error = %q, want source path", msg)
	}
	if !strings.Contains(msg, "[[Continent A]]") {
		t.Fatalf("validateContentLinks() error = %q, want missing link target", msg)
	}
	if strings.Contains(msg, "[[Calendar System]]") {
		t.Fatalf("validateContentLinks() error = %q, expected existing link to pass", msg)
	}
}

func TestLoadPageBySlugFlexibleSections(t *testing.T) {
	root := t.TempDir()

	mustWriteFile(t, filepath.Join(root, "Wiki", "World", "Calendar System.md"), "---\npublish: true\ntype: wiki\n---\n# Calendar System\n")
	mustWriteFile(t, filepath.Join(root, "Story", "Arc 01", "Intro.md"), "---\npublish: true\ntype: chapter\n---\n# Intro\n")

	wikiPage, err := loadPageBySlug(root, "wiki", "calendar-system", nil)
	if err != nil {
		t.Fatalf("loadPageBySlug(wiki): %v", err)
	}
	if wikiPage.Title != "Calendar System" {
		t.Fatalf("loadPageBySlug(wiki) title = %q, want %q", wikiPage.Title, "Calendar System")
	}

	chapterPage, err := loadPageBySlug(root, "chapters", "intro", nil)
	if err != nil {
		t.Fatalf("loadPageBySlug(chapters): %v", err)
	}
	if chapterPage.Title != "Intro" {
		t.Fatalf("loadPageBySlug(chapters) title = %q, want %q", chapterPage.Title, "Intro")
	}
}

func TestBuildObsidianLinkResolverDisablesUnpublished(t *testing.T) {
	root := t.TempDir()

	mustWriteFile(t, filepath.Join(root, "Wiki", "Visible.md"), "---\npublish: true\ntype: wiki\n---\n# Visible\n")
	mustWriteFile(t, filepath.Join(root, "Wiki", "Hidden.md"), "---\npublish: false\ntype: wiki\n---\n# Hidden\n")
	mustWriteFile(t, filepath.Join(root, "Story", "Live Chapter.md"), "---\npublish: true\ntype: chapter\n---\n# Live Chapter\n")
	mustWriteFile(t, filepath.Join(root, "Story", "Draft Chapter.md"), "---\npublish: false\ntype: chapter\n---\n# Draft Chapter\n")

	resolve, err := buildObsidianLinkResolver(root)
	if err != nil {
		t.Fatalf("buildObsidianLinkResolver() error = %v", err)
	}

	if got := resolve("Visible"); got != "/wiki/visible" {
		t.Fatalf("resolve(Visible) = %q, want %q", got, "/wiki/visible")
	}
	if got := resolve("Live Chapter"); got != "/chapters/live-chapter" {
		t.Fatalf("resolve(Live Chapter) = %q, want %q", got, "/chapters/live-chapter")
	}
	if got := resolve("Hidden"); got != "" {
		t.Fatalf("resolve(Hidden) = %q, want empty (disabled)", got)
	}
	if got := resolve("Draft Chapter"); got != "" {
		t.Fatalf("resolve(Draft Chapter) = %q, want empty (disabled)", got)
	}
}

func TestContentFingerprintChangesOnMarkdownEdit(t *testing.T) {
	root := t.TempDir()
	path := filepath.Join(root, "Wiki", "Test.md")
	mustWriteFile(t, path, "---\npublish: true\ntype: wiki\n---\n# Test\n")

	first, err := contentFingerprint(root)
	if err != nil {
		t.Fatalf("contentFingerprint() first error = %v", err)
	}

	time.Sleep(2 * time.Millisecond)
	mustWriteFile(t, path, "---\npublish: true\ntype: wiki\n---\n# Test\n\nUpdated\n")

	second, err := contentFingerprint(root)
	if err != nil {
		t.Fatalf("contentFingerprint() second error = %v", err)
	}

	if first == second {
		t.Fatalf("contentFingerprint() unchanged after edit: %d", first)
	}
}

func TestRenderMarkdownPreservesLineEndings(t *testing.T) {
	rendered, err := renderMarkdown("first line\nsecond line")
	if err != nil {
		t.Fatalf("renderMarkdown() error = %v", err)
	}

	if !strings.Contains(rendered, "first line<br") {
		t.Fatalf("renderMarkdown() = %q, want soft line break rendered as <br>", rendered)
	}
}

func mustWriteFile(t *testing.T, path string, content string) {
	t.Helper()
	if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
		t.Fatalf("MkdirAll(%q): %v", path, err)
	}
	if err := os.WriteFile(path, []byte(content), 0o644); err != nil {
		t.Fatalf("WriteFile(%q): %v", path, err)
	}
}
