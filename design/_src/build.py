import sys, os
sys.path.insert(0, os.path.dirname(__file__))
from parts import *
import boards
HERE = os.path.dirname(__file__); OUT = os.path.dirname(HERE)
REC = boards.REC
def head(title, w, h, extra=''):
    fonts = (f'@font-face{{font-family:"Instrument Sans";src:url(data:font/woff2;base64,{font_b64("instrument-sans-latin-wdth-normal.woff2")}) format("woff2");font-weight:400 700;font-stretch:75% 100%}}'
             f'@font-face{{font-family:"Fraunces";src:url(data:font/woff2;base64,{font_b64("fraunces-latin-opsz-normal.woff2")}) format("woff2");font-weight:100 900}}')
    tok = open(f'{HERE}/tokens.css').read().replace('/*THEMES*/', themes.css())
    ui = open(f'{HERE}/ui.css').read()
    return (f'<!DOCTYPE html><html lang="en"><head><meta charset="utf-8"><title>{title}</title><meta name="viewport" content="width={w}">'
            f'<style>{fonts}</style><style>/* tokens.css */\n{tok}</style><style>{ui}{extra}html,body{{width:{w}px;height:{h}px}}</style></head>')
def write(name, title, w, h, body, cls='', extra=''):
    open(f'{OUT}/{name}.html', 'w').write(head(title, w, h, extra) + f'<body class="t-{REC} {cls}">{body}</body></html>')
    print(name, w, h)
if __name__ == '__main__':
    themes.check()
    only = sys.argv[1:]
    for name, fn in boards.BOARDS.items():
        if only and name not in only: continue
        r = fn(); write(name, *r[:4], **(r[4] if len(r) > 4 else {}))
    open(f'{OUT}/tokens.css', 'w').write(open(f'{HERE}/tokens.css').read().replace('/*THEMES*/', themes.css()))
