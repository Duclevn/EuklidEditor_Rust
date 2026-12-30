// node measure.mjs OUT.jsonl files.svg...|-   the same measuring for SVG files of the port
import chromium from "./npm/node_modules/@sparticuz/chromium/build/index.js";
import puppeteer from "./npm/node_modules/puppeteer-core/lib/puppeteer/puppeteer-core.js";
import fs from "node:fs";
const [out, ...rest] = process.argv.slice(2);
const files = rest[0] === "-" ? fs.readFileSync(0, "utf8").split("\n").filter(Boolean) : rest;
const browser = await puppeteer.launch({ executablePath: await chromium.executablePath(), headless: "shell", args: ["--no-sandbox", "--disable-gpu", "--headless", "--hide-scrollbars"] });
const sink = fs.createWriteStream(out); let next = 0;
await Promise.all([1,2,3].map(async () => {
  const page = await browser.newPage(); await page.setOfflineMode(true); await page.setViewport({ width: 900, height: 900 }); await page.setContent("<body style='margin:0'>");
  while (next < files.length) {
    const file = files[next++], raw = fs.readFileSync(file, "utf8"); let rec = { file };
    try { rec.svgs = await page.evaluate(raw => { const o = { svgs: [] }, svg = "1";
            const host = document.createElement("div"); host.style.cssText = "position:absolute;left:0;top:0;width:auto"; document.body.append(host);
            const shadow = host.attachShadow({ mode: "open" });
            const e = document.importNode((d => { const bad = d.querySelector("parsererror"); if (bad) throw new Error("not XML: " + bad.textContent.slice(0, 200)); return d.documentElement; })(new DOMParser().parseFromString(raw, "image/svg+xml")), true); shadow.append(e);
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
            host.remove(); return o.svgs; }, raw); } catch (e) { rec.message = String(e.message).slice(0, 300); }
    sink.write(JSON.stringify(rec) + "\n");
  }
}));
await new Promise(r => sink.end(r)); await browser.close(); process.exit(0);
