from parts import *
REC = 'citron'
BOARDS = {}
def board(name):
    def d(f): BOARDS[name] = f; return f
    return d

@board('desktop-reading')
def _():
    return ('Denlo Mail, reading on desktop', 1440, 900, f'<div class="app">{sidebar()}{listpane(0, toast=True)}{reading()}</div>')

@board('phone-inbox')
def _():
    b = f'''<div class="phone">{status()}<div class="phead"><div class="t"><div><h1>Inbox</h1><small>12 unread in 2 accounts</small></div><span class="me">{portrait('me')}</span></div>
<div class="search">{ico('search',20)}Search mail, people and files</div>
<div class="chips"><span class="chip on">All</span><span class="chip">Unread</span><span class="chip">{ico('star',15,2)}Starred</span><span class="chip">{ico('paperclip',15,2)}Files</span></div></div>
<div class="day"><span>Today</span></div><div class="rows">{inbox_rows(-1, 6)}</div>
<a class="fab">{ico('square-pen',22)}Write</a>
<nav class="pnav"><a class="on"><span>{ico('inbox',22)}</span>Inbox</a><a><span>{ico('star',22)}</span>Starred</a><a><span>{ico('folder',22)}</span>Folders</a><a><span>{ico('settings',22)}</span>Settings</a></nav><i class="bar"></i></div>'''
    return ('Denlo Mail, inbox on a phone', 412, 915, b)

@board('phone-mail')
def _():
    b = f'''<div class="phone" style="background:var(--paper)">{status()}<div class="ptop"><a class="pb">{ico('arrow-left',22)}</a><span class="sp"></span><a class="pb">{ico('archive',22)}</a><a class="pb">{ico('trash-2',22)}</a><a class="pb">{ico('star',22)}</a><a class="pb">{ico('ellipsis-vertical',22)}</a></div>
<div class="pm-h">{mail_head(True)}</div>
<div style="flex:1;min-height:0;overflow:hidden;margin:0 10px;border-radius:20px 20px 0 0;border:1px solid var(--line);border-bottom:0">{jt(True)}</div>
<div class="pact"><a class="btn pri">{ico('reply',20)}Reply</a><a class="btn sec">{ico('reply-all',20)}</a><a class="btn sec">{ico('forward',20)}</a></div><i class="bar"></i></div>'''
    return ('Denlo Mail, a designed mail on a phone', 412, 915, b)

@board('desktop-conversation')
def _():
    conv = f'''<section class="read">{toolbar(star=True)}<div class="mh" style="padding-bottom:14px"><h2 style="margin-bottom:6px">Photos from the lake</h2>
<div class="quiet" style="margin-top:0;font-size:13px">4 messages between Emma, Sam and you<span class="sp"></span>{ico('shield-check',15,2,'ok')}Pictures shown. Nothing was blocked.</div></div>
<div class="conv">
<div class="msg col"><div class="hd"><div class="a">{portrait('emma')}</div><b>Emma Lindqvist</b><span class="snip">Here is the first batch from Saturday. The light on the water was unreal.</span><span class="when">Sat, 18:20</span></div></div>
<div class="msg col"><div class="hd"><div class="a">{portrait('me')}</div><b>You</b><span class="snip">These are great. Can you send the ones from the canoe too?</span><span class="when">Sat, 19:02</span></div></div>
<div class="msg"><div class="hd"><div class="a">{portrait('emma')}</div><div><b>Emma Lindqvist</b><span class="to">to you and Sam</span></div><span class="when">{ico('paperclip',14,2)}12 &nbsp; Today, 09:15</span></div>
<div class="bd"><p>The best ones are attached. Tell me which you want printed and I will order them tonight.</p>
<div class="grid3"><div>{photo('lake')}</div><div>{photo('canoe')}</div><div>{photo('trail')}</div><div>{photo('breakfast')}</div><div class="more">{photo('cabin')}</div></div>
<div class="cap"><span>12 photos, 38 MB</span><a>{ico('images',15,2)}Open as a gallery</a><a>{ico('download',15,2)}Save all</a></div></div></div>
<div class="msg"><div class="hd"><div class="a">{portrait('sam')}</div><div><b>Sam Okafor</b><span class="to">to Emma and you</span></div><span class="when">{ico('paperclip',14,2)}1 &nbsp; Today, 09:31</span></div>
<div class="bd"><p>Final itinerary for March. We leave at eight, and the cabin key is with the neighbour.</p>
<div class="pdf"><div class="page"><b>Cabin weekend<br>14 to 16 March</b><i></i><i style="width:80%"></i><u>{photo('trail')}</u><i></i><i></i><i style="width:60%"></i><i style="margin-top:7px"></i><i style="width:90%"></i><i style="width:70%"></i></div>
<div class="meta"><b>Itinerary-March.pdf</b><span>3 pages, 214 KB</span><div><a class="btn sec" style="height:34px">Open</a><a class="btn txt" style="height:34px">{ico('download',16,2)}Save</a></div></div></div></div></div>
</div>
<div class="qr"><div class="a">{portrait('me')}</div><span class="ph">Reply to Emma and Sam</span><a class="ib">{ico('type')}</a><a class="ib">{ico('image')}</a><a class="ib">{ico('paperclip')}</a><a class="ib">{ico('maximize-2',17)}</a><a class="btn pri" style="height:36px">{ico('send',16,2)}Send</a></div></section>'''
    return ('Denlo Mail, a conversation in the dark look', 1440, 900, f'<div class="app">{sidebar()}{listpane(1, focus=True)}{conv}</div>', dict(cls='dark'))

