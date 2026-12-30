# Four colour systems. Each has a field colour (sidebar), a lead colour (actions, selection) and a partner (badges, highlights).
T = {}
T['citron'] = dict(name='Citron and Blackberry', short='Citron', role=('Blackberry field', 'Citron lead', 'Lilac-grey partner'),
 light=dict(win='#F4F3F8', side='#2A2040', side_ink='#F1EDFA', side_ink2='#B9AFD3', side_sel='#40335F', side_sel_ink='#FFFFFF', side_line='#3C3058',
  list='#F7F6FA', paper='#FFFFFF', field='#ECEAF2', ink='#1B1530', ink2='#5C556F', line='#E3E0EB', lead='#CDEB3C', on_lead='#1C2200', lead_text='#3B2C66', lead_soft='#EAF5B4',
  partner='#DCD5F0', on_partner='#2A2040', dot='#2A2040', star='#7A8F00', danger='#B3261E', ok='#2E6B1F', focus='#2A2040'),
 dark=dict(win='#0D0A16', side='#0D0A16', side_ink='#EDE8F7', side_ink2='#A39ABD', side_sel='#2A2142', side_sel_ink='#FFFFFF', side_line='#221A36',
  list='#151022', paper='#1A142B', field='#231C38', ink='#F1EDFA', ink2='#B0A7C7', line='#2C2444', lead='#D4F03C', on_lead='#1C2200', lead_text='#D4F03C', lead_soft='#343C12',
  partner='#3B2F5E', on_partner='#EDE8F7', dot='#D4F03C', star='#D4F03C', danger='#FF8A80', ok='#A8E08A', focus='#D4F03C'))
T['bloom'] = dict(name='Rose and Pistachio', short='Rose', role=('Rose-petal field', 'Rose lead', 'Pistachio partner'),
 light=dict(win='#FFF8FA', side='#FAD9E4', side_ink='#4A1230', side_ink2='#7E3C59', side_sel='#FFFFFF', side_sel_ink='#4A1230', side_line='#F0C3D2',
  list='#FFF8FA', paper='#FFFFFF', field='#F8E9EE', ink='#26101A', ink2='#6B535E', line='#F1DDE4', lead='#D42A6A', on_lead='#FFFFFF', lead_text='#B81D5B', lead_soft='#FCE0EA',
  partner='#C3E37E', on_partner='#22300A', dot='#D42A6A', star='#D42A6A', danger='#A3201A', ok='#3F6B12', focus='#4A1230'),
 dark=dict(win='#150B10', side='#2B1220', side_ink='#FBE6EE', side_ink2='#C99AAE', side_sel='#45203346'[:7], side_sel_ink='#FFFFFF', side_line='#3A1A2B',
  list='#1A0E14', paper='#20121A', field='#2C1823', ink='#FBEAF0', ink2='#C2A6B2', line='#38202C', lead='#FF6F9F', on_lead='#3A0A1E', lead_text='#FF8FB3', lead_soft='#48182D',
  partner='#C5E384', on_partner='#22300A', dot='#FF6F9F', star='#FF8FB3', danger='#FF8A80', ok='#C5E384', focus='#FF8FB3'))
T['cocoa'] = dict(name='Cocoa and Sky', short='Cocoa', role=('Sky field', 'Cocoa lead', 'Sky partner'),
 light=dict(win='#F5FAFE', side='#D3E9FA', side_ink='#33200F', side_ink2='#54463A', side_sel='#FFFFFF', side_sel_ink='#33200F', side_line='#BBD8EE',
  list='#F6FAFD', paper='#FFFFFF', field='#E9F1F7', ink='#2A1C12', ink2='#66584D', line='#DCE7EF', lead='#5C3620', on_lead='#FFFFFF', lead_text='#6B3F22', lead_soft='#D9ECFA',
  partner='#8CCBF7', on_partner='#0A2A42', dot='#5C3620', star='#8A5A2B', danger='#A3201A', ok='#2E6B3A', focus='#33200F'),
 dark=dict(win='#120E0B', side='#14222E', side_ink='#E6F2FB', side_ink2='#9DB4C6', side_sel='#213547', side_sel_ink='#FFFFFF', side_line='#1E3040',
  list='#17120E', paper='#1D1712', field='#2A211A', ink='#F6EDE5', ink2='#BBAA9C', line='#33281F', lead='#E6B58C', on_lead='#2E1A0C', lead_text='#EBC29F', lead_soft='#1C3346',
  partner='#8CCBF7', on_partner='#0A2A42', dot='#8CCBF7', star='#E6B58C', danger='#FF8A80', ok='#A8E0B0', focus='#8CCBF7'))
