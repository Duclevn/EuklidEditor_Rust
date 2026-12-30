// node pair.mjs out.png old.jsonl newdir names...  → old left, new right
import chromium from "./npm/node_modules/@sparticuz/chromium/build/index.js";
import puppeteer from "./npm/node_modules/puppeteer-core/lib/puppeteer/puppeteer-core.js";
import fs from "node:fs"; import path from "node:path";
const [out, oldf, dir, ...names] = process.argv.slice(2);
const old = new Map(fs.readFileSync(oldf, "utf8").split("\n").filter(Boolean).map(l => JSON.parse(l)).map(r => [path.basename(r.file).replace(/\.\w+$/, ""), r]));
const b = await puppeteer.launch({ executablePath: await chromium.executablePath(), headless: "shell", args: ["--no-sandbox", "--disable-gpu", "--headless", "--hide-scrollbars"] });
const p = await b.newPage(); await p.setViewport({ width: 1600, height: 500 });
const fix = q => { const s = String(q); const m = /viewBox="([-\d.e]+)[ ,]+([-\d.e]+)[ ,]+([\d.]+)[ ,]+([\d.]+)"/.exec(s); return m ? s.replace(/<svg([^>]*)>/, (_, a) => `<svg${a.replace(/ (width|height|style)="[^"]*"/g, "")} width="${m[3]}" height="${m[4]}">`) : s; };
const img = s0 => (s => `<img style="max-width:760px;max-height:${process.env.H ?? 420}px" src="data:image/svg+xml;base64,${Buffer.from(s).toString("base64")}">`)(fix(s0));
await p.setContent(`<body style="margin:0;font:12px sans-serif">` + names.map(n => `<div>${n}</div><div style="display:flex;border-bottom:1px solid #888"><div style="width:790px;border-right:1px solid red">${old.get(n).svgs?.[0] ? img(old.get(n).svgs[0].raw) : old.get(n).text}</div><div>${fs.existsSync(`${dir}/${n}.svg`) ? img(fs.readFileSync(`${dir}/${n}.svg`)) : "none"}</div></div>`).join(""));
await new Promise(r => setTimeout(r, 300));
await p.screenshot({ path: out, fullPage: true }); await b.close();
