// Optional end-to-end coverage. Run from the repository root after building
// gossypium_cli. Only Node's built-ins and a local ChromeDriver are needed.
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { once } from "node:events";
import { cp, mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { test } from "node:test";
import { setTimeout as delay } from "node:timers/promises";
import { pathToFileURL } from "node:url";

const cli = resolve(process.env.CARGO_TARGET_DIR || "target", "debug/gossypium");
// Give the synthetic key presses a fixed layout independent of the desktop.
const env = { ...process.env, XKB_DEFAULT_LAYOUT: "us", XKB_DEFAULT_VARIANT: "" };
delete env.DISPLAY;
delete env.WAYLAND_DISPLAY;
delete env.GOSSYPIUM_CONTENT_DIR;
delete env.GOSSYPIUM_STRICT_LINKS;

async function until(description, check) {
  const end = Date.now() + 20000;
  while (Date.now() < end) {
    const value = await check();
    if (value) return value;
    await delay(80);
  }
  assert.fail("Timed out waiting for " + description);
}

// Let each server bind its own unused port. Keep its diagnostics separate
// from the pages under test. Stop only the subprocesses this test started.
function service(program, args) {
  const child = spawn(program, args, { env, stdio: ["ignore", "pipe", "pipe"] });
  let log = "";
  let failure;
  child.on("error", error => { failure = error; });
  child.stdout.on("data", bytes => { log += bytes; });
  child.stderr.on("data", bytes => { log += bytes; });
  return {
    wait(pattern) {
      return until(String(pattern), () => {
        if (failure) throw failure;
        if (child.exitCode !== null) assert.fail(log);
        return log.match(pattern);
      });
    },
    async stop() {
      if (child.exitCode !== null || !child.pid) return;
      const done = once(child, "exit");
      child.kill();
      await done;
    },
  };
}

async function browser(driver, root) {
  const [, port] = await driver.wait(/started successfully on port (\d+)/i);
  const base = "http://127.0.0.1:" + port + "/session";
  async function request(url, data, method = "POST") {
    const response = await fetch(url, {
      method,
      signal: AbortSignal.timeout(20000),
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(data),
    });
    const { value } = await response.json();
    assert.ok(response.ok, value?.message ?? url);
    return value;
  }
  const options = {
    args: [
      "--headless", "--disable-gpu", "--no-first-run", "--disable-extensions",
      "--disable-background-networking", "--disable-sync", "--num-raster-threads=1",
      "--renderer-process-limit=1", "--window-size=1280,950",
      "--user-data-dir=" + join(root, "profile"),
      "--host-resolver-rules=MAP * ~NOTFOUND, EXCLUDE 127.0.0.1, EXCLUDE localhost",
    ],
  };
  if (process.env.CHROME_BIN) options.binary = process.env.CHROME_BIN;
  const session = await request(base, {
    capabilities: { alwaysMatch: { browserName: "chrome", "goog:chromeOptions": options } },
  });
  const url = base + "/" + session.sessionId;
  const post = (path, data) => request(url + "/" + path, data);
  const evaluate = (script, ...args) => post("execute/sync", { script: "return " + script, args });
  const emulate = (cmd, params) => post("goog/cdp/execute", { cmd: "Emulation." + cmd, params });
  const keys = text => post("actions", {
    actions: [{
      type: "key", id: "keyboard",
      actions: [...text].flatMap(value => [{ type: "keyDown", value }, { type: "keyUp", value }]),
    }],
  });
  return {
    evaluate, keys, emulate,
    open: url => post("url", { url }),
    close: () => request(url, undefined, "DELETE"),
    async hover(selector) {
      const origin = await post("element", { using: "css selector", value: selector });
      await post("actions", { actions: [{
        type: "pointer", id: "mouse", parameters: { pointerType: "mouse" },
        actions: [{ type: "pointerMove", x: 0, y: 0, duration: 100, origin }],
      }] });
    },
    async search(query, expected) {
      await keys("/" + query);
      await until("top search hit " + expected, async () =>
        (await evaluate("document.querySelector('dialog[open] li strong')?.textContent")) === expected);
    },
    async fit(width) {
      await emulate("setDeviceMetricsOverride", { width, height: 840, deviceScaleFactor: 1, mobile: false });
      await until("page fitting width " + width, () =>
        evaluate("innerWidth === arguments[0] && document.documentElement.scrollWidth <= innerWidth", width));
    },
  };
}

test("reader preferences, previews, live edits and offline wiki navigation", async () => {
  const root = await mkdtemp(join(tmpdir(), "gossypium-browser-"));
  const novel = join(root, "novel");
  const game = join(root, "game");
  let server, driver, page;
  try {
    await cp("examples/novel/content", join(novel, "content"), { recursive: true });
    const config = join(novel, "gossypium.toml");
    await cp("examples/novel/gossypium.toml", config);
    execFileSync(cli, ["build", "--config", "examples/game/gossypium.toml", "--strict", "--output", game], { env });
    server = service(cli, ["serve", "--strict", "--config", config, "--addr", "127.0.0.1:0"]);
    const [, site] = await server.wait(/Serving (http:\/\/127\.0\.0\.1:\d+)/);
    driver = service(process.env.CHROMEDRIVER || "chromedriver", ["--port=0"]);
    page = await browser(driver, root);
    const { evaluate, open, emulate, keys } = page;
    await emulate("setFocusEmulationEnabled", { enabled: true });
    await emulate("setEmulatedMedia", { features: [{ name: "prefers-color-scheme", value: "light" }] });
    await open(site);
    assert.equal(await evaluate("location.pathname"), "/chapters");
    const chapter = site + "/chapters/the-bell";
    await open(chapter);
    assert.equal(await evaluate("document.querySelector('h1').textContent"), "The Bell");
    assert.equal(await evaluate("document.body.textContent.includes('Early reader question')"), false);
    const lore = "document.querySelector('.lore-link')";
    assert.equal(await evaluate(lore + ".hasAttribute('href')"), false);
    await keys("l");
    assert.equal(await evaluate(lore + ".getAttribute('href')"), "/wiki/lark-quay");
    await evaluate(lore + ".focus()");
    const preview = "document.querySelector('[role=tooltip]')";
    assert.match(await evaluate(preview + ".textContent"), /post office/);
    await evaluate(lore + ".blur()");
    assert.ok(await evaluate(preview + ".hidden"));
    await page.hover(".lore-link");
    assert.equal(await evaluate(preview + ".hidden"), false);
    await evaluate("document.querySelector('[data-action=scheme]').click()");
    await open(chapter);
    assert.equal(await evaluate("document.documentElement.dataset.scheme"), "dark");
    assert.ok(await evaluate(lore + ".hasAttribute('href')"));
    await page.search("bell", "The Bell");
    await keys("\uE00C"); // Escape

    // Only the temporary copy is edited. Invalid edits leave the last
    // published snapshot available until a valid edit replaces it.
    const path = join(novel, "content/Story/01 The Crossing/The Bell.md");
    const original = await readFile(path, "utf8");
    const visible = text => evaluate("document.body?.innerText.includes(arguments[0])", text);
    await writeFile(path, original + "\nThe new shipping schedule.\n");
    await until("live edit", () => visible("shipping schedule"));
    await writeFile(path, original + "\n:::only public\nInvalid content");
    await server.wait(/Keeping the previous website/);
    assert.ok(await visible("shipping schedule"));
    assert.equal(await visible("Invalid content"), false);
    await writeFile(path, original + "\nRecovered now.\n");
    await until("recovery", () => visible("Recovered now"));
    await page.fit(420);

    await open(pathToFileURL(join(game, "index.html")).href);
    await page.search("shortens", "The Foundry Handbook");
    await keys("\uE007");
    await until("readable game values", () => visible("Current damage is 18 per strike."));
    assert.ok(await visible("bring two steel ingots"));
    assert.ok(await visible("Opening the gate shortens it to eight."));
    assert.equal(await visible("steel_sword"), false);
    assert.equal(await visible("pathfinding_demo"), false);
    await page.search("steel sword", "Steel Sword");
    await keys("\uE007"); // Enter
    await until("local image", () => evaluate(
      "location.pathname.endsWith('/wiki/steel-sword/index.html') && document.querySelector('.prose img')?.naturalWidth > 0"));
    for (const width of [380, 700, 1100]) await page.fit(width);
  } finally {
    try {
      await page?.close();
    } finally {
      await Promise.all([driver?.stop(), server?.stop()]);
      await rm(root, { recursive: true, force: true });
    }
  }
});
