// node run.mjs cases.jsonl > theirs.jsonl
import H from "@xterm/headless"; import fs from "fs";
const B=globalThis.Buffer; globalThis.Buffer=undefined; const G=(await import("@xterm/addon-unicode-graphemes")).default; globalThis.Buffer=B; const {Terminal}=H; let bad=()=>{}; process.on("uncaughtException",e=>bad(e));

for (const l of fs.readFileSync(process.argv[2],"utf8").split("\n")) { if(!l) continue; const c=JSON.parse(l);
 const t=new Terminal({cols:c.c,rows:c.r,scrollback:1000,allowProposedApi:true,reflowCursorLine:true,windowsPty:c.win?{backend:"conpty",buildNumber:26100}:undefined});
 t.loadAddon(new G.UnicodeGraphemesAddon()); t.unicode.activeVersion="15-graphemes";
 let ans=""; t.onData(d=>ans+=d); let bell=0,title=[]; t.onBell(()=>bell++); t.onTitleChange(x=>title.push(x));
 try{ const S=[]; for(const s of c.s) typeof s==="string"&&typeof S.at(-1)==="string"?S.push(S.pop()+s):S.push(s); for(const s of S){ if(typeof s==="string") await new Promise((r,j)=>{bad=j;t.write(s,r)}); else t.resize(s[0],s[1]); } }catch(e){console.log("null");continue}
 const b=t.buffer.active, rows=[], at=[];
 const col=(m,v)=>m(v);
 for(let y=0;y<t.rows;y++){ const L=b.getLine(b.baseY+y); rows.push(L.translateToString(true).replace(/ +$/,"")); let run=[],last="";
  for(let x=0;x<t.cols;x++){const k=L.getCell(x); if(!k||k.getWidth()===0) continue;
   const f=k.isFgDefault()?"d":k.isFgRGB()?"#"+k.getFgColor().toString(16).padStart(6,"0"):""+k.getFgColor(), g=k.isBgDefault()?"d":k.isBgRGB()?"#"+k.getBgColor().toString(16).padStart(6,"0"):""+k.getBgColor();
   const a=[f,g,(k.isBold()?"b":"")+(k.isDim()?"f":"")+(k.isItalic()?"i":"")+(k.isUnderline()?"u":"")+(k.isInverse()?"r":"")+(k.isInvisible()?"h":"")+(k.isStrikethrough()?"s":"")].join("/");
   if(a!==last){ if(a!=="d/d/"||last) run.push(x+":"+a); last=a==="d/d/"?"":a;} }
  at.push(run.join(" ")); }
 const hist=[]; for(let y=Math.max(0,b.baseY-30);y<b.baseY;y++) hist.push(b.getLine(y).translateToString(true).replace(/ +$/,""));
 const m=t.modes;
 console.log(JSON.stringify({x:Math.min(b.cursorX,t.cols-1),y:b.cursorY,rows,at,hist,alt:b.type==="alternate",ans,bell,title,modes:[m.applicationCursorKeysMode,m.applicationKeypadMode,m.bracketedPasteMode,m.insertMode,m.mouseTrackingMode,m.originMode,m.sendFocusMode,m.wraparoundMode]}));
 t.dispose(); }
