#!/usr/bin/env python3
"""The terminal beside xterm.js, on sequences written by chance.

    terminals.py cases SEED COUNT plain|save|resize > cases.jsonl
    terminals.py compare cases.jsonl [COUNT]      what differs, and the shortest sequences that show it for some of them
    terminals.py keep cases.jsonl > ../../crates/euklid-term/tests-data/random.jsonl      where both agree, for the tests

Needs `npm install @xterm/headless@6.0.0 @xterm/addon-unicode-graphemes@0.4.0` beside `terminals.mjs`, and
`cargo test --workspace --lib --no-run` before."""
import collections, glob, json, os, random, subprocess, sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
seed, n, kind = (int(sys.argv[2]), int(sys.argv[3]), sys.argv[4]) if sys.argv[1:2] == ["cases"] else (0, 0, "")
R=random.Random(seed); E="\x1b["
W=["ls -la","total 48","Xin chào các bạn","漢字","한국","👍","👩\u200d💻","ề","e\u0302\u0300","cargo build","│ box │","╭──╮","a","  "," x","0123456789"*3,"wörd","🇻🇳","✅ done"]
def num(m): return R.choice(["",str(R.randint(0,m+3)),str(R.randint(1,m)),str(R.randint(1,4))])
def sgr():
    p=[]
    for _ in range(R.randint(1,4)):
        p.append(R.choice(["0","1","2","3","4","7","8","9","21","22","23","24","27","28","29",str(R.randint(30,37)),str(R.randint(40,47)),str(R.randint(90,97)),str(R.randint(100,107)),"39","49",f"38;5;{R.randint(0,255)}",f"48;5;{R.randint(0,255)}",f"38;2;{R.randint(0,255)};9;{R.randint(0,255)}",f"48;2;1;{R.randint(0,255)};3","4:3","4:0","38:2::1:2:3","48:5:9","58;5;3","59","53","55","5","25",""]))
    return E+";".join(p)+"m"
alt=0
def step(c,r):
    global alt
    if R.random()<.012:
        if alt: m,alt=alt,0; return E+"?"+m+"l"
        alt=R.choice(["1049","1049","1047","47"]); return E+"?"+alt+"h"
    k=R.random()
    if k<.36: return R.choice(W)*(R.randint(1,5) if R.random()<.2 else 1)
    if k<.48: return R.choice(["\r\n","\r\n","\r","\n","\b","\t","\x0b","\x0c"])
    if k<.60: return sgr()
    if k<.72: return E+f"{num(r)};{num(c)}"+R.choice("HHf")
    if k<.80: return E+num(6)+R.choice("ABCDEFGdae`IZ")
    if k<.90: return E+R.choice([num(4)+x for x in ("L","M","P","@","X","S","T","b")]+["0K","1K","2K","K","J","0J","1J","2J"]+(["3J"] if R.random()<.3 else []))
    if k<.925: 
        a=R.randint(1,r); return R.choice([E+f"{a};{R.randint(a,r)}r",E+"r"])
    if k<.94: return R.choice(["\x1b7","\x1b8",E+"s",E+"u"]) if kind=="save" else ""
    if k<.955: return R.choice(["\x1bD","\x1bE","\x1bM"])
    if k<.97: return E+"?"+R.choice(["6","7","7","25","2004","1","1000","1002","1003","1004","1006","12","45"])+R.choice("hl")
    if k<.976: return E+"4"+R.choice("hl")
    if k<.984: return R.choice([E+"6n",E+"5n",E+"c",E+">c",E+"?6n",E+"?1$p",E+"?2004$p",E+"4$p",E+"18t",E+"?25$p","\x1bP$qm\x1b\\","\x1bP$qr\x1b\\",E+">q"])
    if k<.990: return R.choice(["\x1bH",E+"g",E+"3g"])
    if k<.994: return R.choice(["\x1b(0","\x1b(B","\x0e","\x0f","\x1b)0"])
    if k<.996: return R.choice(["\x1bc",E+"!p","\x1b#8"])
    return R.choice(["\x1b]0;title\x07","\x07","\x1b]8;;http://a.b/\x1b\\link\x1b]8;;\x1b\\","\x1b]4;1;?\x07","\x1b]52;c;aGk=\x07","\x1b]9;4;1;50\x07"])
