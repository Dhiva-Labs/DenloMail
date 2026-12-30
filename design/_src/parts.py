from lib import *
import themes

def sidebar(active='inbox'):
    def a(key, icon, label, n=''):
        return f'<a class="{"on" if key == active else ""}">{ico(icon)}{label}{f"<span class=n>{n}</span>" if n else ""}</a>'
    return f'''<aside class="side">
<div class="acct"><span class="pp">{portrait('me')}</span><div><b>Alex Morgan</b><small>All accounts</small></div>{ico('chevrons-up-down',16)}</div>
<a class="write">{ico('square-pen')}Write</a>
<nav class="nav">{a('inbox','inbox','Inbox','12')}{a('starred','star','Starred')}{a('sent','send','Sent')}{a('drafts','file-text','Drafts','2')}{a('archive','archive','Archive')}{a('junk','shield-alert','Junk')}{a('trash','trash-2','Trash')}</nav>
<h6>Folders{ico('plus',15)}</h6>
<nav class="nav">{a('f1','folder','Receipts')}{a('f2','folder','Travel','1')}{a('f3','folder','Family')}</nav>
<h6>Accounts</h6>
<nav class="nav"><a><i class="sw" style="background:var(--lead)"></i>alex@example.com<span class="n">9</span></a><a><i class="sw" style="background:var(--partner);box-shadow:0 0 0 1px var(--side-ink2)"></i>alex@studio.example<span class="n">3</span></a></nav>
<div class="foot"><div class="route"><i></i>Through your SSH proxy</div><nav class="nav">{a('settings','settings','Settings')}</nav></div>
</aside>'''

def fchip(name, kind='pdf', extra=''):
    return f'<span class="fc"><span class="ft {kind if kind != "pdf" else ""}">{kind.upper()}</span>{name}{f" <em>{extra}</em>" if extra else ""}</span>'
def thumb(kind): return f'<span class="th">{photo(kind)}</span>'

def row(av, who, subj, prev, time, unread=False, sel=False, star=False, tag=None, cover=None, atts='', cnt=None):
    cls = 'row' + (' unread' if unread else '') + (' sel' if sel else '')
    return f'''<div class="{cls}">{'<i class="dot"></i>' if unread else ''}{av}
<div><div class="l1"><span class="who">{who}</span>{f'<span class="cnt">{cnt}</span>' if cnt else ''}{f'<span class="tag">{tag}</span>' if tag else ''}<span class="time">{ico('star',14,2,'st',fill='currentColor') if star else ''}{time}</span></div>
<div class="l2"><div class="tx"><div class="subj">{subj}</div><div class="prev">{prev}</div></div>{f'<div class="cover">{cover}</div>' if cover else ''}</div>
{f'<div class="atts">{atts}</div>' if atts else ''}</div></div>'''

def P(w): return f'<div class="a">{portrait(w)}</div>'
def L(w): return f'<div class="a sq">{logo(w)}</div>'

def inbox_rows(sel=0, n=8):
    R = [
     lambda s: row(L('juniper'), 'Juniper Table', 'Your order is on its way', 'Three pieces left our workshop this morning, wrapped in paper and packed by hand.', '09:42', sel=s, tag='Receipt', cover=hero_kitchen(), atts=fchip('Receipt-2041.pdf', 'pdf', '86 KB')),
     lambda s: row(P('emma'), 'Emma, Sam', 'Photos from the lake', 'The best ones are attached. Tell me which you want printed and I will order them tonight.', '09:15', unread=not s, sel=s, cnt='4', atts=thumb('lake')+thumb('canoe')+thumb('cabin')+'<span class="th more">+9</span>'+'<span class="fc"><span class="ft">PDF</span>1</span>'),
     lambda s: row(P('nina'), 'Nina Brandt', 'Notes from this morning', 'Here are the three points we agreed on. I will send the draft budget by Thursday.', '08:51', unread=True, sel=s, star=True),
     lambda s: row(L('northline'), 'Northline Rail', 'Your ticket for 14 January', 'Coach C, seat 42A. Departs 08:12 from platform 3. Show this mail at the gate.', '08:30', sel=s, tag='Ticket', atts=fchip('Ticket-NR48213.pdf', 'pdf', '2 pages')),
     lambda s: row(L('fieldnotes'), 'Field Notes Weekly', 'Issue 48: small tools that last', 'A pocket knife older than its owner, a ruler worth repairing, and why we keep both.', '07:05', sel=s, tag='Newsletter', cover=photo('tools')),
     lambda s: row(P('leo'), 'Leo Marsh', 'Deposit for the cabin', 'Sent it just now. Can you confirm it arrived before the weekend?', 'Yesterday', sel=s, atts=fchip('Budget-March.xlsx', 'xls', '31 KB')),
     lambda s: row(L('pocket'), 'Pocketcloud', 'Your invoice for December', 'Nothing is due. You used 41 GB of 100 GB this month.', 'Yesterday', sel=s, tag='Receipt'),
     lambda s: row(P('maya'), 'Maya Ortiz', 'Sunday breakfast?', 'I found the place with the long table. Ten o\'clock works for everyone but Chris.', 'Mon', sel=s, cover=photo('breakfast')),
    ]
    return ''.join(f(i == sel) for i, f in enumerate(R[:n]))

