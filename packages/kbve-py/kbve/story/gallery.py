"""Lay every sprite set a project has drawn on one page to look over: its
sprites folder's index.html, a tab per character and set, each sprite on a
checkerboard so its clear ground shows, with its anchors.

    kbve-story --project story.toml gallery
"""
import glob
import html
import json
import os
import time

from kbve.story.project import current

STYLE = """
:root{color-scheme:dark}
body{margin:0;font:13px system-ui;background:#1d1d20;color:#ddd}
header{position:sticky;top:0;background:#1d1d20ee;padding:10px 16px;display:flex;gap:8px;flex-wrap:wrap;align-items:center;z-index:2;border-bottom:1px solid #333}
button{background:#2c2c31;color:#ddd;border:1px solid #444;border-radius:6px;padding:6px 10px;cursor:pointer}
button.on{background:#e8c35a;color:#111;border-color:#e8c35a}
.who{font-weight:600}
label{margin-left:auto}
.set{display:none;padding:16px}.set.on{display:block}
.grid{display:grid;grid-template-columns:repeat(auto-fill,minmax(200px,1fr));gap:12px}
.tall{grid-template-columns:repeat(auto-fill,minmax(150px,1fr))}
figure{margin:0}
.frame{position:relative;border-radius:8px;overflow:hidden;background-color:#cfcfcf;background-image:linear-gradient(45deg,#a9a9a9 25%,transparent 25%,transparent 75%,#a9a9a9 75%),linear-gradient(45deg,#a9a9a9 25%,transparent 25%,transparent 75%,#a9a9a9 75%);background-size:20px 20px;background-position:0 0,10px 10px}
body.scene .frame{background:#f3d9a4}
img{display:block;width:100%;height:auto}
figcaption{padding:4px 2px;color:#aaa}
.a{display:none;position:absolute;width:10px;height:10px;margin:-5px 0 0 -5px;border-radius:50%;border:2px solid}
body.anchors .a{display:block}
.eyes{border-color:#f33}.mouth{border-color:#3f3}.chin{border-color:#39f}.head_top{border-color:#f3f}.feet{border-color:#3ff}
"""

SCRIPT = """
const bs=[...document.querySelectorAll('header button')];
function show(id){bs.forEach(b=>b.classList.toggle('on',b.dataset.set===id));document.querySelectorAll('.set').forEach(s=>s.classList.toggle('on',s.id===id));try{localStorage.setItem('set',id)}catch(e){}}
bs.forEach(b=>b.onclick=()=>show(b.dataset.set));
let first=bs[0]&&bs[0].dataset.set;try{const s=localStorage.getItem('set');if(s&&document.getElementById(s))first=s}catch(e){}
if(first)show(first);
document.getElementById('anc').onchange=e=>document.body.classList.toggle('anchors',e.target.checked);
document.getElementById('scn').onchange=e=>document.body.classList.toggle('scene',e.target.checked);
"""


def main():
    sprites = current().sprites
    # Browsers keep file:// images across a re-render; a stamp on each link
    # makes a reload show what was just drawn.
    stamp = int(time.time())
    buttons, sections = [], []
    for who in sorted(d for d in os.listdir(sprites) if os.path.isdir(os.path.join(sprites, d))):
        found = glob.glob(os.path.join(sprites, who, "*", "manifest.json"))
        sets = sorted(os.path.dirname(m) for m in found if not os.path.dirname(m).endswith(".new"))
        if not sets:
            continue
        buttons.append(f'<span class="who">{html.escape(who.removeprefix("rentearth-"))}</span>')
        for path in sets:
            name = os.path.basename(path)
            sheet = json.load(open(os.path.join(path, "manifest.json")))
            w, h = sheet["size"]
            key = f"{who}/{name}"
            buttons.append(f'<button data-set="{key}">{html.escape(name)}</button>')
            figures = []
            for label, sprite in sheet["sprites"].items():
                dots = "".join(
                    f'<i class="a {k}" style="left:{x / w * 100:.2f}%;top:{y / h * 100:.2f}%" title="{k}"></i>'
                    for k, v in sprite["anchors"].items()
                    for x, y in ([v] if not isinstance(v[0], list) else v)
                )
                src = f"{who}/{name}/{sprite['file']}?v={stamp}"
                caption = f"<figcaption>{html.escape(label)}</figcaption>"
                figures.append(f'<figure><div class="frame"><img loading="lazy" src="{src}">{dots}</div>{caption}</figure>')
            tall = " tall" if h > w else ""
            grid = f'<div class="grid{tall}">{"".join(figures)}</div>'
            sections.append(f'<section id="{key}" class="set">{grid}</section>')
    page = (
        '<!doctype html><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">'
        '<title>Sprite sets</title>'
        f"<style>{STYLE}</style><header>{''.join(buttons)}"
        '<label><input type="checkbox" id="anc"> anchors</label>'
        '<label><input type="checkbox" id="scn"> scene colour</label></header>'
        f"{''.join(sections)}<script>{SCRIPT}</script>"
    )
    out = os.path.join(sprites, "index.html")
    with open(out, "w") as f:
        f.write(page)
    print(out)
