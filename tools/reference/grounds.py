"""grounds.py FOLDER   writes a page for each way to fill a box (gradients, repeated pictures, the ground of the page), and
prints their paths. Then as with html_small.py, also with SCALE=1.5 for both sides."""
import os, sys
SVG = "url(\"data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' width='30' height='20'%3E%3Cpath d='M0 0h20l-20 20z' fill='%23c06'/%3E%3C/svg%3E\")"
BARE = "url(\"data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 30 20'%3E%3Cpath d='M0 0h20l-20 20z' fill='%23c06'/%3E%3C/svg%3E\")"
PNG = "url('data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAgAAAAICAIAAABLbSncAAAAIUlEQVR4nGM8wWDDAAPmd47A2UwMOADpEoz/71DLKJwSANzkBMXh6gZzAAAAAElFTkSuQmCC')"
FILLS = {
    "down": "linear-gradient(#f00,#00f)", "right": "linear-gradient(to right,#f00,#00f)", "corner": "linear-gradient(to bottom right,#f00,#ff0,#00f)",
    "corner up": "linear-gradient(to top left,#f00,#ff0,#00f)", "angle": "linear-gradient(30deg,#f00,#ff0,#00f)", "turned": "linear-gradient(-120deg,#f00 20%,#ff0 40%,#00f 90%)",
    "pixels": "linear-gradient(90deg,#f00 40px,#ff0 40px 90px,#00f 200px)", "clear": "linear-gradient(to right,transparent,#00f)", "hint": "linear-gradient(90deg,#f00,20%,#00f)",
    "stripes": "repeating-linear-gradient(45deg,#fc0 0 10px,#333 10px 20px)", "stripes across": "repeating-linear-gradient(90deg,#fc0,#333 33px)",
    "round": "radial-gradient(#f00,#00f)", "circle": "radial-gradient(circle,#f00,#00f)", "circle size": "radial-gradient(circle 60px at 80px 50px,#f00,#ff0 50%,#00f)",
    "ellipse size": "radial-gradient(90px 40px at 30% 60%,#f00,#ff0,#00f)", "near side": "radial-gradient(closest-side at 40% 40%,#f00,#ff0,#00f)", "far side": "radial-gradient(farthest-side at 20% 40%,#f00,#ff0,#00f)",
    "near corner": "radial-gradient(circle closest-corner at 70% 40%,#f00,#ff0,#00f)", "at place": "radial-gradient(circle at 60px 30px,#fff,#00f 120px,#000)", "rings": "repeating-radial-gradient(circle,#fc0 0 8px,#333 8px 16px)",
    "cone": "conic-gradient(#f00,#ff0,#0f0,#0ff,#00f,#f0f,#f00)", "cone from": "conic-gradient(from 45deg at 70px 60%,#f00,#ff0,#00f)", "pie": "conic-gradient(#f00 0 30%,#ff0 0 70%,#00f 0)", "rays": "repeating-conic-gradient(#fc0 0 15deg,#333 15deg 30deg)",
    "dots": "radial-gradient(#00f 2px,transparent 2px) 0 0/16px 16px", "grid": "linear-gradient(#0004 1px,transparent 1px) 0 0/20px 20px,linear-gradient(90deg,#0004 1px,transparent 1px) 0 0/20px 20px",
    "checks": "conic-gradient(#ccc 25%,#fff 0 50%,#ccc 0 75%,#fff 0) 0 0/24px 24px", "sized": "linear-gradient(120deg,#f00,#00f) 30px 20px/90px 50px no-repeat", "sized angle": "linear-gradient(60deg,#f00,#ff0,#00f) 0 0/70px 40px",
    "large": "linear-gradient(-45deg,#ee7752,#e73c7e,#23a6d5,#23d5ab) 0 50%/400% 400%", "cover all": "linear-gradient(#0008,#0008),linear-gradient(45deg,#fa0,#0af)", "corners": "linear-gradient(135deg,#f00 10px,transparent 0) top left/51% 100% no-repeat,linear-gradient(-135deg,#00f 10px,transparent 0) top right/51% 100% no-repeat",
    "svg": SVG, "svg once": SVG + " no-repeat center", "svg across": SVG + " 10px 10px repeat-x", "svg space": SVG + " space", "svg round": SVG + " round", "svg cover": SVG + " center/cover", "svg contain": SVG + " center/contain no-repeat", "svg small": SVG + " 0 0/12px 12px",
    "bare svg": BARE, "bare svg sized": BARE + " 0 0/40px", "png": PNG, "png once": PNG + " no-repeat right bottom", "png down": PNG + " 20px 0/16px repeat-y", "png space": PNG + " 0 0/30px space", "png round": PNG + " 0 0/33px round",
    "png cover": PNG + " center/cover", "png place": PNG + " 7px 9px/24px 24px", "from the inside": SVG + " content-box content-box", "from the edge": SVG + " border-box", "png from the edge": PNG + " 0 0/24px border-box", "inside only": PNG + " 0 0/24px content-box",
}
os.makedirs(sys.argv[1], exist_ok=True)
pages = {f"box {n}": f"div{{width:300px;height:130px;padding:15px;border:10px solid #0a08;margin:20px;background:{f}}}.b{{width:120px;height:220px;border-radius:30px;float:left}}</style><div class=b></div><div></div>" for n, f in FILLS.items()}
pages |= {f"page {n}": f"body{{height:300px;margin:25px;background:{f}}}</style>words" for n, f in FILLS.items()}
pages |= {"page tall": "body{min-height:1400px;background:linear-gradient(#fff,#00f)}</style>words", "page with colour": "html{background:#dfd}body{height:200px;margin:30px;background:linear-gradient(90deg,#f00,#00f)}</style>words",
          "page of the root": "html{background:linear-gradient(90deg,#fcc,#ccf)}body{height:200px;margin:30px;background:#fff8}</style>words", "page behind": "body{background:linear-gradient(90deg,#fcc,#ccf)}i{position:absolute;z-index:-1;left:40px;top:40px;width:99px;height:99px;background:#0a0}</style><i></i>words",
          "canvas": "canvas{border:2px solid red}</style>a <canvas width=300 height=90>no <b>canvas</b></canvas> b<canvas style='display:block;height:40px'></canvas><canvas width=200 height=50></canvas>c"}
for i, (n, page) in enumerate(pages.items()):
    p = f"{sys.argv[1]}/{i:03} {n}.html"
    open(p, "w").write("<!DOCTYPE html><style>body{font:16px Arial}" + page)
    print(p)
