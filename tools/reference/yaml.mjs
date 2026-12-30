// node yaml.mjs OURS.jsonl    what the example `values` read, against js-yaml 5.5.0 (YAML) and JSON.parse
import * as yaml from "./npm/node_modules/js-yaml/dist/js-yaml.mjs";
import fs from "node:fs";
function same(a, b, at) {
  if (a && typeof a === "object" && "#" in a) {
    const n = Number(a["#"].replace(/^([-+]?)\.(inf|Inf|INF)$/, "$1Infinity").replace(/^\.(nan|NaN|NAN)$/, "NaN").replace(/^\+/, ""));
    return typeof b === "number" && (Object.is(n, b) || n === b) ? "" : `${at}: ${JSON.stringify(a)} for ${typeof b} ${b}`;
  }
  if (a && typeof a === "object" && !Array.isArray(a)) {
    if (!b || typeof b !== "object" || Array.isArray(b)) return `${at}: a map for ${JSON.stringify(b)?.slice(0, 80)}`;
    const ours = a[""], theirs = Object.entries(b);
    const known = new Map(theirs);
    if (ours.length !== theirs.length) return `${at}: ${ours.length} keys for ${theirs.length}: ${ours.map(k => k[0]).filter(k => !known.has(k)).slice(0, 3)} | ${theirs.map(k => k[0]).filter(k => !ours.some(o => o[0] === k)).slice(0, 3)}`;
    for (const [k, v] of ours) {
      if (!known.has(k)) return `${at}: the key ${JSON.stringify(k)}`;
      const r = same(v, known.get(k), `${at}/${k}`);
      if (r) return r;
    }
    return "";
  }
  if (Array.isArray(a)) {
    if (!Array.isArray(b) || a.length !== b.length) return `${at}: a list of ${a.length} for ${JSON.stringify(b)?.slice(0, 80)}`;
    for (let i = 0; i < a.length; i++) { const r = same(a[i], b[i], `${at}/${i}`); if (r) return r; }
    return "";
  }
  return a === b ? "" : `${at}: ${JSON.stringify(a)?.slice(0, 90)} for ${JSON.stringify(b)?.slice(0, 90)}`;
}
const count = {}, add = (k, name, why) => { (count[k] ??= []).push(`${name}\n      ${why}`); };
for (const line of fs.readFileSync(process.argv[2], "utf8").split("\n").filter(Boolean)) {
  const { name, docs, error } = JSON.parse(line);
  const text = fs.readFileSync(name, "utf8").replace(/^\ufeff/, "");
  let theirs, wrong;
  try { theirs = name.endsWith(".json") ? [JSON.parse(text)] : yaml.loadAll(text, { schema: yaml.CORE_SCHEMA, json: true }); } catch (e) { wrong = e.message.split("\n")[0]; }
  if (error !== undefined || wrong !== undefined) {
    if (error !== undefined && wrong !== undefined) add("both refuse", name, "");
    else add(wrong !== undefined ? "read only here" : "read only there", name, wrong ?? error);
    continue;
  }
  const diff = docs.length !== theirs.length ? `${docs.length} documents for ${theirs.length}` : docs.map((d, i) => same(d, theirs[i], `${i}`)).find(Boolean);
  add(diff ? "other" : "same", name, diff ?? "");
}
console.log(Object.fromEntries(Object.entries(count).map(([k, v]) => [k, v.length])));
for (const [k, v] of Object.entries(count)) if (k !== "same" && k !== "both refuse") { console.log(`-- ${k}`); console.log(v.slice(0, +(process.argv[3] ?? 25)).join("\n")); }