def fmtbar(phone=False):
    I = lambda n, c='': f'<a class="ib {c}">{ico(n, 20 if phone else 17, 2)}</a>'
    if phone:
        return f'<div class="fmt" style="justify-content:space-between;border-bottom:0;padding:4px 6px">{"".join(f"<a class=\'pb\' style=\'width:44px;height:44px;border-radius:12px;{st}\'>{ico(n,20,2)}</a>" for n, st in [("bold","background:var(--lead-soft)"),("italic",""),("underline",""),("list",""),("link",""),("baseline",""),("image",""),("paperclip","")])}</div>'
    return f'''<div class="fmt"><span class="dd">Heading{ico('chevron-down',14,2)}</span><span class="sep"></span>{I('bold','act')}{I('italic')}{I('underline')}{I('strikethrough')}<span class="sep"></span>
<a class="ib"><i class="sw" style="background:var(--ink)"></i></a>{I('highlighter')}<span class="sep"></span>{I('list')}{I('list-ordered')}{I('text-quote')}{I('align-left')}<span class="sep"></span>{I('link')}{I('image')}{I('paperclip')}<span class="sp"></span>{I('undo-2')}</div>'''

def compose_body(phone=False):
    w, h = (250, 150) if phone else (330, 176)
    return f'''<h4>Cabin weekend, the plan</h4>
<p>Hi both, here is where we landed after this morning’s call. <b>We leave Friday at eight</b> and are back Sunday evening.</p>
<ul><li>Sam drives; I bring the food for Saturday</li><li>Emma has the key and the <a>booking confirmation</a></li><li><mark>Bring warm boots</mark>, the path is still icy</li></ul>
<div class="inl" style="width:{w}px;height:{h}px"><div class="im">{photo('cabin')}</div>
<div class="ibar"><span>Small</span><span class="o">Fit</span><span>Full size</span></div>
<i class="h" style="left:-8px;top:-8px"></i><i class="h" style="right:-8px;top:-8px"></i><i class="h" style="left:-8px;bottom:-8px"></i><i class="h" style="right:-8px;bottom:-8px"></i></div>
<p>This is the one from last year. Same room for all of us<span class="caret"></span></p>'''

