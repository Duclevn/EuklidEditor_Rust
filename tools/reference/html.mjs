// node html.mjs OUT-FOLDER -   HTML files (list on stdin) as the viewer of 1.1.1 hands them to its frame, drawn by the browser: OUT/N.png, 900 wide, at most 6000 tall
import chromium from "./npm/node_modules/@sparticuz/chromium/build/index.js";
import puppeteer from "./npm/node_modules/puppeteer-core/lib/puppeteer/puppeteer-core.js";
import fs from "node:fs"; import path from "node:path"; import { fileURLToPath } from "node:url";
const root = path.join(path.dirname(fileURLToPath(import.meta.url)), "old/preview");
const [out, ...rest] = process.argv.slice(2), format = "html";
const files = rest[0] === "-" ? fs.readFileSync(0, "utf8").split("\n").filter(Boolean) : rest;
const TOK = (fs.readFileSync("/home/user/orig/EuklidEditor-1.1.1-source/viewer/renderer/src/bridge/protocol.ts", "utf8").match(/PREVIEW_THEME_COLOR_TOKENS = \[([\s\S]*?)\]/)[1].match(/"[^"]+"/g)).map(s => s.slice(1, -1));
const themeFile = process.env.THEME ? JSON.parse(fs.readFileSync(process.env.THEME)) : null;
const colors = Object.fromEntries(TOK.map(t => [t, themeFile?.[t] ?? (/[bB]ackground|paper|artboard/.test(t) && !/[tT]ext|[fF]oreground/.test(t) ? "#ffffff" : "#000000")]));
const types = { html: "text/html", js: "text/javascript", css: "text/css", woff2: "font/woff2" };
const browser = await puppeteer.launch({ executablePath: await chromium.executablePath(), headless: "shell", args: ["--no-sandbox", "--disable-gpu", "--headless", "--hide-scrollbars", "--js-flags=--max-old-space-size=1500"], protocolTimeout: 120000 });
async function fresh() {
  const page = await browser.newPage();
  await page.setViewport({ width: +(process.env.WIDTH ?? 900), height: 900 });
  await page.setRequestInterception(true);
  page.on("request", r => {
    const u = new URL(r.url());
    if (u.protocol === "data:" || u.protocol === "blob:") return r.continue();
    if (u.host !== "app.example") return r.abort();
    const f = path.join(root, decodeURIComponent(u.pathname));
    if (!f.startsWith(root) || !fs.existsSync(f)) return r.respond({ status: 404, body: "" });
    r.respond({ status: 200, headers: { "Access-Control-Allow-Origin": "*" }, contentType: types[f.split(".").pop()] ?? "application/octet-stream", body: fs.readFileSync(f) });
  });
  // Texts that fit a pattern are made up by chance there: here always the first ones that fit.
  if (format === "openapi") await page.evaluateOnNewDocument(() => { Math.random = () => 0; });
  await page.evaluateOnNewDocument(() => {
    if (window !== window.top) return;
    window.__blobs = new Map(); const make = URL.createObjectURL.bind(URL);
    URL.createObjectURL = b => { const u = make(b); window.__blobs.set(u, b); return u; };
    const hs = []; window.__got = [];
    window.chrome = window.chrome ?? {};
    window.chrome.webview = { postMessage: m => window.__got.push(m), addEventListener: (_, h) => hs.push(h), removeEventListener() {} };
    window.__send = m => { for (const h of hs) h({ data: m }); };
  });
  await page.goto("https://app.example/index.html");
  await page.waitForFunction(() => window.__got.some(m => m.type === "renderer.ready"), { timeout: 20000 });
  page.gen = 0;
  return page;
}
let next = 0;
async function worker() {
  const maker = await fresh();
  while (next < files.length) {
    const n = next++, g = n + 1, page = await browser.newPage();
    const msg = { type: "preview.update", protocolVersion: 4, generation: g, bufferId: g, formatHint: format, file: { name: "a.html", extension: ".html", saved: true },
      source: { kind: "text", text: fs.readFileSync(files[n]).toString("utf8") }, theme: "light", previewTokens: { colors, printColors: colors },
      mermaidTheme: { nodeFill: "#F2EDEA", nodeStroke: "#D9D4D1", primaryStroke: "#C2410C", line: "#5B5B5B", text: "#26272B" },
      settings: { showFrontMatter: true, showTableOfContents: false, rawHtml: false, remoteImages: false, mathAlternateDelimiters: false, codeWrapping: true, formatOverride: "auto", maximumTextBytes: 5242880, maximumStructuredBytes: 5242880 }, directoryToken: "t", documentDirectoryToken: "t" };
    try {
      await maker.evaluate(m => window.__send(m), msg);
      await maker.waitForFunction(g => window.__got.find(m => m.generation === g && /^render\./.test(m.type)), { timeout: 20000, polling: 15 }, g);
      const inner = await maker.evaluate(() => document.querySelector("iframe.mpp-html-viewer").srcdoc);
      if (process.env.KEEP) fs.writeFileSync(`${out}/${n}.html`, inner);
      // A frame made from words is never in the old way of old pages.
      await page.setJavaScriptEnabled(false); await page.setRequestInterception(true);
      page.on("request", r => {
        const u = new URL(r.url()), home = path.dirname(files[n]);
        if (u.protocol === "data:" || u.protocol === "about:") return r.continue();
        if (u.host !== "doc.example") return r.abort();
        const f = path.join(home, decodeURIComponent(u.pathname).split("/").slice(3).join("/")), kind = f.split(".").pop().toLowerCase();
        if (!f.startsWith(home) || !fs.existsSync(f)) return r.respond({ status: 404, body: "" });
        r.respond({ status: 200, contentType: { svg: "image/svg+xml", jpg: "image/jpeg" }[kind] ?? "image/" + kind, body: fs.readFileSync(f) });
      }); await page.setViewport({ width: 900, height: 900, deviceScaleFactor: +(process.env.SCALE ?? 1) });
      await page.setContent("<!doctype html>" + inner, { timeout: 8000, waitUntil: "load" });
      const h = await Promise.race([page.$eval("html", e => Math.ceil(Math.max(e.scrollHeight, e.getBoundingClientRect().height))), new Promise(r => setTimeout(() => r(900), 4000))]);
      await page.screenshot({ path: `${out}/${n}.png`, clip: { x: 0, y: 0, width: 900, height: Math.min(6000, Math.max(900, h)) }, captureBeyondViewport: true });
    } catch (e) { console.log(n, files[n], String(e.message).slice(0, 100)); }
    await page.close().catch(() => {});
  }
}
await Promise.all([worker(), worker()]);
await browser.close(); process.exit(0);