def cases():
    global alt
    for i in range(n):
        c,r=R.choice([(20,6),(40,10),(80,24),(13,5)]); s=[]; alt=0
        for _ in range(R.randint(3,60)):
            if kind=="resize" and R.random()<.06: c,r=R.randint(8,60),R.randint(3,15); s.append([c,r])
            else: s.append(step(c,r))
        json.dump({"c":(c if kind!="resize" else 30),"r":(r if kind!="resize" else 8),"s":s,"win":kind=="win"},sys.stdout); print()

BIN=max(glob.glob(str(HERE.parents[1])+"/target/debug/build/euklid-term/*/out/euklid_term-*[0-9a-f]"),key=os.path.getmtime,default=None)
P=("x","y","rows","at","hist","alt","modes")
def both(cs,tag="q"):
    d="/tmp/xtq%d"%os.getpid(); os.makedirs(d,exist_ok=True); open(d+"/c","w").write("".join(json.dumps(c)+"\n" for c in cs))
    a=subprocess.Popen(f"node {HERE}/terminals.mjs {d}/c > {d}/t 2>/dev/null",shell=True)
    subprocess.run([BIN,"screens_to_compare"],env={**os.environ,"EUKLID_CASES":d+"/c","EUKLID_SCREENS":d+"/o"},stdout=subprocess.DEVNULL); a.wait()
    return [json.loads(l) for l in open(d+"/o")],[json.loads(l) for l in open(d+"/t")]
def diff(o,t): return [] if t is None else [k for k in P if o[k]!=t[k]]
def keep(cs):
    o,t=both(cs)
    for c,a,b in zip(cs,o,t):
        if b is not None and not diff(a,b):
            print(json.dumps({"c":c["c"],"r":c["r"],"s":["".join(c["s"])],"screen":{k:b[k] for k in P}},ensure_ascii=False,separators=(",",":")))
def compare(cs,n,want):
    o,t=both(cs); ds=[diff(a,b) for a,b in zip(o,t)]
    print("cases",len(cs),"differ",sum(map(bool,ds)),"thrown",sum(x is None for x in t),collections.Counter(k for d in ds for k in d))
    todo=[i for i,d in enumerate(ds) if d and (not want or d[0] in want)][:n]
    # shortest prefix
    q=[(i,m) for i in todo for m in range(1,len(cs[i]["s"])+1)]
    o,t=both([{**cs[i],"s":cs[i]["s"][:m]} for i,m in q]); cur={}
    for (i,m),a,b in zip(q,o,t):
        if i not in cur and diff(a,b): cur[i]={**cs[i],"s":cs[i]["s"][:m]}
    for _ in range(4):   # drop halves/steps, several rounds at once
        q=[(i,j) for i in cur for j in range(len(cur[i]["s"])-1)]
        o,t=both([{**cur[i],"s":cur[i]["s"][:j]+cur[i]["s"][j+1:]} for i,j in q])
        can=collections.defaultdict(list)
        for (i,j),a,b in zip(q,o,t):
            if diff(a,b): can[i].append(j)
        if not can: break
        tr=[]
        for i,js in can.items():
            tr.append((i,js)); tr+= [(i,js[::2]),(i,js[1::2]),(i,js[:len(js)//2]),(i,js[len(js)//2:]),(i,js[:1])]
        o,t=both([{**cur[i],"s":[s for k,s in enumerate(cur[i]["s"]) if k not in js]} for i,js in tr])
        best={}
        for (i,js),a,b in zip(tr,o,t):
            if js and diff(a,b) and len(js)>len(best.get(i,[])): best[i]=js
        for i,js in best.items(): cur[i]={**cur[i],"s":[s for k,s in enumerate(cur[i]["s"]) if k not in js]}
    ks=list(cur); o,t=both([cur[i] for i in ks])
    for i,a,b in zip(ks,o,t):
        d=diff(a,b); print("\n#",i,cur[i]["c"],cur[i]["r"],json.dumps(cur[i]["s"],ensure_ascii=False)[:300],d)
        for k in d:
            if k=="hist": print("    hist lines",len(a[k]),len(b[k]))
            if k in("rows","at","hist"):
                for y,(p,r) in enumerate(zip(a[k]+[""]*9,b[k]+[""]*9)):
                    if p!=r: print("   ",k,y,"ours",repr(p)[:90],"| xterm",repr(r)[:90]); break
            else: print("   ",k,a[k],b[k])

if __name__=="__main__":
    if sys.argv[1]=="cases": cases()
    else:
        given=[json.loads(l) for l in open(sys.argv[2])]
        if sys.argv[1]=="keep": keep(given)
        else: compare(given,int((sys.argv[3:]+["20"])[0]),sys.argv[4:])