@board('desktop-compose')
def _():
    sheet = f'''<div class="scrim"></div><div class="sheet" style="left:330px;top:40px;width:780px;height:820px">
<div class="sh-top"><h3>New message</h3><span class="sp"></span><a class="ib">{ico('minus')}</a><a class="ib">{ico('maximize-2',17)}</a><a class="ib">{ico('x')}</a></div>
<div class="fld"><label>From</label><span class="pill acc"><i style="background:var(--lead);box-shadow:0 0 0 1px var(--ink2)"></i>alex@example.com{ico('chevron-down',14,2)}</span><span class="r">{ico('shield-check',15,2)}Sent through your SSH proxy</span></div>
<div class="fld"><label>To</label><span class="pill"><span class="a">{portrait('emma')}</span>Emma Lindqvist{ico('x',13,2.2)}</span><span class="pill"><span class="a">{portrait('sam')}</span>Sam Okafor{ico('x',13,2.2)}</span><span class="r"><a>Cc</a><a>Bcc</a></span></div>
<div class="fld"><label>Subject</label><b style="font-weight:600">Cabin weekend, 14 to 16 March</b></div>
{fmtbar()}
<div class="body">{compose_body()}</div>
<div class="tray"><div class="att"><div class="t"><span class="ft">PDF</span></div><div><b>Itinerary-March.pdf</b><span>214 KB</span></div>{ico('x',15,2)}</div>
<div class="att"><div class="t">{photo('lake')}</div><div><b>Lake-at-dusk.jpg</b><span>3.1 MB</span></div>{ico('x',15,2)}</div>
<div class="att"><div class="t"><span class="ft xls">XLS</span></div><div><b>Budget-March.xlsx</b><span>31 KB</span></div>{ico('x',15,2)}</div>
<span class="cap2">3.3 MB of 25 MB</span></div>
<div class="sh-foot"><a class="btn pri" style="height:42px;padding:0 20px">{ico('send',17,2)}Send</a><span class="note">You can undo for 10 seconds after sending.</span><span class="sp"></span><span class="note">Draft saved at 10:04</span><a class="ib">{ico('trash-2')}</a></div></div>'''
    return ('Denlo Mail, writing on desktop', 1440, 900, f'<div class="app">{sidebar()}{listpane(1)}{reading()}{sheet}</div>')

@board('phone-compose')
def _():
    b = f'''<div class="phone" style="background:var(--paper)">{status()}<div class="ptop"><a class="pb">{ico('x',22)}</a><b style="font-size:17px;font-weight:650;margin-left:4px">New message</b><span class="sp"></span><a class="btn pri" style="height:44px;border-radius:22px;margin-right:10px">{ico('send',17,2)}Send</a></div>
<div class="fld" style="padding:0 18px;min-height:52px"><label>From</label><span class="pill acc" style="height:34px;border-radius:17px"><i style="background:var(--lead);box-shadow:0 0 0 1px var(--ink2)"></i>alex@example.com{ico('chevron-down',14,2)}</span></div>
<div class="fld" style="padding:0 18px;min-height:52px"><label>To</label><span class="pill" style="height:34px;border-radius:17px"><span class="a">{portrait('emma')}</span>Emma</span><span class="pill" style="height:34px;border-radius:17px"><span class="a">{portrait('sam')}</span>Sam</span><span class="r">{ico('plus',20,2)}</span></div>
<div class="fld" style="padding:0 18px;min-height:52px"><label>Subject</label><b style="font-weight:600;white-space:nowrap">Cabin weekend, 14 to 16 March</b></div>
<div class="body" style="border-top:1px solid var(--line);padding:16px 20px;font-size:16px;line-height:1.5">{compose_body(True)}</div>
<div class="tray" style="padding:10px 12px;overflow:hidden"><div class="att"><div class="t"><span class="ft">PDF</span></div><div><b>Itinerary-March.pdf</b><span>214 KB</span></div>{ico('x',16,2)}</div>
<div class="att" style="flex:none"><div class="t">{photo('lake')}</div><div><b>Lake-at-dusk.jpg</b><span>3.1 MB</span></div>{ico('x',16,2)}</div></div>
{fmtbar(True)}<div style="height:22px;flex:none"></div><i class="bar"></i></div>'''
    return ('Denlo Mail, writing on a phone', 412, 915, b)

