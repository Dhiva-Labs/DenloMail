import os, re, itertools, base64
ICONS = os.environ.get('ICONS', 'icons')  # a folder of Lucide's SVG files
_n = itertools.count(1)
def uid(p='g'): return f'{p}{next(_n)}'

_cache = {}
def ico(name, size=18, sw=1.75, cls='', fill='none'):
    if name not in _cache:
        s = open(f'{ICONS}/{name}.svg').read()
        s = re.sub(r'<!--.*?-->', '', s, flags=re.S)
        inner = re.search(r'<svg[^>]*>(.*)</svg>', s, flags=re.S).group(1)
        _cache[name] = re.sub(r'\s+', ' ', inner).strip()
    return (f'<svg class="i {cls}" width="{size}" height="{size}" viewBox="0 0 24 24" fill="{fill}" stroke="currentColor" '
            f'stroke-width="{sw}" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">{_cache[name]}</svg>')

def font_b64(fn):
    return base64.b64encode(open(os.path.join(os.path.dirname(__file__), 'fonts', fn), 'rb').read()).decode()

def grain(w, h, op=.22):
    f = uid('n')
    return (f'<filter id="{f}" x="0" y="0" width="100%" height="100%"><feTurbulence type="fractalNoise" baseFrequency="1.1" numOctaves="2" seed="{next(_n)}"/>'
            f'<feColorMatrix values="0 0 0 0 .5  0 0 0 0 .5  0 0 0 0 .5  0 0 0 .9 0"/></filter>'
            f'<rect width="{w}" height="{h}" filter="url(#{f})" opacity="{op}" style="mix-blend-mode:overlay"/>')

def svg(w, h, body, cls='', par='xMidYMid slice'):
    return f'<svg class="{cls}" viewBox="0 0 {w} {h}" preserveAspectRatio="{par}" xmlns="http://www.w3.org/2000/svg" aria-hidden="true">{body}</svg>'

