import signal; signal.signal(signal.SIGPIPE, signal.SIG_DFL)
import json,sys,os,collections,re
def load(f):
    d={}
    for l in open(f):
        r=json.loads(l); d[os.path.splitext(os.path.basename(r['file']))[0]]=r
    return d
A,B=load(sys.argv[1]),load(sys.argv[2])
def toks(s):
    out=[]
    for t,x,y,w,h in s['words']:
        for k in re.sub(r'\b[0-9a-f]{7}\b','hash',t).split(): out.append((k,x+w/2,y+h/2))
    return out
SEEN=sys.argv[5] if len(sys.argv)>5 else '/tmp/portmm'
def seen(n): return collections.Counter(''.join(re.sub(r'\b[0-9a-f]{7}\b','hash',open(f'{SEEN}/{n}.txt').read()).split()))
def letters(s): return collections.Counter(''.join(k for k,_,_ in toks(s)))
FAIL=dict((l.split('\t')[0],l.split('\t')[3].strip()) for f in ('/tmp/pu.txt','/tmp/ms.txt') if os.path.exists(f) for l in open(f) if l.split('\t')[1]=='no')
res=collections.Counter(); rows=[]
for n,a in sorted(A.items()):
    b=B.get(n)
    if a.get('svgs') and re.search(r'PlantUML version \$|not supported by this release|\[From string|An error has occ|Welcome to PlantUML!|cannot include|Fatal parsing',' '.join(w[0] for w in a['svgs'][0]['words'])): a={}
    if not a.get('svgs'): res['old fails, new '+('draws' if b and b.get('svgs') else 'fails too')]+=1; continue
    if not b or not b.get('svgs'): res['new fails']+=1; rows.append((n,'NEW FAILS',FAIL.get(n,''))); continue
    a,b=a['svgs'][0],b['svgs'][0]
    la,lb=letters(a),seen(n)
    miss,extra=la-lb,lb-la
    size=max(abs(a['w']-b['w'])/max(a['w'],1),abs(a['h']-b['h'])/max(a['h'],1))
    ta,tb=collections.defaultdict(list),collections.defaultdict(list)
    for k,x,y in toks(a): ta[k].append((x,y))
    for k,x,y in toks(b): tb[k].append((x,y))
    far=0
    for k in ta:
        for x,y in ta[k]:
            if tb.get(k): far=max(far,min(((x-X)**2+(y-Y)**2)**.5 for X,Y in tb[k]))
    if miss or extra: kind='words'
    elif far<=8 and size<.03: kind='same place'
    elif far<=40 or size<.1: kind='near'
    else: kind='elsewhere'
    res[kind]+=1; rows.append((n,kind,f"far {far:.0f} size {a['w']:.0f}x{a['h']:.0f} / {b['w']:.0f}x{b['h']:.0f} missing {''.join(miss.elements())[:60]!r} extra {''.join(extra.elements())[:60]!r}"))
print(res,flush=True)
want=sys.argv[3] if len(sys.argv)>3 else None
src=sys.argv[4] if len(sys.argv)>4 else '/tmp/more/mm123/%s.mmd'
def typ(n):
    try: t=open(src%n).read()
    except: return '?'
    t=re.sub(r'(?s)^\s*---.*?\n---\s*\n','',t); t=re.sub(r'(?s)%%\{.*?\}%%','',t)
    for l in t.splitlines():
        l=l.strip()
        if l and not l.startswith('%%'): return l.split()[0]
    return '?'
by=collections.defaultdict(collections.Counter)
for n,k,_ in rows: by[typ(n)][k]+=1
for t,c in sorted(by.items(),key=lambda x:-sum(x[1].values())): print(f'{t:24}',dict(c))
if want:
    for n,k,m in rows:
        if k==want: print(n,typ(n),m)