@board('settings-proxy')
def _():
    def inp(l, v, pre='', post=''): return f'<div class="inp"><label>{l}</label><div>{pre}{v}{post}</div></div>'
    def nav(i, l, on=False): return f'<a class="{"on" if on else ""}">{ico(i)}{l}</a>'
    page = f'''<div class="set"><div class="snav"><h1>Settings</h1>{nav('user-round','Accounts and proxy',True)}{nav('palette','Look and colours')}{nav('bell','Notifications')}{nav('image','Pictures and privacy')}{nav('pen-line','Writing and signatures')}{nav('hard-drive','Storage on this device')}{nav('info','About Denlo Mail')}</div>
<div class="spage"><h2>Proxy for the whole app</h2><p class="sub">Every account sends and fetches mail through this route unless it has its own below.</p>
<div class="card"><div class="seg"><span>Off</span><span class="on">{ico('key-round',15,2)}SSH</span><span>SOCKS5</span><span>HTTP</span></div>
<div class="form">{inp('Server','bastion.example.com')}{inp('Port','22')}{inp('User name','alex')}{inp('Sign in with','Key file: id_ed25519','',ico('chevron-down',15,2))}</div>
<div class="res">{ico('circle-check',18,2,'ok')}<span><b>Working.</b> Mail leaves from 203.0.113.24, answered in 182 ms. Checked a minute ago.</span><a class="btn sec">{ico('refresh-cw',15,2)}Check again</a></div></div>
<h2>Accounts</h2><p class="sub">Each account can follow the app, use its own proxy, or connect directly.</p>
<div class="card" style="padding-bottom:16px">
<div class="arow"><span class="mono" style="background:var(--lead);color:var(--on-lead)">A</span><div><b>alex@example.com</b><span class="st"><i></i>Up to date. 9 unread.</span></div><div class="seg sm"><span class="on">Same as app</span><span>Own proxy</span><span>Direct</span></div></div>
<div class="arow"><span class="mono" style="background:var(--partner);color:var(--on-partner)">S</span><div><b>alex@studio.example</b><span class="st"><i></i>Up to date. 3 unread.</span></div><div class="seg sm"><span>Same as app</span><span class="on">Own proxy</span><span>Direct</span></div></div>
<div class="own"><div class="seg sm"><span>SSH</span><span class="on">SOCKS5</span><span>HTTP</span></div>
<div class="form">{inp('Server','127.0.0.1')}{inp('Port','1080')}{inp('User name','<span style="color:var(--ink2)">Not needed</span>')}{inp('Password','<span style="letter-spacing:2px">••••••••••</span>','',ico('eye-off',16,2))}</div>
<div class="res" style="margin-top:12px">{ico('circle-check',18,2,'ok')}<span><b>Working.</b> Answered in 41 ms.</span><a class="btn sec">Check again</a></div></div>
<div class="arow last"><span class="mono" style="background:var(--field);color:var(--ink)">H</span><div><b>hello@morgan.example</b><span class="st"><i style="background:var(--ink2)"></i>Direct connection. Up to date.</span></div><div class="seg sm"><span>Same as app</span><span>Own proxy</span><span class="on">Direct</span></div></div>
</div><a class="btn sec">{ico('plus',16,2)}Add an account</a></div></div>'''
    return ('Denlo Mail, accounts and proxy', 1440, 900, f'<div class="app">{sidebar("settings")}{page}</div>')

def sk(w, h, r=6, st=''): return f'<i class="sk" style="width:{w};height:{h}px;border-radius:{r}px;{st}"></i>'
def skrow():
    return f'<div class="row"><i class="sk" style="width:40px;height:40px;border-radius:50%"></i><div>{sk("46%",12,6,"margin:4px 0 9px")}{sk("72%",11,6,"margin-bottom:8px")}{sk("94%",10)}{sk("56px",42,8,"margin-top:10px;display:inline-block")} {sk("56px",42,8,"display:inline-block")}</div></div>'
def lrow(stage):
    blur = ' blur' if stage == 2 else ''
    a = f'<span class="th{blur}">{photo("lake")}</span><span class="th{blur}">{photo("canoe")}</span><span class="th more">+10</span>'
    av = P('emma') if stage == 3 else '<div class="a" style="background:#E9A98F;display:grid;place-items:center;color:#4A1F12;font-weight:700">E</div>'
    return row(av, 'Emma, Sam', 'Photos from the lake', 'The best ones are attached. Tell me which you want printed.', '09:15', unread=True, cnt='4', atts=a)