# ---------- portraits ----------
PEOPLE = {
 'emma': dict(skin='#F0C6A6', sh='#D9A382', hair='#8A4B2A', style='long', top='#2F5D62', bg=('#F6D8C8', '#E9A98F')),
 'sam':  dict(skin='#8D5A3C', sh='#6F432A', hair='#1E1412', style='short', top='#E9E2D0', bg=('#BFD7EA', '#7FA8C9'), beard=True),
 'nina': dict(skin='#E4B48F', sh='#C9926B', hair='#22181A', style='bun', top='#C8553D', bg=('#D9E4C3', '#A9BF8A')),
 'leo':  dict(skin='#F2D0B4', sh='#DDB092', hair='#C9A35E', style='short', top='#34435E', bg=('#E7DCF2', '#B9A4D6')),
 'maya': dict(skin='#B97A56', sh='#9A5F3F', hair='#2A1A14', style='curly', top='#F2C14E', bg=('#F7CAD0', '#E58FA0')),
 'chris':dict(skin='#E8BE9E', sh='#CC9C7A', hair='#5B5148', style='short', top='#4F6D7A', bg=('#F5E3B5', '#E2BE6A'), beard=True),
 'me':   dict(skin='#D9A57E', sh='#BC8560', hair='#3A2A22', style='short', top='#2B2B33', bg=('#CFE8E0', '#8FC7B5')),
}
def portrait(who, cls='av'):
    p = PEOPLE[who]; a, b, c = uid(), uid(), uid()
    hair = p['hair']; s = ''
    s += f'<defs><linearGradient id="{a}" x1="0" y1="0" x2="1" y2="1"><stop stop-color="{p["bg"][0]}"/><stop offset="1" stop-color="{p["bg"][1]}"/></linearGradient>'
    s += f'<radialGradient id="{b}" cx=".35" cy=".3" r=".9"><stop stop-color="#fff" stop-opacity=".28"/><stop offset=".6" stop-color="#fff" stop-opacity="0"/><stop offset="1" stop-color="#000" stop-opacity=".22"/></radialGradient>'
    s += f'<filter id="{c}"><feGaussianBlur stdDeviation=".35"/></filter></defs>'
    s += f'<rect width="80" height="80" fill="url(#{a})"/><g filter="url(#{c})">'
    if p['style'] == 'long':
        s += f'<path d="M22 38C19 14 33 9 41 9c10 0 21 6 18 28 1 12 3 22-2 30H24c-5-8-3-18-2-29z" fill="{hair}"/>'
    if p['style'] == 'curly':
        s += ''.join(f'<circle cx="{x}" cy="{y}" r="{r}" fill="{hair}"/>' for x, y, r in [(26,28,9),(32,17,9),(43,13,9),(53,19,9),(57,30,9),(24,40,7),(58,41,7)])
    s += f'<path d="M4 82c1-17 14-25 36-25s35 8 36 25z" fill="{p["top"]}"/>'
    s += f'<path d="M33 46h14v12c0 4-14 4-14 0z" fill="{p["sh"]}"/>'
    s += f'<ellipse cx="40" cy="34" rx="13.2" ry="16" fill="{p["skin"]}"/>'
    s += f'<ellipse cx="26.6" cy="36" rx="2" ry="3.4" fill="{p["sh"]}"/><ellipse cx="53.4" cy="36" rx="2" ry="3.4" fill="{p["sh"]}"/>'
    if p.get('beard'):
        s += f'<path d="M27 36c0 10 5 15 13 15s13-5 13-15c-2 6-5 8-8 7-3-1-7-1-10 0-3 1-6-1-8-7z" fill="{hair}" opacity=".88"/>'
    if p['style'] in ('short',):
        s += f'<path d="M26.4 33C23 17 33 12 41 12c9 0 17 6 13 21-1-7-4-11-7-12-5 2-12 2-16 1-3 2-4 6-4.600 11z" fill="{hair}"/>'
    if p['style'] == 'bun':
        s += f'<circle cx="41" cy="10.500" r="7" fill="{hair}"/><path d="M26.4 34C23 18 33 14 41 14c9 0 17 5 13 20-1-8-5-12-13-12s-13 4-14.600 12z" fill="{hair}"/>'
    if p['style'] == 'long':
        s += f'<path d="M26.500 33c0-10 6-14 13-14 3 4 9 7 14.500 8 0-10-6-15-14-15-9 0-16 6-13.500 21z" fill="{hair}"/>'
    if p['style'] == 'curly':
        s += f'<path d="M27 30c2-7 8-10 13-10s11 3 13 10c-4-3-8-5-13-5s-9 2-13 5z" fill="{hair}"/>'
    s += '<g fill="#2A1A16"><ellipse cx="34.600" cy="35.500" rx="1.25" ry="1.5"/><ellipse cx="45.400" cy="35.500" rx="1.25" ry="1.5"/></g>'
    s += f'<path d="M32 31.800q2.600-1.500 5 0M43 31.800q2.600-1.500 5 0" stroke="{hair}" stroke-width="1.1" fill="none" stroke-linecap="round" opacity=".8"/>'
    s += f'<path d="M39.300 37.500q-1.300 3.200.9 3.700" stroke="{p["sh"]}" stroke-width="1" fill="none" stroke-linecap="round"/>'
    s += '<path d="M36.300 43.600q3.700 2.700 7.400 0" stroke="#7A3B33" stroke-width="1.25" fill="none" stroke-linecap="round"/></g>'
    s += f'<rect width="80" height="80" fill="url(#{b})"/>'
    return svg(80, 80, s.replace('.500', '.5').replace('.600', '.6').replace('.800', '.8').replace('.300', '.3').replace('.400', '.4'), cls)

