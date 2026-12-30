// node ref.mjs OUT.jsonl FORMAT files...|- (list on stdin)   env: WORK pages, SHOTS dir, TIMEOUT ms, SVG=1
import chromium from "./npm/node_modules/@sparticuz/chromium/build/index.js";
import puppeteer from "./npm/node_modules/puppeteer-core/lib/puppeteer/puppeteer-core.js";
import fs from "node:fs"; import path from "node:path"; import { fileURLToPath } from "node:url";
const root = path.join(path.dirname(fileURLToPath(import.meta.url)), "old/preview");
const [out, format, ...rest] = process.argv.slice(2);
const files = rest[0] === "-" ? fs.readFileSync(0, "utf8").split("\n").filter(Boolean) : rest;
const TOK = (fs.readFileSync("/home/user/orig/EuklidEditor-1.1.1-source/viewer/renderer/src/bridge/protocol.ts", "utf8").match(/PREVIEW_THEME_COLOR_TOKENS = \[([\s\S]*?)\]/)[1].match(/"[^"]+"/g)).map(s => s.slice(1, -1));
const themeFile = process.env.THEME ? JSON.parse(fs.readFileSync(process.env.THEME)) : null;
const colors = Object.fromEntries(TOK.map(t => [t, themeFile?.[t] ?? (/[bB]ackground|paper|artboard/.test(t) ? "#ffffff" : "#333333")]));
const types = { html: "text/html", js: "text/javascript", css: "text/css", woff2: "font/woff2" };
const browser = await puppeteer.launch({ executablePath: await chromium.executablePath(), headless: "shell", args: ["--no-sandbox", "--disable-gpu", "--headless", "--hide-scrollbars", "--js-flags=--max-old-space-size=1500"], protocolTimeout: 120000 });
const sink = fs.createWriteStream(out);
const LIMIT = +(process.env.TIMEOUT ?? 25000);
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
let next = 0, done = 0;
async function worker() {
  let page = await fresh();
  while (next < files.length) {
    const file = files[next++];
    const text = fs.readFileSync(file).toString("utf8");
    const g = ++page.gen, name = path.basename(file).replace(/[^\w.-]/g, "_").slice(-200);
    const msg = { type: "preview.update", protocolVersion: 4, generation: g, bufferId: g, formatHint: format, file: { name, extension: "." + name.split(".").pop().slice(0, 30), saved: true },
      source: { kind: "text", text }, theme: "light", previewTokens: { colors, printColors: colors },
      mermaidTheme: { nodeFill: "#F2EDEA", nodeStroke: "#D9D4D1", primaryStroke: "#C2410C", line: "#5B5B5B", text: "#26272B" },
      settings: { showFrontMatter: true, showTableOfContents: false, rawHtml: process.env.RAWHTML === "1", remoteImages: false, mathAlternateDelimiters: false, codeWrapping: true, formatOverride: "auto", maximumTextBytes: 5242880, maximumStructuredBytes: 5242880 } };
    let rec = { file };
    try {
      await page.evaluate(m => window.__send(m), msg);
      const end = await page.waitForFunction(g => window.__got.find(m => m.generation === g && /^render\./.test(m.type)), { timeout: LIMIT, polling: 15 }, g);
      const m = await end.jsonValue();
      rec.end = m.type; if (m.message) rec.message = m.message;
      if (process.env.WAIT) await new Promise(r => setTimeout(r, +process.env.WAIT));
      Object.assign(rec, await page.evaluate(async svg => {
        const p = document.querySelector("#preview"), s = document.querySelector("#status");
        const o = { status: s?.hidden ? undefined : s?.textContent, text: p.innerText };
        if (svg) {
          o.svgs = [];
          for (const img of p.querySelectorAll("img.mpp-diagram-image")) {
            const blob = window.__blobs.get(img.src); if (!blob) continue;
            const raw = await blob.text();
            const host = document.createElement("div"); host.style.cssText = "position:absolute;left:0;top:0;width:auto"; document.body.append(host);
            const shadow = host.attachShadow({ mode: "open" });
            const e = document.importNode(new DOMParser().parseFromString(raw, "image/svg+xml").documentElement, true); shadow.append(e);
            const vb = e.viewBox?.baseVal; if (vb?.width) { e.setAttribute("width", vb.width); e.setAttribute("height", vb.height); e.style.maxWidth = "none"; e.style.width = vb.width + "px"; e.style.height = vb.height + "px"; }
            const b = e.getBoundingClientRect(), words = [];
            const seen = n => { const c = [...n.children].filter(c => c.localName === "tspan" && c.textContent.trim()); if (c.length) c.forEach(seen); else if (n.textContent.trim()) { const r = n.getBoundingClientRect(); words.push([n.textContent, Math.round(r.x - b.x), Math.round(r.y - b.y), Math.round(r.width), Math.round(r.height)]); } };
            e.querySelectorAll("text").forEach(seen);
            const n = t => e.querySelectorAll(t).length, ink = {};
            for (const q of e.querySelectorAll("rect,path,circle,polygon,line,ellipse,polyline,text,tspan")) {
              if (q.closest("defs,marker,clipPath,mask,symbol")) continue;
              const c = getComputedStyle(q); if (c.display === "none" || c.visibility === "hidden" || +c.opacity === 0) continue;
              const bb = q.getBoundingClientRect(); if (!/^t/.test(q.localName) && bb.width < 1 && bb.height < 1) continue;
              const letters = q.localName === "text" || q.localName === "tspan"; if (letters && ![...q.childNodes].some(c => c.nodeType === 3 && c.data.trim())) continue;
              const hex = (v, o) => { const m = /rgba?\((\d+), (\d+), (\d+)(?:, ([\d.]+))?\)/.exec(v); if (!m || +(m[4] ?? 1) * +o < 0.03) return "-"; return "#" + [m[1], m[2], m[3]].map(x => (+x).toString(16).padStart(2, "0")).join(""); };
              const fill = q.localName === "line" ? "-" : hex(c.fill, c.fillOpacity), stroke = parseFloat(c.strokeWidth) > 0 ? hex(c.stroke, c.strokeOpacity) : "-";
              if (fill === "-" && stroke === "-") continue;
              const k = letters ? `text ${fill} ${parseFloat(c.fontSize).toFixed(0)}px ${c.fontWeight}` : `shape ${fill} ${stroke}${stroke === "-" ? "" : " " + (+parseFloat(c.strokeWidth).toFixed(1)) + (c.strokeDasharray !== "none" && !/^[0 px,]*$/.test(c.strokeDasharray) ? " dash" : "")}`;
              ink[k] = (ink[k] ?? 0) + 1;
            }
            o.svgs.push({ w: b.width, h: b.height, words, ink, shapes: { path: n("path"), rect: n("rect"), circle: n("circle"), polygon: n("polygon"), line: n("line"), ellipse: n("ellipse"), image: n("image") }, raw: svg === "2" ? raw : undefined });
            host.remove();
          }
        }
        return o;
      }, process.env.SVG));
      if (process.env.OPEN) {
        // Everything that can be opened in Swagger UI, for a few rounds: what opens may hold more.
        rec.open = await page.evaluate(async rounds => {
          const p = document.querySelector("#preview"), rest = () => new Promise(r => setTimeout(r, 120));
          for (let i = 0; i < rounds; i++) {
            const shut = [...p.querySelectorAll(".opblock-tag-section:not(.is-open) .opblock-tag, .opblock:not(.is-open) .opblock-summary-control, button.model-box-control[aria-expanded=false], section.models:not(.is-open) button.models-control, .json-schema-2020-12-accordion__icon--collapsed, .json-schema-2020-12-accordion[aria-expanded=false]")];
            if (!shut.length) break;
            const fresh = shut.map(b => b.closest("button,.opblock-tag") ?? b).filter(b => !b.dataset.clicked).slice(0, 1500);
            for (const b of fresh) { b.dataset.clicked = 1; b.click(); }
            await rest();
          }
          return p.innerText;
        }, +process.env.OPEN);
      }
      if (process.env.HTML) rec.html = await page.evaluate(() => document.querySelector("#preview").innerHTML);
      if (process.env.SHOTS) await page.screenshot({ path: path.join(process.env.SHOTS, name + ".png"), fullPage: true });
    } catch (e) {
      rec.end = "failed"; rec.message = String(e.message).slice(0, 300);
      await page.close().catch(() => {}); page = await fresh();
    }
    sink.write(JSON.stringify(rec) + "\n");
    if (++done % 100 === 0) console.error(done, "of", files.length);
  }
}
await Promise.all(Array.from({ length: Math.min(+(process.env.WORK ?? 3), files.length) }, worker));
await new Promise(r => sink.end(r));
await browser.close(); process.exit(0);