def minimail(stage):
    if stage == 1:
        return f'''<div class="mini-m pulse">{sk("78%",20,8,"margin-bottom:14px")}<div style="display:flex;gap:12px;align-items:center">{sk("36px",36,10)}<div style="flex:1">{sk("42%",12,6,"margin-bottom:7px")}{sk("24%",10)}</div></div>
<div class="fr" style="background:var(--paper);margin-top:18px">{sk("100%",190,0)}<div style="padding:16px">{sk("92%",11,6,"margin-bottom:9px")}{sk("96%",11,6,"margin-bottom:9px")}{sk("60%",11,6,"margin-bottom:22px")}{sk("150px",40,20)}</div></div></div>'''
    m = jt(True)
    if stage == 2:
        m = m.replace('<div class="jt-hero">', '<div class="jt-hero blur" style="overflow:hidden">')
    q = f'{ico("shield-check",14,2,"ok")}<span>Pictures shown. 2 tracking pictures blocked.</span>' if stage == 3 else f'{ico("image",14,2)}<span>Loading 5 pictures</span>'
    lg = f'<div class="a sq">{logo("juniper")}</div>' if stage == 3 else '<div class="a sq" style="background:#1E4636"></div>'
    return f'''<div class="mini-m"><h2>Your order is on its way</h2><div class="from">{lg}<div><b>Juniper Table</b><div class="to">to me</div></div><div class="when">09:42</div></div>
<div class="quiet">{q}</div><div class="fr">{m}</div></div>'''

@board('loading')
def _():
    def panel(stage):
        top = (f'<div class="pulse" style="padding-top:10px">{skrow()}</div>' if stage == 1 else f'<div style="padding-top:10px">{lrow(stage)}</div>')
        return f'<div class="panel">{top}{minimail(stage)}</div>'
    sun = '''<svg width="132" height="104" viewBox="0 0 132 104"><circle cx="66" cy="44" r="30" fill="var(--lead)"/><path d="M14 58h104v30a10 10 0 0 1-10 10H24a10 10 0 0 1-10-10z" fill="var(--paper)" stroke="var(--ink)" stroke-width="2.5"/><path d="M14 60l52 24 52-24" fill="none" stroke="var(--ink)" stroke-width="2.5" stroke-linejoin="round"/><g stroke="var(--ink)" stroke-width="2.5" stroke-linecap="round"><path d="M66 2v6M30 16l4 4M102 16l-4 4"/></g></svg>'''
    empty = f'''<div class="panel" style="height:300px"><div class="state">{sun}<h3>You have read everything</h3><p>New mail appears here as it arrives. Checked a moment ago.</p><a class="btn sec">{ico('square-pen',16,2)}Write a mail</a></div></div>'''
    off = f'''<div class="panel" style="height:434px;margin-top:20px"><div class="banner">{ico('wifi-off',18,2)}<div><b>No connection</b>Showing mail saved on this device.</div><a>Try again</a></div>
{row(L('fieldnotes'), 'Field Notes Weekly', 'Issue 48: small tools that last', 'A pocket knife older than its owner, a ruler worth repairing.', '07:05', tag='Newsletter', cover='<div class="nopic">'+ico('image',20,1.75)+'</div>')}
{row(P('nina'), 'Nina Brandt', 'Notes from this morning', 'Here are the three points we agreed on. I will send the draft.', '08:51', unread=True)}
<div class="outbox">{ico('send',16,2)}<span><b style="font-weight:650">1 mail is waiting.</b> It sends by itself when you are back online.</span></div></div>'''
    step = lambda n, t, d: f'<div class="step"><i class="num">{n}</i><div><b>{t}</b><br><span>{d}</span></div></div>'
    b = f'''<div class="bd-page"><div class="bd-h"><h1>Loading, empty and offline</h1><p>Text first from the device, pictures sharpen in place, nothing jumps. No spinners.</p></div>
<div class="cols" style="grid-template-columns:repeat(4,1fr)">
<div>{step(1,'Shapes, at once','Rows and mail keep their final size. A slow pulse, 900 ms.')}{panel(1)}</div>
<div>{step(2,'Words, then soft pictures','Saved text shows first. Each picture starts as a tiny blurred copy.')}{panel(2)}</div>
<div>{step(3,'Sharp, without a jump','Pictures fade to sharp in 180 ms. Tracking pictures are left out.')}{panel(3)}</div>
<div>{step(4,'Nothing to show, or no network','An empty folder says so. Offline keeps saved mail readable.')}{empty}{off}</div>
</div></div>'''
    return ('Denlo Mail, loading and empty states', 1440, 900, b)