# ---------- invented brand marks ----------
def logo(which, cls='av sq'):
    if which == 'juniper':
        b = '<rect width="80" height="80" fill="#1E4636"/><path d="M40 62V30" stroke="#F1EDE4" stroke-width="3.5" stroke-linecap="round"/><path d="M40 44c-12 0-17-7-17-16 11 0 17 6 17 16zM40 36c0-10 6-16 16-16 0 10-6 16-16 16z" fill="#F1EDE4"/>'
    elif which == 'northline':
        b = '<rect width="80" height="80" fill="#14213D"/><path d="M22 58V22l36 36V22" fill="none" stroke="#FCA311" stroke-width="7" stroke-linejoin="round" stroke-linecap="round"/>'
    elif which == 'fieldnotes':
        b = '<rect width="80" height="80" fill="#F3D34A"/><circle cx="40" cy="40" r="19" fill="none" stroke="#1F1A12" stroke-width="5"/><path d="M40 21v38M21 40h38" stroke="#1F1A12" stroke-width="5"/>'
    elif which == 'pocket':
        g = uid()
        b = f'<defs><linearGradient id="{g}" x2="1" y2="1"><stop stop-color="#7B61FF"/><stop offset="1" stop-color="#FF7AB6"/></linearGradient></defs><rect width="80" height="80" fill="url(#{g})"/><path d="M26 54a10 10 0 0 1 1-20 14 14 0 0 1 27 3 8.500 8.500 0 0 1 0 17z" fill="#fff"/>'
    elif which == 'paylark':
        b = '<rect width="80" height="80" fill="#0B6E4F"/><path d="M22 46c8-18 22-22 36-22-2 16-10 30-30 30l-8 6z" fill="#C5F277"/>'
    return svg(80, 80, b, cls)

# ---------- pictures ----------
def hero_kitchen(cls='pic'):
    a, b, c, d, e, f, bl, bl2 = [uid() for _ in range(8)]
    s = f'''<defs>
<linearGradient id="{a}" x1="0" y1="0" x2="1" y2=".6"><stop stop-color="#F3E3CB"/><stop offset=".55" stop-color="#D9BE9C"/><stop offset="1" stop-color="#A98A69"/></linearGradient>
<linearGradient id="{b}" x1="0" y1="0" x2="0" y2="1"><stop stop-color="#7A5236"/><stop offset="1" stop-color="#3E2819"/></linearGradient>
<radialGradient id="{c}" cx=".18" cy=".2" r=".8"><stop stop-color="#FFF6DD" stop-opacity=".85"/><stop offset=".5" stop-color="#FFF6DD" stop-opacity=".12"/><stop offset="1" stop-color="#2A1A10" stop-opacity=".45"/></radialGradient>
<linearGradient id="{d}" x1="0" y1="0" x2="1" y2="0"><stop stop-color="#F7F1E6"/><stop offset=".6" stop-color="#D8CDBB"/><stop offset="1" stop-color="#9C8F7C"/></linearGradient>
<linearGradient id="{e}" x1="0" y1="0" x2="1" y2="0"><stop stop-color="#5E8C7B"/><stop offset=".6" stop-color="#2F5D50"/><stop offset="1" stop-color="#173B32"/></linearGradient>
<linearGradient id="{f}" x1="0" y1="0" x2="1" y2="0"><stop stop-color="#E9A27C"/><stop offset=".6" stop-color="#C46A45"/><stop offset="1" stop-color="#7E3B22"/></linearGradient>
<filter id="{bl}"><feGaussianBlur stdDeviation="7"/></filter><filter id="{bl2}"><feGaussianBlur stdDeviation=".7"/></filter></defs>
<rect width="600" height="300" fill="url(#{a})"/>
<g opacity=".5" filter="url(#{bl})"><path d="M-20 10 L210 -10 330 190 90 215z" fill="#FFF4D6"/><path d="M60 0l14 0 150 205-14 0zM150-5l12 0 150 200-12 0z" fill="#B99A78"/></g>
<rect y="186" width="600" height="114" fill="url(#{b})"/>
<path d="M0 186h600v5H0z" fill="#9A6B48" opacity=".7"/>
<g stroke="#2E1C11" stroke-opacity=".25" stroke-width="1"><path d="M0 214h600M0 246h600M0 276h600"/></g>
<g filter="url(#{bl})" fill="#1C0F08" opacity=".55"><ellipse cx="205" cy="232" rx="95" ry="10"/><ellipse cx="392" cy="228" rx="70" ry="9"/><ellipse cx="520" cy="226" rx="46" ry="7"/><ellipse cx="90" cy="236" rx="40" ry="6"/></g>
<g filter="url(#{bl2})">
<path d="M330 44c18-4 28 8 22 26 14-10 30-2 28 14M352 70c-2 30 6 60 14 84M330 44c-16 6-20 22-10 34M380 84c8 10 6 24-6 32M338 96c-14 2-22 14-16 28" fill="none" stroke="#3D5A3A" stroke-width="3" stroke-linecap="round"/>
<g fill="#55794A"><ellipse cx="322" cy="40" rx="15" ry="7" transform="rotate(-28 322 40)"/><ellipse cx="356" cy="52" rx="15" ry="7" transform="rotate(40 356 52)"/><ellipse cx="386" cy="76" rx="15" ry="7" transform="rotate(62 386 76)"/><ellipse cx="316" cy="74" rx="14" ry="6" transform="rotate(-70 316 74)"/><ellipse cx="380" cy="112" rx="13" ry="6" transform="rotate(120 380 112)"/><ellipse cx="318" cy="118" rx="13" ry="6" transform="rotate(-110 318 118)"/></g>
<path d="M340 150h52l-6 66c-1 10-39 10-40 0z" fill="url(#{e})"/><ellipse cx="366" cy="150" rx="26" ry="6" fill="#173B32"/>
<path d="M110 196h190c0 26-36 34-95 34s-95-8-95-34z" fill="url(#{d})"/><ellipse cx="205" cy="196" rx="95" ry="12" fill="#EFE6D6"/><ellipse cx="205" cy="197" rx="84" ry="9" fill="#B9AB95"/>
<path d="M128 170h154c0 22-30 28-77 28s-77-6-77-28z" fill="url(#{f})"/><ellipse cx="205" cy="170" rx="77" ry="10" fill="#E9A27C"/><ellipse cx="205" cy="171" rx="67" ry="7.500" fill="#8E4628"/>
<path d="M480 176h78v30c0 16-12 22-39 22s-39-6-39-22z" fill="url(#{d})"/><ellipse cx="519" cy="176" rx="39" ry="7" fill="#F4ECDD"/><ellipse cx="519" cy="177" rx="33" ry="5" fill="#5A3A22"/>
<path d="M557 186c18-2 20 24 0 24" fill="none" stroke="#CFC3B0" stroke-width="6" stroke-linecap="round"/>
<path d="M40 232c14-10 60-14 96-8l-10 12c-30-4-60-2-80 6z" fill="#E7DFD0"/><path d="M56 231l64-4M60 236l56-3" stroke="#A7B8A0" stroke-width="2"/>
</g>
<rect width="600" height="300" fill="url(#{c})"/>'''
    return svg(600, 300, s.replace('.500', '.5') + grain(600, 300, .3), cls)