def listpane(sel=0, focus=False, toast=False):
    return f'''<section class="list"><div class="lhead">
<div class="ltitle"><h1>Inbox</h1><span>12 unread</span><span class="sync">{ico('refresh-cw',16)}</span></div>
<div class="search{' focus' if focus else ''}">{ico('search',17)}Search mail, people and files<kbd>Ctrl K</kbd></div>
<div class="chips"><span class="chip on">All</span><span class="chip">Unread</span><span class="chip">{ico('star',14,2)}Starred</span><span class="chip">{ico('paperclip',14,2)}Files</span></div>
</div><div class="day"><span>Today</span></div><div class="rows">{inbox_rows(sel)}</div>{f'<div class="toast">1 mail archived<a>{ico("undo-2",16,2.2)}Undo</a></div>' if toast else ''}</section>'''

def toolbar(star=False):
    return f'''<div class="tb"><a class="ib">{ico('archive')}</a><a class="ib">{ico('trash-2')}</a><a class="ib">{ico('folder-input')}</a><a class="ib">{ico('mail')}</a><a class="ib{' on' if star else ''}">{ico('star', fill='currentColor' if star else 'none')}</a>
<span class="sp"></span><a class="ib">{ico('reply-all')}</a><a class="ib">{ico('forward')}</a><a class="ib">{ico('ellipsis')}</a><a class="btn pri" style="margin-left:8px">{ico('reply')}Reply</a></div>'''

def jt(mobile=False):
    def item(k, n, v, p): return f'<div class="jt-item"><div class="p">{product(k)}</div><div><b>{n}</b><span>{v}</span></div><em>{p}</em></div>'
    def card(k, n, p): return f'<div><div class="p">{product(k)}</div><b>{n}</b><span>{p}</span></div>'
    return f'''<div class="jt{' m' if mobile else ''}">
<div class="jt-top"><span class="jt-brand">{logo('juniper','')}Juniper Table</span><span class="jt-nav"><a>Shop</a><a>Journal</a><a>Your account</a></span></div>
<div class="jt-hero">{hero_kitchen()}<div class="jt-hl"><small>Order 2041</small><h1>It’s on its way, Alex.</h1></div></div>
<div class="jt-body"><p>Three pieces left our workshop this morning, wrapped in paper and packed by hand. They should reach you on <b>Monday 4 January</b>.</p>
<div class="jt-steps"><div class="d"><i></i>Packed<span>Today, 07:10</span></div><div class="c"><i></i>On its way<span>Left at 09:30</span></div><div><i></i>Out for delivery</div><div><i></i>Delivered</div></div>
<div class="jt-cta"><a class="jt-btn">Track your parcel</a><a class="jt-link">Change the delivery day</a></div>
<div class="jt-cols"><div><h3>In this parcel</h3>{item('bowl','Serving bowl','Clay red, 24 cm','$38.00')}{item('cup','Stoneware cup','Oat, set of two','$26.00')}{item('pot','Herb pot','Forest green','$22.00')}</div>
<div class="jt-sum"><h3>Delivering to</h3>Alex Morgan<br>12 Garden Row, Flat 3<br>Northfield<table><tr><td>Items</td><td>$86.00</td></tr><tr><td>Delivery</td><td>$4.50</td></tr><tr><td>Paid</td><td>$90.50</td></tr></table></div></div>
<h3 style="margin-top:28px">Goes well with</h3><div class="jt-3">{card('jug','Milk jug','$24.00')}{card('board','Oak board','$32.00')}{card('linen','Linen cloths','$18.00')}</div>
</div></div>'''

def mail_head(phone=False):
    return f'''<h2>Your order is on its way</h2>
<div class="from"><div class="a sq">{logo('juniper')}</div><div><div><b>Juniper Table</b>{'' if phone else '<span class="ad">orders@junipertable.example</span>'}</div><div class="to">to me{ico('chevron-down',14)}</div></div><div class="when">{'09:42' if phone else 'Today, 09:42'}</div></div>
<div class="quiet">{ico('shield-check',15,2,'ok')}<span>Pictures shown. 2 tracking pictures blocked.</span>{'' if phone else fchip('Receipt-2041.pdf','pdf','86 KB')}</div>'''

def reading():
    return f'''<section class="read">{toolbar()}<div class="mh">{mail_head()}</div><div class="frame">{jt()}<i class="scroll"></i></div></section>'''

def status():
    return f'<div class="stat"><span>9:41</span><span>{ico("signal",16,2.2)}{ico("wifi",16,2.2)}{ico("battery-full",20,2)}</span></div>'
