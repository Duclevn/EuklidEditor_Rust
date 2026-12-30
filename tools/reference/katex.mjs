// node katex.mjs IN.json OUT.jsonl    IN: [{name, tex, display}]
// Every formula as KaTeX itself sets it (the release that 1.1.1 ships, with its settings): the size of its box and where
// each sign stands, all in em of the formula and from its baseline.
import chromium from "./npm/node_modules/@sparticuz/chromium/build/index.js";
import puppeteer from "./npm/node_modules/puppeteer-core/lib/puppeteer/puppeteer-core.js";
import fs from "node:fs"; import path from "node:path"; import { fileURLToPath } from "node:url";
const dist = path.join(path.dirname(fileURLToPath(import.meta.url)), "npm/node_modules/katex/dist");
const [from, to] = process.argv.slice(2);
const all = JSON.parse(fs.readFileSync(from, "utf8"));
const browser = await puppeteer.launch({ executablePath: await chromium.executablePath(), headless: "shell", args: ["--no-sandbox", "--disable-gpu", "--headless"], protocolTimeout: 120000 });
const page = await browser.newPage();
await page.setViewport({ width: 6000, height: 1000 });
await page.setRequestInterception(true);
page.on("request", r => {
  const u = new URL(r.url());
  if (u.host !== "app.example") return u.protocol === "data:" ? r.continue() : r.abort();
  const f = path.join(dist, u.pathname);
  if (u.pathname === "/") return r.respond({ status: 200, contentType: "text/html", body: "<!DOCTYPE html><link rel=stylesheet href=katex.min.css><body style='margin:0'><div id=a style='position:absolute;left:100px;top:400px;font-size:100px;line-height:1.2;white-space:nowrap'></div><script src=katex.min.js></script>" });
  r.respond({ status: 200, contentType: { css: "text/css", js: "text/javascript", woff2: "font/woff2" }[f.split(".").pop()], body: fs.readFileSync(f) });
});
await page.goto("https://app.example/");
await page.evaluate(() => Promise.all([...document.fonts].map(f => f.load())));
const sink = fs.createWriteStream(to);
for (let i = 0; i < all.length; i += 50) {
  const part = await page.evaluate(items => items.map(({ tex, display }) => {
    const a = document.querySelector("#a");
    try {
      a.innerHTML = "<span id=b style='display:inline-block'></span>" + katex.renderToString(tex, { displayMode: display, throwOnError: true, trust: false, maxExpand: 1000, maxSize: 30, strict: "ignore" });
    } catch (e) { return { error: e.message.slice(0, 200) }; }
    const em = 121, base = a.querySelector("#b").getBoundingClientRect().bottom;
    const box = a.querySelector(".katex-html"), signs = [];
    const bases = [...box.querySelectorAll(":scope > .katex-base, :scope > .base")];
    const edge = bases.length ? bases[0].getBoundingClientRect().left : box.getBoundingClientRect().left;
    const right = Math.max(...bases.map(b => b.getBoundingClientRect().right), edge);
    const w = document.createTreeWalker(box, NodeFilter.SHOW_TEXT), r = document.createRange();
    for (let n; (n = w.nextNode());) {
      const st = getComputedStyle(n.parentElement); if (st.visibility === "hidden" || st.color === "rgba(0, 0, 0, 0)") continue;
      const chars = [...n.data]; let at = 0;
      for (const c of chars) {
        r.setStart(n, at); r.setEnd(n, at + c.length); at += c.length;
        if (/[\s\u200b\u200c\u200d\u2060]/.test(c)) continue;
        const q = r.getBoundingClientRect(); // The box of a line: its middle tells the height better than its glyph does.
        signs.push([c, +((q.left - edge) / em).toFixed(3), +((base - (q.top + q.bottom) / 2) / em).toFixed(3), +(parseFloat(st.fontSize) / em).toFixed(3), st.fontFamily.replace(/"/g, "") + (+st.fontWeight > 500 ? " bold" : "") + (st.fontStyle !== "normal" ? " italic" : "")]);
      }
    }
    let height = 0, depth = 0;
    for (const s of box.querySelectorAll(":scope > * > .katex-strut, :scope > * > .strut")) { const h = parseFloat(s.style.height) || 0, d = -(parseFloat(s.style.verticalAlign) || 0); depth = Math.max(depth, d); height = Math.max(height, h - d); }
    return { width: +((right - edge) / em).toFixed(3), height, depth, signs, lines: box.querySelectorAll(".frac-line, .overline-line, .underline-line, .hline, .hdashline, .rule").length, paths: box.querySelectorAll("svg").length };
  }), all.slice(i, i + 50).map(({ tex, display }) => ({ tex, display })));
  part.forEach((p, k) => sink.write(JSON.stringify({ name: all[i + k].name, ...p }) + "\n"));
}
await new Promise(r => sink.end(r));
await browser.close(); process.exit(0);