def product(kind, cls='pic'):
    a, bl = uid(), uid()
    bg = {'bowl': ('#EFE3D2', '#CDB89C'), 'pot': ('#DCE5DD', '#A9BBAE'), 'cup': ('#E9DFD3', '#C2AE98'), 'board': ('#E3E6EA', '#B4BBC4'), 'jug': ('#F1E4D8', '#D4B9A2'), 'linen': ('#DDE3D6', '#B1BCA3')}[kind]
    s = f'<defs><linearGradient id="{a}" x2="1" y2="1"><stop stop-color="{bg[0]}"/><stop offset="1" stop-color="{bg[1]}"/></linearGradient><filter id="{bl}"><feGaussianBlur stdDeviation="3"/></filter></defs><rect width="120" height="120" fill="url(#{a})"/>'
    s += f'<ellipse cx="66" cy="92" rx="38" ry="6" fill="#3A2416" opacity=".35" filter="url(#{bl})"/>'
    if kind == 'bowl':
        s += '<path d="M24 56h72c0 26-14 34-36 34s-36-8-36-34z" fill="#C46A45"/><ellipse cx="60" cy="56" rx="36" ry="8" fill="#E9A27C"/><ellipse cx="60" cy="57" rx="30" ry="5.500" fill="#8E4628"/><path d="M30 62c2 14 8 22 20 26" stroke="#F3C3A6" stroke-width="3" fill="none" opacity=".6" stroke-linecap="round"/>'
    if kind == 'pot':
        s += '<path d="M36 50h48l-6 38c-1 6-35 6-36 0z" fill="#2F5D50"/><ellipse cx="60" cy="50" rx="24" ry="5" fill="#173B32"/><path d="M60 50c-2-14-12-20-22-20 0 10 8 18 22 20zM60 48c2-16 10-24 22-24 0 12-8 22-22 24z" fill="#55794A"/>'
    if kind == 'cup':
        s += '<path d="M34 48h44v26c0 12-8 16-22 16s-22-4-22-16z" fill="#F4ECDD"/><ellipse cx="56" cy="48" rx="22" ry="5" fill="#fff"/><ellipse cx="56" cy="49" rx="18" ry="3.500" fill="#5A3A22"/><path d="M78 56c14-2 14 20 0 20" fill="none" stroke="#E2D7C4" stroke-width="5" stroke-linecap="round"/>'
    if kind == 'board':
        s += '<rect x="26" y="34" width="62" height="54" rx="8" fill="#B5814F" transform="rotate(-8 60 60)"/><rect x="50" y="22" width="12" height="20" rx="5" fill="#B5814F" transform="rotate(-8 60 60)"/><circle cx="52" cy="60" r="9" fill="#E9534A"/><circle cx="70" cy="66" r="7" fill="#F0C24B"/>'
    if kind == 'jug':
        s += '<path d="M44 36h30l6 46c1 10-43 10-42 0z" fill="#F7F1E6"/><ellipse cx="59" cy="36" rx="15" ry="4" fill="#D8CDBB"/><path d="M76 46c16 0 16 26 2 28" fill="none" stroke="#E7DFD0" stroke-width="5" stroke-linecap="round"/><path d="M44 36l-6-5" stroke="#F7F1E6" stroke-width="5" stroke-linecap="round"/>'
    if kind == 'linen':
        s += '<path d="M26 44l62-8 8 44-64 10z" fill="#F2EEE4"/><path d="M30 52l60-8M32 62l60-8M34 72l60-8" stroke="#8FA58A" stroke-width="3"/>'
    return svg(120, 120, s.replace('.500', '.5') + grain(120, 120, .25), cls)

