import signal; signal.signal(signal.SIGPIPE, signal.SIG_DFL)
import json,sys,collections
exec(open('cmp.py').read().split("res=collections")[0].replace("sys.argv[1]","'%s'"%sys.argv[1]).replace("sys.argv[2]","'%s'"%sys.argv[2]))
import re
def typ(n):
    t=open((sys.argv[3] if len(sys.argv)>3 else '/tmp/more/mm123/%s.mmd')%n).read()
    t=re.sub(r'(?s)^\s*---.*?\n---\s*\n','',t); t=re.sub(r'(?s)%%\{.*?\}%%','',t)
    for l in t.splitlines():
        l=l.strip()
        if l and not l.startswith('%%'): return l.split()[0].rstrip(':')
g=collections.defaultdict(lambda:[0,0,collections.Counter(),{}])
for n,a in A.items():
    b=B.get(n)
    if not a.get('svgs') or not b or not b.get('svgs'): continue
    x,y=collections.Counter(a['svgs'][0]['ink']),collections.Counter(b['svgs'][0]['ink'])
    t=g[typ(n)]; t[1]+=1
    if x==y: t[0]+=1
    for k,v in (x-y).items(): t[2]['old '+k]+=1; t[3].setdefault('old '+k,n)
    for k,v in (y-x).items(): t[2]['new '+k]+=1; t[3].setdefault('new '+k,n)
for t,(same,all_,c,ex) in sorted(g.items(),key=lambda x:-x[1][1]):
    print(f'{t}: {same} of {all_} the same ink'); 
    for k,v in c.most_common(10): 
        if v>=max(2,all_*.15): print('     ',v,k,ex[k])
