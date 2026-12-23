(() => {
  "use strict";

  const scriptURL = document.currentScript.src;
  const root = document.documentElement;
  const byId = name => document.getElementById("g:" + name);
  const action = name => document.querySelector('[data-action="' + name + '"]');

  // Keep the legacy web routes in the source. When reading directly from
  // disk, the browser needs the actual index file, including for search hits.
  function pageURL(route) {
    if (location.protocol !== "file:") return route;
    const [path, fragment] = route.split("#");
    if (path !== "/" && !/^\/(chapters|wiki)(\/[^/]+)?$/.test(path)) return route;
    const directory = path === "/" ? "" : path.slice(1) + "/";
    return new URL("../" + directory + "index.html" + (fragment ? "#" + fragment : ""), scriptURL).href;
  }

  if (location.protocol === "file:") {
    for (const link of document.querySelectorAll('a[href^="/"]')) {
      link.href = pageURL(link.getAttribute("href"));
    }
  }

  // Private browsing and some file: origins disallow storage.
  function read(key) {
    try { return localStorage.getItem("gossypium." + key); } catch { return null; }
  }
  function save(key, value) {
    try { localStorage.setItem("gossypium." + key, value); } catch { /* session only */ }
  }

  const scheme = action("scheme");
  const systemDark = matchMedia("(prefers-color-scheme: dark)");
  let preferred = read("scheme");
  function applyScheme() {
    const dark = preferred ? preferred === "dark" : systemDark.matches;
    root.dataset.scheme = dark ? "dark" : "light";
    scheme.setAttribute("aria-pressed", String(dark));
  }
  applyScheme();
  scheme.hidden = false;
  scheme.addEventListener("click", () => {
    preferred = root.dataset.scheme === "dark" ? "light" : "dark";
    save("scheme", preferred);
    applyScheme();
  });
  systemDark.addEventListener("change", applyScheme);

  if (root.dataset.layout === "wiki") {
    const wide = matchMedia("(min-width: 62rem)");
    function fitRail() {
      for (const panel of document.querySelectorAll(".rail details")) panel.open = wide.matches;
    }
    fitRail();
    wide.addEventListener("change", fitRail);
  }

  // Reveal targets inside folded callouts on direct visits and TOC clicks.
  function reveal() {
    if (!location.hash) return;
    let target;
    try { target = document.getElementById(decodeURIComponent(location.hash.slice(1))); }
    catch { return; }
    if (!target) return;
    let folded;
    let changed = false;
    while ((folded = target.closest("details:not([open])"))) {
      folded.open = true;
      changed = true;
    }
    if (changed) target.scrollIntoView();
  }
  window.addEventListener("hashchange", reveal);
  reveal();

  const tip = document.createElement("div");
  tip.className = "preview";
  tip.id = "g:preview";
  tip.setAttribute("role", "tooltip");
  tip.hidden = true;
  document.body.append(tip);
  let active;
  let timer;
  function dismiss() {
    clearTimeout(timer);
    if (active) active.removeAttribute("aria-describedby");
    active = null;
    tip.hidden = true;
  }

  function showPreview(link) {
    clearTimeout(timer);
    if (link === active) return;
    dismiss();
    const title = document.createElement("strong");
    title.textContent = link.dataset.previewTitle;
    const excerpt = document.createElement("span");
    excerpt.textContent = link.dataset.preview;
    tip.replaceChildren(title, excerpt);
    tip.hidden = false;
    const rect = link.getBoundingClientRect();
    const x = Math.min(rect.left, innerWidth - tip.offsetWidth - 12);
    const y = rect.bottom + 8 + tip.offsetHeight > innerHeight - 12
      ? rect.top - tip.offsetHeight - 8 : rect.bottom + 8;
    tip.style.left = Math.max(12, x) + "px";
    tip.style.top = Math.max(12, y) + "px";
    link.setAttribute("aria-describedby", tip.id);
    active = link;
  }

  const previewLink = 'a[href][data-preview]';
  document.addEventListener("pointerover", event => {
    if (event.pointerType === "touch") return;
    const link = event.target.closest(previewLink);
    if (link) showPreview(link);
  });
  document.addEventListener("pointerout", event => {
    if (active && active.contains(event.target) && !active.contains(event.relatedTarget)) {
      timer = setTimeout(dismiss, 180);
    }
  });
  tip.addEventListener("pointerenter", () => clearTimeout(timer));
  tip.addEventListener("pointerleave", dismiss);
  document.addEventListener("focusin", event => {
    const link = event.target.closest(previewLink);
    if (link) showPreview(link);
  });
  document.addEventListener("focusout", dismiss);
  window.addEventListener("scroll", dismiss, { passive: true });
  window.addEventListener("resize", dismiss);

  const lore = action("toggle-lore");
  if (lore) {
    const links = Array.from(document.querySelectorAll("a.lore-link"), link => ({
      link, href: link.getAttribute("href"), title: link.getAttribute("title")
    }));
    let preference = read("lore");
    // Keep an existing Go reader's choice without requiring cookies.
    if (preference === null) {
      try {
        if (document.cookie.split(";").some(pair => pair.trim() === "gossypium_lore=on")) {
          preference = "on";
          save("lore", preference);
        }
      } catch { /* cookies may be blocked */ }
    }
    let enabled = preference === "on";
    function applyLore() {
      dismiss();
      lore.setAttribute("aria-pressed", String(enabled));
      for (const { link, href, title } of links) {
        // Removing href also takes an inactive link out of keyboard navigation.
        if (enabled) {
          link.setAttribute("href", href);
          if (title) link.setAttribute("title", title);
        } else {
          link.removeAttribute("href");
          link.removeAttribute("title");
        }
      }
    }
    applyLore();
    lore.hidden = false;
    lore.addEventListener("click", () => {
      enabled = !enabled;
      save("lore", enabled ? "on" : "off");
      applyLore();
    });
  }

  const search = action("search");
  const dialog = byId("search");
  const query = byId("query");
  const status = byId("status");
  const results = byId("results");
  const more = byId("more");
  let pages, postings, terms;
  let loading = false;
  let hits = [];
  let shown = 0;

  // Mirror the runtime's weighted intersection of distinct word prefixes.
  function lowerBound(prefix) {
    let lo = 0, hi = terms.length;
    while (lo < hi) {
      const mid = Math.floor((lo + hi) / 2);
      if (terms[mid] < prefix) lo = mid + 1;
      else hi = mid;
    }
    return lo;
  }

  function ranked(words) {
    let scores;
    for (const prefix of words) {
      const next = new Map();
      for (let i = lowerBound(prefix); i < terms.length && terms[i].startsWith(prefix); i++) {
        for (const [id, weight] of Object.entries(postings[terms[i]])) {
          if (!pages.has(id) || (scores && !scores.has(id))) continue;
          next.set(id, (next.get(id) ?? scores?.get(id) ?? 0) + weight);
        }
      }
      if (!next.size) return [];
      scores = next;
    }
    return Array.from(scores.keys()).sort((a, b) => scores.get(b) - scores.get(a) || (a < b ? -1 : a > b ? 1 : 0));
  }

  function appendMatches() {
    const end = Math.min(shown + 30, hits.length);
    const batch = document.createDocumentFragment();
    for (; shown < end; shown++) {
      const page = pages.get(hits[shown]);
      const row = document.createElement("li");
      const link = document.createElement("a");
      link.href = pageURL(page.url);
      const section = document.createElement("small");
      section.textContent = page.section;
      const title = document.createElement("strong");
      title.textContent = page.title;
      const excerpt = document.createElement("span");
      excerpt.className = "excerpt";
      excerpt.textContent = page.preview;
      link.append(section, title, excerpt);
      row.append(link);
      batch.append(row);
    }
    results.append(batch);
    more.hidden = shown >= hits.length;
  }

  function updateResults() {
    if (!pages) return;
    results.replaceChildren();
    more.hidden = true;
    shown = 0;
    const words = new Set((query.value.match(/[\p{Alphabetic}\p{Number}]+/gu) || []).map(s => s.toLowerCase()));
    if (!words.size) {
      status.textContent = "Type a title or a few words from the text.";
      return;
    }
    hits = ranked(words);
    status.textContent = hits.length === 0 ? "No matches found." : hits.length + (hits.length === 1 ? " result" : " results");
    appendMatches();
  }

  function openSearch() {
    dismiss();
    dialog.showModal();
    query.focus();
    query.select();
    if (pages) return updateResults();
    if (loading) return;
    loading = true;
    status.textContent = "Loading search…";
    const data = document.createElement("script");
    data.src = new URL("search.js", scriptURL).href;
    data.onload = () => {
      const [index, summaries] = data.searchIndex;
      postings = index;
      terms = Object.keys(index).sort();
      pages = new Map(Object.entries(summaries));
      loading = false;
      data.remove();
      updateResults();
    };
    data.onerror = () => {
      status.textContent = "Search could not load. Reopen search to try again.";
      loading = false;
      data.remove();
    };
    document.head.append(data);
  }

  if (dialog.showModal) {
    search.hidden = false;
    search.addEventListener("click", openSearch);
    query.addEventListener("input", updateResults);
    query.addEventListener("keydown", event => {
      if (event.isComposing) return;
      const first = results.querySelector("a");
      if (!first) return;
      if (event.key === "Enter") first.click();
      if (event.key === "ArrowDown") {
        event.preventDefault();
        first.focus();
      }
    });
    results.addEventListener("keydown", event => {
      if (event.altKey || event.ctrlKey || event.metaKey || event.shiftKey) return;
      const row = event.target.closest("li");
      if (!row) return;
      if (event.key === "ArrowUp") {
        event.preventDefault();
        (row.previousElementSibling?.firstElementChild || query).focus();
      } else if (event.key === "ArrowDown") {
        event.preventDefault();
        const next = row.nextElementSibling?.firstElementChild;
        if (next) next.focus();
        else if (!more.hidden) more.focus();
      }
    });
    more.addEventListener("click", () => {
      const firstNew = shown;
      appendMatches();
      results.children[firstNew].querySelector("a").focus();
    });
  }

  document.addEventListener("keydown", event => {
    if (event.key === "Escape") dismiss();
    if (event.defaultPrevented || event.repeat || event.isComposing || dialog.open ||
        event.metaKey || event.ctrlKey || event.altKey || event.target.isContentEditable ||
        event.target.closest?.("input, textarea, select, [role=textbox]")) return;
    if (lore && event.key.toLowerCase() === "l") lore.click();
    if (event.key === "/" && !search.hidden) {
      event.preventDefault();
      openSearch();
    }
  });
})();