T['peach'] = dict(name='Peach and Oxblood', short='Peach', role=('Peach field', 'Oxblood lead', 'Peach partner'),
 light=dict(win='#FFF9F5', side='#FFD9C2', side_ink='#4A0F1A', side_ink2='#75403D', side_sel='#FFFFFF', side_sel_ink='#4A0F1A', side_line='#F5C3A6',
  list='#FFF9F5', paper='#FFFFFF', field='#FAEBE2', ink='#2B1114', ink2='#6D5355', line='#F2E0D6', lead='#7B1C2E', on_lead='#FFFFFF', lead_text='#7B1C2E', lead_soft='#FFE3D2',
  partner='#FFB590', on_partner='#3B0D10', dot='#7B1C2E', star='#7B1C2E', danger='#A3201A', ok='#3A6B2E', focus='#4A0F1A'),
 dark=dict(win='#150B0C', side='#2E1218', side_ink='#FFE8DC', side_ink2='#D2A29A', side_sel='#4A2028', side_sel_ink='#FFFFFF', side_line='#3D1A21',
  list='#1A0F10', paper='#201314', field='#2D1B1D', ink='#FBECE6', ink2='#C4A8A4', line='#3A2325', lead='#FFAE8A', on_lead='#3B0D10', lead_text='#FFB899', lead_soft='#4D1B24',
  partner='#F0738A', on_partner='#2B0A10', dot='#FFAE8A', star='#FFAE8A', danger='#FF8A80', ok='#B5E0A0', focus='#FFB899'))

def lum(h):
    h = h.lstrip('#'); r, g, b = [int(h[i:i+2], 16)/255 for i in (0, 2, 4)]
    f = lambda c: c/12.92 if c <= .03928 else ((c+.055)/1.055)**2.4
    return .2126*f(r)+.7152*f(g)+.0722*f(b)
def cr(a, b):
    la, lb = sorted([lum(a), lum(b)], reverse=True); return (la+.05)/(lb+.05)

PAIRS = [('ink','paper',4.5),('ink','list',4.5),('ink2','paper',4.5),('ink2','list',4.5),('ink2','lead_soft',4.5),('ink','lead_soft',4.5),('ink2','field',4.5),
 ('on_lead','lead',4.5),('lead_text','paper',4.5),('lead_text','list',4.5),('lead_text','lead_soft',4.5),('side_ink','side',4.5),('side_ink2','side',4.5),('side_sel_ink','side_sel',4.5),
 ('on_partner','partner',4.5),('dot','list',3),('dot','lead_soft',3),('star','list',3),('danger','paper',4.5),('ok','paper',4.5),('focus','paper',3),('focus','list',3)]
def check():
    bad = 0
    for k, t in T.items():
        for m in ('light', 'dark'):
            for a, b, need in PAIRS:
                c = cr(t[m][a], t[m][b])
                if c < need: bad += 1; print(f'FAIL {k} {m} {a} on {b}: {c:.2f} < {need}')
    print('contrast failures:', bad)
def css():
    out = ''
    for k, t in T.items():
        for m in ('light', 'dark'):
            sel = f'.t-{k}' + ('.dark' if m == 'dark' else '')
            out += sel + '{' + ''.join(f'--{a.replace("_","-")}:{v};' for a, v in t[m].items()) + '}\n'
    return out
if __name__ == '__main__': check()
