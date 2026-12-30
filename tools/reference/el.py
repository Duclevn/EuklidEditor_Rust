import signal; signal.signal(signal.SIGPIPE, signal.SIG_DFL)
# el.py FILE.jsonl|FILE.svg name [regex]: elements in short
import json,sys,re
import xml.etree.ElementTree as T
f,n=sys.argv[1:3]; pat=re.compile(sys.argv[3]) if len(sys.argv)>3 else None
s=open(f).read() if f.endswith('.svg') else next(json.loads(l)['svgs'][0]['raw'] for l in open(f) if '/'+n+'.' in l[:300])
D={"alignment-baseline":"auto","color":"rgb(0, 0, 0)","dominant-baseline":"auto","fill-opacity":"1","fill-rule":"nonzero","font-size":"16px","font-style":"normal","font-weight":"400","opacity":"1","shape-rendering":"auto","stroke-dasharray":"none","stroke-dashoffset":"0px","stroke-linecap":"butt","stroke-linejoin":"miter","stroke-miterlimit":"4","stroke-opacity":"1","stroke-width":"1px","text-anchor":"start","visibility":"visible"}
def w(e,d):
    a=' '.join(f'{k.split("}")[-1]}="{v[:70]}"' for k,v in e.attrib.items() if D.get(k)!=v and k not in('font-family','data-points'))
    l=f"{'  '*d}<{e.tag.split('}')[-1]} {a}> {(e.text or '').strip()[:60]}"
    if e.tag.split('}')[-1] in('style','marker'): return
    if not pat or pat.search(l): print(l[:420])
    for c in e: w(c,d+1)
w(T.fromstring(s),0)
