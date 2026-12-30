// node svg.mjs OUT-FOLDER -   what a browser shows of SVG files in <img>: OUT/N.png on white, the longer side 512, and OUT/sizes.jsonl
import chromium from "./npm/node_modules/@sparticuz/chromium/build/index.js";
import puppeteer from "./npm/node_modules/puppeteer-core/lib/puppeteer/puppeteer-core.js";
import fs from "node:fs";
const out = process.argv[2], files = fs.readFileSync(0, "utf8").split("\n").filter(Boolean);
const browser = await puppeteer.launch({ executablePath: await chromium.executablePath(), headless: "shell", args: ["--no-sandbox", "--disable-gpu", "--headless", "--hide-scrollbars"] });
const sink = fs.createWriteStream(out + "/sizes.jsonl"); let next = 0;
await Promise.all([1, 2, 3].map(async () => {
  const page = await browser.newPage(); await page.setOfflineMode(true); await page.setViewport({ width: 520, height: 520 }); await page.setContent("<body style='margin:0;background:#fff'><img id=i style='position:absolute;left:0;top:0'>");
  while (next < files.length) {
    const n = next++, file = files[n], raw = fs.readFileSync(file).toString("base64"); let rec = { file, n };
    try {
      const size = await Promise.race([page.evaluate(async raw => {
        const i = document.getElementById("i"); i.removeAttribute("width"); i.removeAttribute("height"); i.src = "data:image/svg+xml;base64," + raw;
        try { await i.decode(); } catch { return null; }
        const s = [i.naturalWidth, i.naturalHeight], k = 512 / Math.max(...s); i.width = Math.max(1, s[0] * k); i.height = Math.max(1, s[1] * k);
        await i.decode(); return s; }, raw), new Promise(r => setTimeout(() => r("slow"), 15000))]);
      rec.size = size;
      if (Array.isArray(size)) { const k = 512 / Math.max(...size); await page.screenshot({ path: `${out}/${n}.png`, clip: { x: 0, y: 0, width: Math.max(1, Math.round(size[0] * k)), height: Math.max(1, Math.round(size[1] * k)) } }); }
    } catch (e) { rec.message = String(e.message).slice(0, 200); }
    sink.write(JSON.stringify(rec) + "\n");
  }
}));
await new Promise(r => sink.end(r)); await browser.close(); process.exit(0);