@board('colours')
def _():
    cols = ''
    for k, t in themes.T.items():
        def sws(m):
            d = t[m]; items = [('Field', d['side']), ('Lead', d['lead']), ('Select', d['lead_soft']), ('Partner', d['partner']), ('Paper', d['list']), ('Ink', d['ink'])]
            return '<div class="sws">' + ''.join(f'<div><i style="background:{v}"></i>{n}<em>{v}</em></div>' for n, v in items) + '</div>'
        mini = lambda dark: f'<div class="mini t-{k}{" dark" if dark else ""}"><div class="app">{sidebar()}{listpane(0)}{reading()}</div></div>'
        cols += f'''<div><div class="cname"><b>{t['name']}</b>{'<span>Recommended</span>' if k == REC else ''}</div><p class="cdesc">{DESC[k]}</p><div class="mode">Light</div>{mini(False)}{sws('light')}<div class="mode">Dark</div>{mini(True)}{sws('dark')}</div>'''
    b = f'''<div class="bd-page cb"><div class="bd-h"><h1>Four colour systems</h1><p>The same screen in each. A system is a field colour for the sidebar, a lead colour for actions, a partner for badges, and paper for mail.</p></div>
<div class="cols" style="grid-template-columns:repeat(4,327px);justify-content:space-between">{cols}</div></div>'''
    return ('Denlo Mail, four colour systems', 1440, 900, b)

DESC = dict(citron='A dark field in both looks and a lead no other mail app uses. The boldest of the four.', bloom='Soft field, vivid lead. Friendly, and portraits sit well on it.',
 cocoa='Calm and warm. The lead is quiet, so the senders’ own colours stand out most.', peach='The warmest. A deep lead with strong contrast on a pale peach field.')
