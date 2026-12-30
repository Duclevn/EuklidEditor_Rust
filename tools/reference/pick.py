import json,re,collections,os,shutil
exec(open('cmp.py').read().split("res=collections")[0].replace("sys.argv[1]","'mm.jsonl'").replace("sys.argv[2]","'port-mm.jsonl'"))
R='/home/claude/euklideditor_rust/crates/euklid-preview/tests/data'
shutil.rmtree(R+'/mermaid',ignore_errors=True); os.makedirs(R+'/mermaid')
def typ(t):
    t=re.sub(r'(?s)^\s*---.*?\n---\s*\n','',t); t=re.sub(r'(?s)%%\{.*?\}%%','',t)
    for l in t.splitlines():
        l=l.strip()
        if l and not l.startswith('%%'): return re.sub(r'\W.*','',l.split()[0])
    return '?'
seen=collections.Counter(); kinds=set(); out=[]
MAX=collections.Counter({'flowchart':12,'classDiagram':7,'sequenceDiagram':9,'erDiagram':6,'stateDiagram':6,'graph':5})
for n,a in sorted(A.items()):
    b=B.get(n)
    if not a.get('svgs') or not b or not b.get('svgs'): continue
    src=open(f'/tmp/more/mm123/{n}.mmd').read(); t=typ(src)
    if len(src)>1400 or t in('gantt','treemap','info','C4Context','C4Container','C4Component','C4Dynamic','C4Deployment'): continue
    x,y=a['svgs'][0],b['svgs'][0]
    if letters(x)-collections.Counter(''.join(re.sub(r'\b[0-9a-f]{7}\b','hash',open(f'/tmp/portmm/{n}.txt').read()).split())): continue
    if abs(x['w']-y['w'])>.05*x['w'] or abs(x['h']-y['h'])>.05*x['h']+16: continue
    ink=lambda s:{p for k in s['ink'] for p in ([('t',k.split()[1])] if k.startswith('text') else [('f',k.split()[1]),('s',k.split()[2])]) if p[1]!='-'}
    if ink(x)!=ink(y): continue
    sig=(t,tuple(sorted(x['shapes'].items())))
    if seen[t]>=(MAX[t] or 3) or sig in kinds: continue
    kinds.add(sig); seen[t]+=1; name=f'{t.lower()}-{seen[t]}'
    open(f'{R}/mermaid/{name}.mmd','w').write(src)
    out.append((name,f"{x['w']:.0f}",f"{x['h']:.0f}",' '.join(sorted(a+b for a,b in ink(x))),''.join(sorted(letters(x).elements())).replace('\t','')))
open(R+'/mermaid-reference.tsv','w').write(''.join('\t'.join(o)+'\n' for o in out)); print(len(out),dict(seen))
