"""Draws the logo ideas: design/logo/draw.py writes one SVG for each."""
import pathlib
HERE = pathlib.Path(__file__).parent
BERRY, DEEP, LIME, MIST, WHITE = "#2A2040", "#1B1430", "#CDEB3C", "#DAD5F0", "#FFFFFF"
round_ = 'stroke-linecap="round" stroke-linejoin="round" fill="none"'

def tile(inside, back=BERRY):
    return f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 512 512"><rect width="512" height="512" rx="116" fill="{back}"/>{inside}</svg>'

def arch(cx, top, width, bottom):
    r = width / 2
    return f"M{cx-r} {bottom}V{top+r}a{r} {r} 0 0 1 {width} 0V{bottom}Z"

IDEAS = {
    # A doorway with a round top stands in an open envelope: the letter is the way into the den.
    "doorway": tile(
        f'<path d="{arch(256, 92, 212, 330)}" fill="{WHITE}"/>'
        f'<path d="{arch(256, 146, 104, 330)}" fill="{BERRY}"/>'
        f'<path d="M104 244l138 92a25 25 0 0 0 28 0l138 -92V384a36 36 0 0 1 -36 36H140a36 36 0 0 1 -36 -36Z" fill="{LIME}" stroke="{LIME}" stroke-width="16" stroke-linejoin="round"/>'),
    # The D of Denlo is an envelope lying on its side.
    "letter-d": tile(
        f'<path d="M150 112H252a144 144 0 0 1 0 288H150Z" fill="{LIME}" stroke="{LIME}" stroke-width="28" stroke-linejoin="round"/>'
        f'<path d="M100 78L262 242a20 20 0 0 1 0 28L100 434Z" fill="{BERRY}" stroke="{BERRY}" stroke-width="10"/>'
        f'<path d="M150 158V354L240 262a9 9 0 0 0 0 -12Z" fill="{WHITE}" stroke="{WHITE}" stroke-width="22" stroke-linejoin="round"/>'),
    # An envelope lies safe inside a den, which is also a letter box.
    "shelter": tile(
        f'<path d="M104 236a152 152 0 0 1 304 0V384a40 40 0 0 1 -40 40H144a40 40 0 0 1 -40 -40Z" fill="{LIME}"/>'
        f'<rect x="156" y="226" width="200" height="142" rx="28" fill="{BERRY}"/>'
        f'<path d="M184 262l57 46a24 24 0 0 0 30 0l57 -46" {round_} stroke="{LIME}" stroke-width="20"/>'),
    # An open envelope is a small house: its flap is the roof, and it has a door.
    "home": tile(
        f'<path d="M96 246L238 122a28 28 0 0 1 36 0L416 246" {round_} stroke="{MIST}" stroke-width="34"/>'
        f'<path d="M116 262l126 88a24 24 0 0 0 28 0l126 -88V392a30 30 0 0 1 -30 30H146a30 30 0 0 1 -30 -30Z" fill="{LIME}" stroke="{LIME}" stroke-width="14" stroke-linejoin="round"/>'
        f'<circle cx="256" cy="238" r="38" fill="{WHITE}"/>'),
}
for name, svg in IDEAS.items():
    (HERE / f"{name}.svg").write_text(svg)
names = {"doorway": "Doorway", "letter-d": "Letter D", "shelter": "Shelter", "home": "Home", "cub": "Cub"}
cards = "".join(f'''<div class="c"><h2>{i}. {names[k]}</h2><div class="big">{IDEAS[k]}</div>
<div class="row"><i style="width:64px">{IDEAS[k]}</i><i style="width:40px">{IDEAS[k]}</i><i style="width:24px">{IDEAS[k]}</i><i style="width:16px">{IDEAS[k]}</i></div>
<div class="lock"><i style="width:52px">{IDEAS[k]}</i><b>Denlo</b><span>Mail</span></div></div>''' for i, k in enumerate(IDEAS, 1))
(HERE / "ideas.html").write_text(f'''<!DOCTYPE html><meta charset="utf-8"><title>Denlo Mail, logo ideas</title><style>
@font-face{{font-family:I;src:url(../../kit/fonts/InstrumentSans.ttf);font-weight:400 700}}
body{{margin:0;padding:40px;background:#F7F6FB;font-family:I;color:#1B1430;width:1240px;box-sizing:border-box}}
.g{{display:grid;grid-template-columns:repeat(4,1fr);gap:24px}}.c{{background:#fff;border:1px solid #E5E2EE;border-radius:22px;padding:22px}}
h2{{font-size:20px;margin:0 0 18px;font-weight:650}}.big svg{{width:100%;display:block}}i{{display:inline-block;line-height:0}}
.row{{display:flex;gap:16px;align-items:flex-end;margin:22px 0;height:64px}}.lock{{display:flex;align-items:center;gap:9px;font-size:27px;letter-spacing:-.02em;border-top:1px solid #E5E2EE;padding-top:20px}}
.lock b{{font-weight:700}}.lock span{{font-weight:450;color:#5B5470;margin-left:-3px}}</style><div class="g">{cards}</div>''')