def mrow(who, av, subj, prev, t, **k): return row(av, who, subj, prev, t, **k)
@board('motion')
def _():
    r1 = lambda: mrow('Nina Brandt', P('nina'), 'Notes from this morning', 'Here are the three points we agreed on.', '08:51', unread=True)
    r2 = lambda: mrow('Emma, Sam', P('emma'), 'Photos from the lake', 'The best ones are attached. Tell me which.', '09:15', cnt='4')
    r3 = lambda: mrow('Northline Rail', L('northline'), 'Your ticket for 14 January', 'Coach C, seat 42A. Departs 08:12.', '08:30', tag='Ticket')
    r4 = lambda: mrow('Leo Marsh', P('leo'), 'Deposit for the cabin', 'Sent it just now. Can you confirm it arrived?', 'Yesterday')
    r5 = lambda: mrow('Maya Ortiz', P('maya'), 'Sunday breakfast?', 'I found the place with the long table.', 'Mon')
    mailv = f'''<div class="lay mailv d1m"><div style="display:flex;padding:0 6px">{'<a class="pb">'+ico('arrow-left',21)+'</a>'}<span class="sp"></span><a class="pb">{ico('archive',21)}</a><a class="pb">{ico('trash-2',21)}</a></div>
<div style="padding:4px 18px"><h2 style="font-size:20px;font-weight:650;letter-spacing:-.01em;margin-bottom:10px">Photos from the lake</h2><div class="from"><div class="a" style="width:36px;height:36px">{portrait('emma')}</div><div><b style="font-size:14px">Emma Lindqvist</b><div class="to">to you and Sam</div></div></div>
<p style="margin:12px 0;font-size:14.5px;line-height:1.5">The best ones are attached. Tell me which you want printed.</p><div style="height:170px;border-radius:14px;overflow:hidden">{photo('lake')}</div>
<div style="display:grid;grid-template-columns:1fr 1fr;gap:6px;margin-top:6px;height:86px"><div style="border-radius:14px;overflow:hidden">{photo('canoe')}</div><div style="border-radius:14px;overflow:hidden">{photo('trail')}</div></div></div></div>'''
    d1 = f'<div class="demo"><div class="lay d1l">{r1()}<div class="d1p" style="border-radius:16px;margin:0 6px"><div style="margin:0 -6px">{r2()}</div></div>{r3()}{r4()}{r5()}</div>{mailv}</div>'
    d2 = f'''<div class="demo"><div class="lay">{r1()}<div class="rw d2h"><div class="under d2u"><span class="d2i">{ico('archive',22,2)}</span></div><div class="d2r" style="background:var(--list);position:relative">{r2()}</div><i class="finger d2f"></i></div>{r3()}{r4()}{r5()}</div></div>'''
    d3 = f'''<div class="demo"><div class="lay">{r1()}<div class="rw d3h">{r2()}</div>{r3()}{r4()}{r5()}</div>
<div class="toast d3t" style="left:12px;right:12px;transform:none;bottom:14px;justify-content:space-between">Archived<a class="d3b">{ico('undo-2',16,2.2)}Undo</a><i class="d3bar"></i></div></div>'''
    sp = lambda rows: '<div class="spec">' + ''.join(f'<div><span>{a}</span><b>{b}</b></div>' for a, b in rows) + '</div>'
    def curve(name, vals, use):
        x1, y1, x2, y2 = vals
        P_ = lambda x, y: f'{8 + x*48:.1f} {56 - y*40:.1f}'
        return f'''<div class="curve"><svg width="64" height="64" viewBox="0 0 64 64"><path d="M{P_(0,0)} C{P_(x1,y1)} {P_(x2,y2)} {P_(1,1)}" fill="none" stroke="var(--ink)" stroke-width="2.25" stroke-linecap="round"/></svg><div><b>{name}</b><span>cubic-bezier({x1}, {y1}, {x2}, {y2})<br>{use}</span></div></div>'''
    css = '''
.d1l{animation:d1l 6s infinite}.d1m{animation:d1m 6s infinite;transform:translateX(100%)}.d1p{animation:d1p 6s infinite}
@keyframes d1l{0%,17%{transform:none;opacity:1;animation-timing-function:var(--e-enter)}22.7%,70%{transform:translateX(-24%);opacity:.6;animation-timing-function:var(--e-leave)}73.4%,100%{transform:none;opacity:1}}
@keyframes d1m{0%,17%{transform:translateX(100%);animation-timing-function:var(--e-enter)}22.7%,70%{transform:none;animation-timing-function:var(--e-leave)}73.4%,100%{transform:translateX(100%)}}
@keyframes d1p{0%,14%{background:transparent;transform:none}15.5%,19%{background:var(--lead-soft);transform:scale(.98)}23%,100%{background:transparent;transform:none}}
.d2r{animation:d2r 6s infinite}.d2h{animation:d2h 6s infinite}.d2u{animation:d2u 6s infinite}.d2i{animation:d2i 6s infinite;display:block}.d2f{animation:d2f 6s infinite}
@keyframes d2r{0%,10%{transform:none;animation-timing-function:ease-in-out}40%,45%{transform:translateX(-58%);animation-timing-function:var(--e-leave)}48.4%,84%{transform:translateX(-104%)}84.1%,100%{transform:none}}
@keyframes d2h{0%,48.4%{height:86px;animation-timing-function:var(--e-std)}52.4%,84%{height:0}88%,100%{height:86px}}
@keyframes d2u{0%,25%{background:var(--field);color:var(--ink2)}27%,100%{background:var(--lead);color:var(--on-lead)}}
@keyframes d2i{0%,25%{transform:scale(.85)}27.3%{transform:scale(1.2)}29.5%,100%{transform:scale(1)}}
@keyframes d2f{0%,8%{opacity:0;transform:translateX(250px)}10%{opacity:.22;transform:translateX(250px);animation-timing-function:ease-in-out}40%,45%{opacity:.22;transform:translateX(70px)}47%,100%{opacity:0;transform:translateX(70px)}}
.d3h{animation:d3h 7s infinite}.d3t{animation:d3t 7s infinite}.d3bar{position:absolute;left:16px;right:96px;bottom:7px;height:2px;border-radius:1px;background:var(--lead);transform-origin:0 50%;animation:d3bar 7s infinite}.d3b{animation:d3b 7s infinite}
@keyframes d3h{0%,10%{height:86px;animation-timing-function:var(--e-std)}13.4%,56%{height:0;animation-timing-function:var(--e-std)}59.4%,100%{height:86px}}
@keyframes d3t{0%,11%{transform:translateY(80px);opacity:0;animation-timing-function:var(--e-enter)}14.4%,57%{transform:none;opacity:1;animation-timing-function:var(--e-leave)}59.9%,100%{transform:translateY(80px);opacity:0}}
@keyframes d3bar{0%,14.4%{transform:scaleX(1);animation-timing-function:linear}100%{transform:scaleX(0)}}
@keyframes d3b{0%,54%{transform:none}55%{transform:scale(.94)}56.5%,100%{transform:none}}
.still .demo *{animation-play-state:paused!important}
.still .d1l,.still .d1m,.still .d1p{animation-delay:-1.19s}.still .d2r,.still .d2h,.still .d2u,.still .d2i,.still .d2f{animation-delay:-2.2s}.still .d3h,.still .d3t,.still .d3bar,.still .d3b{animation-delay:-2.4s}
@media (prefers-reduced-motion:reduce){.demo *{animation:none!important}.d1m{transform:none;opacity:0}.d3t{opacity:1}.rm-note{display:block!important}}
.rm-note{display:none;font-size:13px;font-weight:650;margin-top:10px}
'''
    b = f'''<div class="bd-page"><div class="bd-h"><h1>Motion</h1><p>Movement only answers a touch or a click. Everything is a slide, a fade or a height change, so it runs the same on every system.</p></div>
<div class="cols" style="grid-template-columns:312px 312px 312px 1fr;gap:28px">
<div><div class="step"><div><b>Open a mail</b><br><span>The mail slides over the list; the list steps back.</span></div></div>{d1}{sp([('Press on the row','90 ms, scale 0.98'),('Mail slides in','340 ms, Enter'),('List moves 24% left, dims to 60%','340 ms, Enter'),('Back','200 ms, Leave')])}</div>
<div><div class="step"><div><b>Swipe to archive</b><br><span>The row follows the finger. Past 40% it commits.</span></div></div>{d2}{sp([('Drag','follows the finger 1:1'),('Icon confirms at 40%','140 ms, Spring'),('Row leaves','200 ms, Leave'),('Gap closes','240 ms, Standard')])}</div>
<div><div class="step"><div><b>Archive, then undo</b><br><span>The same bar serves delete and send.</span></div></div>{d3}{sp([('Row closes','240 ms, Standard'),('Bar rises','240 ms, Enter'),('Stays, with a draining line','6 s (send: 10 s)'),('Undo: row reopens in place','240 ms, Standard')])}</div>
<div><div class="step"><div><b>Curves and the rest</b><br><span>Four curves cover the whole app.</span></div></div>
{curve('Standard',(.2,0,0,1),'selection, gaps closing, sheets resizing')}{curve('Enter',(.05,.7,.1,1),'anything arriving: mail, sheet, undo bar')}{curve('Leave',(.3,0,.8,.15),'anything going away')}{curve('Spring',(.3,1.3,.5,1),'small confirmations only: icon, star')}
{sp([('Hover and selection','140 ms, Standard'),('Desktop: mail changes in the pane','140 ms cross-fade'),('Compose sheet opens','340 ms, Enter, from 96% size'),('Star','140 ms, Spring'),('Picture sharpens','180 ms, linear fade'),('Placeholder pulse','900 ms, there and back')]).replace('width:312px','')}
<p style="font-size:13px;color:var(--ink2);line-height:1.45;margin-top:12px"><b style="color:var(--ink);font-weight:650">Reduced motion.</b> When the system asks for less movement, slides and height changes become 140 ms cross-fades, the spring and the pulse are switched off, and undo keeps its full time.</p><p class="rm-note">Reduced motion is on: the demonstrations are paused.</p></div>
</div><script>if(location.hash==='#still')document.body.classList.add('still')</script></div>'''
    return ('Denlo Mail, motion', 1440, 900, b, dict(extra=css))
