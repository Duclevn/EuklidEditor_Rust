"""html.py FILES OURS THEIRS   how much of the ink of each page stands elsewhere: under 2 % is the same, under 10 % near.
FILES names one page a line; OURS and THEIRS hold N.png for each, from the example `sites` and from html.mjs."""
import numpy as np, collections, sys
from PIL import Image, ImageFilter
from concurrent.futures import ProcessPoolExecutor
L=[l.strip() for l in open(sys.argv[1])]; D, R = sys.argv[2:4]
def f(i):
    try:a=Image.open(f'{D}/{i}.png').convert('L');b=Image.open(f'{R}/{i}.png').convert('L')
    except Exception as e:return i,None,0,0
    h=max(a.height,b.height)
    def pad(x):
        o=Image.new('L',(900,h),255);o.paste(x);return np.asarray(o.filter(ImageFilter.GaussianBlur(4)),dtype=int)
    A,B=pad(a),pad(b); ink=max(1,((255-B)>16).sum(),((255-A)>16).sum())
    return i,(abs(A-B)>32).sum()/ink,a.height,b.height
with ProcessPoolExecutor(3) as p: r=list(p.map(f,range(len(L)),chunksize=16))
g=lambda i:L[i].split('/')[-2]
c=collections.defaultdict(collections.Counter)
for i,o,ha,hb in r:
    c[g(i)]['none' if o is None else 'same' if o<.02 else 'near' if o<.1 else 'other']+=1
    c[g(i)]['height ok']+=abs(ha-hb)<=max(4,hb*.01)
for k,v in c.items(): print(k,dict(v))
print('worst',[(i,round(o,2)) for i,o,_,_ in sorted((x for x in r if x[1] is not None),key=lambda x:-x[1])][:40])
