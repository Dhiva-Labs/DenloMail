# Denlo Mail: design boards

**The idea.** The app is a quiet frame and every mail is the picture: mail is shown exactly as its sender designed it, and the list is a row of real previews (faces, logos, cover pictures, photo and file thumbnails) on a strong field of colour that belongs to this app alone.

Only the engine is light. The look is full: pictures by default, designed mail, formatted writing.

## Boards (HTML in this folder, pictures in `png/`)
`desktop-reading`, `desktop-conversation` (dark); `phone-inbox`, `phone-mail`, `phone-compose`, `desktop-compose`, `loading`, `colours`, `motion` (open `motion.html` to see it move); `settings-proxy`.
Each HTML file is self-contained (styles, fonts, icons and pictures inline, no network). `tokens.css` is the shared token file that is inlined into each. `_src/` holds the generator (`python3 _src/build.py`, then `_src/render.sh name width height`).

## Type
One family, **Instrument Sans** (variable weight 400 to 700 and width 75 to 100, SIL Open Font License, bundled with the app so every system looks the same). Fallbacks if it is ever not bundled: Segoe UI Variable (Windows), SF Pro (Mac, iPhone), Roboto (Android), Noto Sans (Linux).
The serif in the sample mail (Fraunces) belongs to the invented sender, not to the app.

| Role | Desktop | Phone | Weight |
|---|---|---|---|
| Screen title | 24 / 28 | 32 / 37 | 650 |
| Mail subject | 27 / 32 | 23 / 28 | 650 |
| Sender in list | 14.5 / 20 | 16 / 22 | 500, unread 700 |
| Subject in list | 14 / 20 | 15 / 21 | 500, unread 700 |
| Preview, two lines | 13 / 18 | 14 / 19 | 400 |
| Reading and writing text | 15 to 15.5 / 1.55 | 16 / 1.5 | 400 |
| Small labels, time | 12 to 12.5 | 13 | 500 to 600 |

Sentence case everywhere, no capitals-only labels, tabular figures for times and sizes.

## Spacing, radii, icons
- Spacing steps: 4, 8, 12, 16, 20, 24, 32, 48. Row padding 12; pane padding 20 (desktop), 20 (phone).
- Desktop columns: sidebar 228, list 420, reading takes the rest. Sender designs are centred at their own width (600 here).
- Radii: thumbnails and file chips 8; buttons, fields 12; list rows 16; reading frame 20; sheets 24; chips and people round. People are circles, organisations are rounded squares, so the list can be scanned by shape.
- Icons: one line set at 1.75 stroke, 18 px on desktop and 22 px on phone (2.0 stroke only below 16 px).
- Touch targets 48 on phone (44 minimum), 40 on desktop. Focus is a 2 px ring, 2 px away from the control, in the focus colour.
- One shadow only (sheets, the Write button on phone, the undo bar). No blur behind anything. Rows are flat fills, so lists scroll cheaply.

## Motion
| Curve | Value | Used for |
|---|---|---|
| Standard | cubic-bezier(.2, 0, 0, 1) | selection, gaps closing |
| Enter | cubic-bezier(.05, .7, .1, 1) | mail, sheet, undo bar arriving |
| Leave | cubic-bezier(.3, 0, .8, .15) | anything going away |
| Spring | cubic-bezier(.3, 1.3, .5, 1) | icon and star confirmations |

Press 90 ms (scale 0.98); hover and selection 140 ms; open mail on phone 340 ms Enter (list moves 24% left and dims to 60%), back 200 ms Leave; on desktop the pane cross-fades in 140 ms; swipe follows the finger, commits at 40%, row leaves in 200 ms, gap closes in 240 ms; undo bar rises in 240 ms and stays 6 s (10 s for send); pictures sharpen from a tiny blurred copy in 180 ms; placeholder pulse 900 ms.
Reduced motion: slides and height changes become 140 ms cross-fades; spring and pulse off.

## Colour systems
Each system is three colours with jobs, not a grey with an accent: a **field** (sidebar), a **lead** (actions, selection), a **partner** (badges, second account), plus paper for mail. All text pairs were checked at 4.5:1 or better, dots and focus rings at 3:1.

| System | Look | Field | Lead | On lead | Selected row | Partner | List | Paper | Text | Second text | Lines |
|---|---|---|---|---|---|---|---|---|---|---|---|
| Citron and Blackberry | light | #2A2040 | #CDEB3C | #1C2200 | #EAF5B4 | #DCD5F0 | #F7F6FA | #FFFFFF | #1B1530 | #5C556F | #E3E0EB |
|  | dark | #0D0A16 | #D4F03C | #1C2200 | #343C12 | #3B2F5E | #151022 | #1A142B | #F1EDFA | #B0A7C7 | #2C2444 |
| Rose and Pistachio | light | #FAD9E4 | #D42A6A | #FFFFFF | #FCE0EA | #C3E37E | #FFF8FA | #FFFFFF | #26101A | #6B535E | #F1DDE4 |
|  | dark | #2B1220 | #FF6F9F | #3A0A1E | #48182D | #C5E384 | #1A0E14 | #20121A | #FBEAF0 | #C2A6B2 | #38202C |
| Cocoa and Sky | light | #D3E9FA | #5C3620 | #FFFFFF | #D9ECFA | #8CCBF7 | #F6FAFD | #FFFFFF | #2A1C12 | #66584D | #DCE7EF |
|  | dark | #14222E | #E6B58C | #2E1A0C | #1C3346 | #8CCBF7 | #17120E | #1D1712 | #F6EDE5 | #BBAA9C | #33281F |
| Peach and Oxblood | light | #FFD9C2 | #7B1C2E | #FFFFFF | #FFE3D2 | #FFB590 | #FFF9F5 | #FFFFFF | #2B1114 | #6D5355 | #F2E0D6 |
|  | dark | #2E1218 | #FFAE8A | #3B0D10 | #4D1B24 | #F0738A | #1A0F10 | #201314 | #FBECE6 | #C4A8A4 | #3A2325 |

## Recommendation: Citron and Blackberry
- It is the only one that cannot be mistaken for another mail app or for any other app in the family: no blue, no red, a dark field even in the light look.
- The lead is a bright fill with dark text on it, so buttons stay readable in both looks without changing character; the dark look is the same design, not a second one.
- Sender designs and photos keep their own colours best next to it, because the field is deep and nearly neutral.
- Second choice: Cocoa and Sky, if a calmer, lighter sidebar is preferred.

## What the boards settle
Folders, stars, filters (All, Unread, Starred, Files), search, several accounts, attachments with previews, undo for archive, delete and send, proxy for the app or per account (SSH, SOCKS5, HTTP). Pictures load by default; tracking pictures are left out and this is said in one quiet line. There is no snooze, no unsubscribe and no "show original" switch.