def photo(kind, cls='pic'):
    a, b, c, bl, bl2 = [uid() for _ in range(5)]
    W, H = 300, 200
    d = f'<filter id="{bl}"><feGaussianBlur stdDeviation="6"/></filter><filter id="{bl2}"><feGaussianBlur stdDeviation=".8"/></filter>'
    if kind == 'lake':
        s = f'''<defs><linearGradient id="{a}" x2="0" y2="1"><stop stop-color="#27375F"/><stop offset=".45" stop-color="#B8677A"/><stop offset=".62" stop-color="#F6B37A"/></linearGradient>
<linearGradient id="{b}" x2="0" y2="1"><stop stop-color="#E9A27C"/><stop offset=".3" stop-color="#6E5B82"/><stop offset="1" stop-color="#1B2644"/></linearGradient>{d}</defs>
<rect width="300" height="124" fill="url(#{a})"/><circle cx="186" cy="112" r="22" fill="#FFE2A8" filter="url(#{bl})"/><circle cx="186" cy="114" r="11" fill="#FFF3D0"/>
<g filter="url(#{bl2})"><path d="M0 124V92l34-22 30 20 40-34 44 40 30-18 40 26 34-30 48 34v16z" fill="#56557F"/><path d="M0 124v-18l50-16 46 18 60-10 70 14 74-18v30z" fill="#2B2F55"/></g>
<rect y="124" width="300" height="76" fill="url(#{b})"/><path d="M176 128h20l8 72h-36z" fill="#FFD9A0" opacity=".45" filter="url(#{bl})"/>
<g stroke="#fff" stroke-opacity=".18"><path d="M20 146h70M130 158h90M40 176h60M190 184h80M220 140h50"/></g>
<g filter="url(#{bl2})"><path d="M0 200l64-44h26l-30 44z" fill="#2A1B16"/><path d="M64 156h26v-14h-3v11h-20v-11h-3z" fill="#2A1B16"/></g>'''
    elif kind == 'cabin':
        s = f'''<defs><linearGradient id="{a}" x2="0" y2="1"><stop stop-color="#1D2B3A"/><stop offset="1" stop-color="#5E7C8A"/></linearGradient><linearGradient id="{b}" x2="0" y2="1"><stop stop-color="#DCE8EE"/><stop offset="1" stop-color="#93AEBB"/></linearGradient>{d}</defs>
<rect width="300" height="200" fill="url(#{a})"/><g fill="#fff" opacity=".7"><circle cx="40" cy="24" r="1"/><circle cx="96" cy="14" r="1.2"/><circle cx="210" cy="30" r="1"/><circle cx="262" cy="16" r="1.2"/><circle cx="150" cy="40" r=".9"/></g>
<g filter="url(#{bl2})"><g fill="#20353B">{''.join(f'<path d="M{x} 150l{w} -{h} {w} {h}z"/>' for x, w, h in [(-10,22,80),(26,20,96),(60,24,70),(206,22,90),(240,24,104),(276,20,76)])}</g>
<g fill="#14262B">{''.join(f'<path d="M{x} 160l{w} -{h} {w} {h}z"/>' for x, w, h in [(8,18,64),(190,18,60),(226,20,74),(264,22,66)])}</g>
<path d="M0 150c60-10 120-8 300 0v50H0z" fill="url(#{b})"/>
<path d="M96 150v-36l44-28 44 28v36z" fill="#5A3A28"/><path d="M88 116l52-34 52 34-6 6-46-30-46 30z" fill="#EEF4F6"/><rect x="110" y="122" width="20" height="18" fill="#FFC867"/><rect x="150" y="120" width="16" height="30" fill="#3A2418"/><rect x="164" y="74" width="9" height="18" fill="#4A3022"/></g>
<path d="M100 150h50l-6 26h-40z" fill="#FFC867" opacity=".35" filter="url(#{bl})"/><ellipse cx="172" cy="56" rx="10" ry="14" fill="#C9D6DC" opacity=".35" filter="url(#{bl})"/>'''
    elif kind == 'trail':
        s = f'''<defs><linearGradient id="{a}" x2="0" y2="1"><stop stop-color="#5BA7E0"/><stop offset="1" stop-color="#CFE9F7"/></linearGradient>{d}</defs>
<rect width="300" height="200" fill="url(#{a})"/><g fill="#fff" filter="url(#{bl})" opacity=".9"><ellipse cx="70" cy="40" rx="44" ry="12"/><ellipse cx="220" cy="62" rx="56" ry="13"/></g>
<g filter="url(#{bl2})"><path d="M0 120l60-40 50 30 60-50 70 56 60-30v114H0z" fill="#7FA7A0"/><path d="M0 140c50-30 110-30 170-6s90 10 130-10v76H0z" fill="#6FA35A"/><path d="M0 164c70-20 150-12 300 6v30H0z" fill="#3F7A3C"/>
<path d="M150 200c-10-22 30-30 16-46s-36-12-28-26" fill="none" stroke="#E8D7A9" stroke-width="7" stroke-linecap="round"/>
<circle cx="176" cy="138" r="3" fill="#E24B3B"/><path d="M176 141v9" stroke="#2A2A2A" stroke-width="2.500"/></g>'''
    elif kind == 'breakfast':
        s = f'''<defs><linearGradient id="{a}" x2="1" y2="1"><stop stop-color="#C99A6B"/><stop offset="1" stop-color="#8A5E3A"/></linearGradient>{d}</defs>
<rect width="300" height="200" fill="url(#{a})"/><g stroke="#6E4628" stroke-opacity=".35"><path d="M0 50h300M0 104h300M0 156h300"/></g>
<g filter="url(#{bl})" fill="#2A160A" opacity=".5"><circle cx="108" cy="108" r="58"/><circle cx="226" cy="74" r="32"/><ellipse cx="236" cy="160" rx="40" ry="20"/></g>
<g filter="url(#{bl2})"><circle cx="100" cy="100" r="58" fill="#F4EFE6"/><circle cx="100" cy="100" r="42" fill="#E9E2D4"/><circle cx="88" cy="96" r="20" fill="#fff"/><circle cx="90" cy="96" r="9" fill="#F5B62E"/><path d="M110 112c12-12 28-8 30 6-10 8-24 6-30-6z" fill="#D9843B"/><path d="M96 70c8-6 20-4 24 4" stroke="#4E8A3A" stroke-width="5" fill="none" stroke-linecap="round"/>
<circle cx="220" cy="68" r="30" fill="#F7F3EA"/><circle cx="220" cy="68" r="22" fill="#4A2B18"/><circle cx="214" cy="62" r="6" fill="#7A4A2C" opacity=".6"/>
<rect x="196" y="136" width="78" height="44" rx="4" fill="#E7EDE2" transform="rotate(-6 235 158)"/><path d="M204 150l62-6M206 162l62-6" stroke="#93A98C" stroke-width="3"/>
<rect x="20" y="30" width="5" height="120" rx="2.500" fill="#D9D9D9" transform="rotate(4 22 90)"/></g>'''
    elif kind == 'canoe':
        s = f'''<defs><linearGradient id="{a}" x2="0" y2="1"><stop stop-color="#9ED0D6"/><stop offset="1" stop-color="#2D6F7E"/></linearGradient>{d}</defs>
<rect width="300" height="200" fill="url(#{a})"/><path d="M0 0h300v46c-80-14-200 10-300-6z" fill="#34524A"/><path d="M0 40c100 16 220-8 300 6v10c-90-10-210 12-300-4z" fill="#1F3A35" opacity=".5"/>
<g stroke="#fff" stroke-opacity=".3" stroke-width="1.500"><path d="M30 90h60M150 80h80M60 160h90M200 170h70M20 130h40"/></g>
<g filter="url(#{bl2})"><ellipse cx="160" cy="132" rx="92" ry="9" fill="#123C46" opacity=".5"/><path d="M70 112c40 10 140 10 180 0-8 22-40 26-90 26s-82-4-90-26z" fill="#D9482F"/><path d="M78 114c40 8 124 8 164 0" stroke="#F3E9D8" stroke-width="3" fill="none"/>
<circle cx="140" cy="98" r="7" fill="#E4B48F"/><path d="M131 118c0-12 18-12 18 0z" fill="#F2C14E"/><circle cx="182" cy="100" r="7" fill="#8D5A3C"/><path d="M173 119c0-12 18-12 18 0z" fill="#34435E"/><path d="M196 96l34 44" stroke="#7A5236" stroke-width="3" stroke-linecap="round"/></g>'''
    elif kind == 'tools':
        s = f'''<defs><linearGradient id="{a}" x2="1" y2="1"><stop stop-color="#E8E2D4"/><stop offset="1" stop-color="#BFB6A2"/></linearGradient>{d}</defs>
<rect width="300" height="200" fill="url(#{a})"/><g filter="url(#{bl})" fill="#3B3226" opacity=".35"><rect x="52" y="46" width="34" height="130" rx="6"/><rect x="128" y="40" width="40" height="140"/><circle cx="236" cy="110" r="46"/></g>
<g filter="url(#{bl2})"><rect x="46" y="96" width="30" height="76" rx="8" fill="#C4472F"/><rect x="56" y="34" width="10" height="66" fill="#C9CED3"/><path d="M56 34l5-10 5 10z" fill="#C9CED3"/>
<rect x="122" y="30" width="38" height="140" rx="3" fill="#F3D34A"/><g stroke="#2A2418" stroke-width="2">{''.join(f'<path d="M122 {y}h{12 if i%2 else 20}"/>' for i, y in enumerate(range(42,166,12)))}</g>
<circle cx="230" cy="104" r="44" fill="#2F4858"/><circle cx="230" cy="104" r="33" fill="#F4F1EA"/><path d="M230 104l14-20" stroke="#C4472F" stroke-width="3.500" stroke-linecap="round"/><circle cx="230" cy="104" r="4" fill="#2A2418"/></g>'''
    return svg(W, H, s.replace('.500', '.5') + grain(W, H, .3), cls)
