#!/usr/bin/env python3
"""Draws the store pictures: store/draw.py <folder with pictures of the app>.
Needs Chrome. The pictures of the app are p-*.png (phone) and w-*.png (computer)."""
import pathlib, subprocess, sys, tempfile

HERE = pathlib.Path(__file__).resolve().parent
shots = pathlib.Path(sys.argv[1]).resolve()
FONT = (HERE.parent / "kit/fonts/InstrumentSans.ttf").as_uri()
LOGO = (HERE.parent / "design/logo/shelter.svg").as_uri()

# File, picture, words, colour behind, colour of the words.
PHONE = [
    ("1-inbox", "p-look-citron", "All your mail,<br>at home", "#CDEB3C", "#1B1430"),
    ("2-mail", "p-mail", "Mails look the way<br>they were made", "#2A2040", "#FFFFFF"),
    ("3-photos", "p-photos", "One conversation,<br>all its photos", "#D3E9FA", "#1B1430"),
    ("4-labels", "p-side", "Labels, one tap<br>from anywhere", "#FAD9E4", "#1B1430"),
    ("5-dark", "p-dark-graphite", "Seven looks,<br>each light and dark", "#1E1E1E", "#FFFFFF"),
    ("6-looks", "p-look-peach", "Loud, plain or<br>in between", "#7B1C2E", "#FFFFFF"),
    ("7-tabs", "p-tabs", "Offers get<br>a tab of their own", "#CDEB3C", "#1B1430"),
]


def draw(html, size, out):
    with tempfile.TemporaryDirectory() as folder:
        page = pathlib.Path(folder) / "page.html"
        page.write_text(f"""<!DOCTYPE html><meta charset="utf-8"><style>
@font-face{{font-family:I;src:url({FONT});font-weight:400 700}}
*{{box-sizing:border-box;margin:0}}body{{width:{size[0]}px;height:{size[1]}px;overflow:hidden;position:relative;font-family:I}}
img{{display:block}}</style>{html}""")
        subprocess.run(["google-chrome", "--headless=new", "--disable-gpu", "--hide-scrollbars", "--allow-file-access-from-files",
                        f"--user-data-dir={folder}/chrome", "--force-device-scale-factor=1", f"--window-size={size[0]},{size[1]}",
                        f"--screenshot={out}", page.as_uri()], check=True, stderr=subprocess.DEVNULL, stdout=subprocess.DEVNULL, timeout=60)


for name, shot, words, back, ink in PHONE:
    draw(f"""<style>body{{background:{back};color:{ink}}}h1{{font-size:96px;line-height:1.04;letter-spacing:-.03em;font-weight:700;padding:112px 84px 0}}
.p{{position:absolute;left:84px;top:432px;width:912px;border-radius:72px 72px 0 0;border:14px solid #1B1430;border-bottom:0;overflow:hidden;background:#1B1430}}.p img{{width:100%;border-radius:58px 58px 0 0}}</style>
<h1>{words}</h1><div class="p"><img src="{(shots / (shot + '.png')).as_uri()}"></div>""", (1080, 1920), HERE / f"phone/{name}.png")

draw(f"""<style>body{{background:#2A2040;color:#fff}}.w{{position:absolute;left:64px;top:128px;width:420px}}
.w img{{width:92px;margin-bottom:26px}}h1{{font-size:64px;line-height:1.02;letter-spacing:-.03em;font-weight:700}}p{{font-size:25px;line-height:1.35;margin-top:20px;color:#DAD5F0}}
.r{{position:absolute;left:512px;top:0;right:0;bottom:0;background:#CDEB3C;overflow:hidden}}
.p{{position:absolute;left:112px;top:58px;width:288px;border-radius:34px;border:7px solid #1B1430;overflow:hidden;background:#1B1430}}.p img{{width:100%;border-radius:27px}}</style>
<div class="w"><img src="{LOGO}"><h1>Denlo Mail</h1><p>A quick, private mail app for the address you already have</p></div>
<div class="r"><div class="p"><img src="{(shots / 'p-look-citron.png').as_uri()}"></div></div>""", (1024, 500), HERE / "feature.png")

# The Snap Store's banner has to be three times as wide as it is high.
draw(f"""<style>body{{background:#2A2040;color:#fff}}.w{{position:absolute;left:112px;top:150px;width:620px}}
.w img{{width:124px;margin-bottom:34px}}h1{{font-size:96px;line-height:1.02;letter-spacing:-.03em;font-weight:700}}p{{font-size:36px;line-height:1.35;margin-top:26px;color:#DAD5F0}}
.r{{position:absolute;left:820px;top:0;right:0;bottom:0;background:#CDEB3C;overflow:hidden}}
.p{{position:absolute;left:88px;top:72px;width:1180px;border-radius:26px;border:10px solid #1B1430;overflow:hidden;background:#1B1430}}.p img{{width:100%;border-radius:16px}}</style>
<div class="w"><img src="{LOGO}"><h1>Denlo Mail</h1><p>A quick, private mail app for the address you already have</p></div>
<div class="r"><div class="p"><img src="{(HERE / 'computer/2-labels.png').as_uri()}"></div></div>""", (1920, 640), HERE / "banner.png")
