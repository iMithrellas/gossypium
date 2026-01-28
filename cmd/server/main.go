package main

import (
	"html/template"
	"net/http"
	"path/filepath"
	"strings"

	"github.com/go-chi/chi/v5"
)

type Page struct {
	Title    string
	Body     template.HTML
	LoreMode bool
}

func main() {
	r := chi.NewRouter()

	r.Get("/", func(w http.ResponseWriter, r *http.Request) {
		http.Redirect(w, r, "/chapters/intro", http.StatusFound)
	})

	r.Get("/chapters/{slug}", func(w http.ResponseWriter, r *http.Request) {
		slug := chi.URLParam(r, "slug")
		render(w, "chapter", Page{
			Title: titleFromSlug(slug),
			Body:  template.HTML("<p>Chapter content will render here.</p>"),
		})
	})

	r.Get("/wiki/{slug}", func(w http.ResponseWriter, r *http.Request) {
		slug := chi.URLParam(r, "slug")
		render(w, "wiki", Page{
			Title: titleFromSlug(slug),
			Body:  template.HTML("<p>Wiki content will render here.</p>"),
		})
	})

	r.Get("/notes", func(w http.ResponseWriter, r *http.Request) {
		render(w, "chapter", Page{
			Title: "Notes",
			Body:  template.HTML("<p>Notes UI will render here.</p>"),
		})
	})

	r.Handle("/static/*", http.StripPrefix("/static/", http.FileServer(http.Dir("static"))))

	http.ListenAndServe(":8080", r)
}

func render(w http.ResponseWriter, name string, data Page) {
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
