//! The sheet a mail is written on. Heights are worked out here, so that menus
//! can be put right under what opened them.

use super::letter::{self, Person};
use super::{Doc, Msg, Pop, Write, wrap};
use crate::look::{SHADOW, say, tell};
use crate::parts::{self, Choice};
use crate::present;
use crate::shared::Shared;
use lightmail_kit::node::{El, column, icon, picture, row, scroll, scroll_sideways, space, stack};
use lightmail_kit::stage::{Curve, Cx};
use lightmail_kit::text::{Side, Type, key_of};
use lightmail_kit::{Icon, Ink, icons};
use lightmail_pen::{Colour, Kind, Mark, Size};
use std::rc::Rc;

const HEADER: f32 = 54.0;
const ROW: f32 = 46.0;
const LABEL: f32 = 58.0;
const PILL: f32 = 30.0;
const BAR: f32 = 47.0;
const FOOT: f32 = 66.0;
const TRAY: f32 = 78.0;

type E = El<crate::Msg>;

/// Where everything goes on the sheet.
struct Room {
    wide: f32,
    tall: f32,
    pad: f32,
    narrow: bool,
    /// What the phone covers at the bottom, its keyboard included.
    under: f32,
}

fn width_of(cx: &mut Cx<crate::Msg>, text: &str, size: f32, weight: f32) -> f32 {
    cx.fonts.words(&text.into(), &Type::new(size, weight, [0, 0, 0, 255]), cx.scale, None, &[]).width / cx.scale
}

/// A button of the formatting bar; lit while what it does is on.
fn tool(shared: &Shared, sign: Icon, name: &str, on: bool, size: f32, then: Msg) -> E {
    let look = &shared.look;
    let out = stack()
        .middle()
        .size(size, size)
        .round(if size > 40.0 { 10.0 } else { 8.0 })
        .hover(look.field)
        .with(icon(sign, if size > 40.0 { 21.0 } else { 17.0 }, if on { look.ink } else { look.ink2 }))
        .on_click(wrap(then))
        .no_focus()
        .name(name);
    if on { out.fill(look.lead_soft) } else { out }
}

fn small_x(shared: &Shared, name: &str, then: Msg) -> E {
    let look = &shared.look;
    stack()
        .middle()
        .size(22.0, 22.0)
        .round(11.0)
        .hover(look.line)
        .with(icon(icons::X, 13.0, look.ink2).stroke(2.2))
        .on_click(wrap(then))
        .no_focus()
        .name(name)
}

fn divider(shared: &Shared) -> E {
    stack().size(13.0, 20.0).middle().with(stack().size(1.0, 20.0).fill(shared.look.line))
}

/// A card above the sheet.
fn card(shared: &Shared, width: f32) -> E {
    let look = &shared.look;
    column().w(width).round(14.0).fill(look.paper).edge(look.line).shadow(SHADOW).blocks()
}

/// A question with two answers, in the middle of what it covers.
fn question(shared: &Shared, title: &str, note: &str, no: (&str, Msg), yes: (&str, Msg)) -> E {
    let look = &shared.look;
    card(shared, 320.0)
        .round(20.0)
        .pad(20.0)
        .gap(6.0)
        .with(say(title, 16.0, 650.0, look.ink))
        .with(tell(note, 13.5, 450.0, look.ink2, 19.0, 3).wide())
        .with(
            row()
                .wide()
                .gap(8.0)
                .inset(0.0, 10.0, 0.0, 0.0)
                .justify(Side::End)
                .with(parts::button(look, None, no.0, wrap(no.1)))
                .with(parts::main_button(look, None, yes.0, wrap(yes.1))),
        )
}

fn account_dot(shared: &Shared, email: &str) -> E {
    let first = shared.accounts.first().is_none_or(|a| a.email == email);
    let ink = if first { shared.look.lead } else { shared.look.partner };
    stack().size(9.0, 9.0).round(4.5).fill(ink)
}

/// A recipient; a wrong one is in the colour of danger.
fn pill(shared: &Shared, person: &Person, account: &str, shown: &str, field: usize, index: usize) -> E {
    let look = &shared.look;
    let sign = if person.valid {
        parts::face(shared, &person.name, &person.address, account, false, 24.0)
    } else {
        stack().middle().size(24.0, 24.0).with(icon(icons::CIRCLE_ALERT, 16.0, look.danger).stroke(2.0))
    };
    let ink = if person.valid { look.ink } else { look.danger };
    let out = row()
        .h(PILL)
        .inset(3.0, 0.0, 5.0, 0.0)
        .gap(7.0)
        .round(PILL / 2.0)
        .fill(look.field)
        .with(sign)
        .with(tell(shown, 13.5, 550.0, ink, 18.0, 1))
        .with(small_x(shared, &format!("Remove {shown}"), Msg::Remove(field, index)))
        .name(person.address.as_str());
    if person.valid { out } else { out.edge(look.danger) }
}

/// The line of one address field, and how tall it is.
fn address_row(doc: &Doc, shared: &Shared, cx: &mut Cx<crate::Msg>, room: &Room, field: usize) -> (E, f32) {
    let look = &shared.look;
    let name = ["To", "Cc", "Bcc"][field];
    let extra: f32 = match field {
        0 if room.narrow => 44.0,
        0 => 66.0,
        _ => 0.0,
    };
    let free = (room.wide - 2.0 * room.pad - LABEL - 10.0 - extra).max(120.0);
    let mut lines: Vec<Vec<E>> = vec![Vec::new()];
    let mut used = 0.0;
    for (index, person) in doc.people[field].borrow().iter().enumerate() {
        let mut shown = present::called(&person.name, &person.address).to_owned();
        if room.narrow && !person.name.is_empty() {
            shown = present::first_name(&person.name).to_owned();
        }
        // A long address is cut so that its pill still fits on a line.
        let mut width = width_of(cx, &shown, 13.5, 550.0);
        while width + 68.0 > free && shown.chars().count() > 6 {
            let keep = shown.chars().count() * 3 / 4;
            shown = shown.chars().take(keep).chain(['\u{2026}']).collect();
            width = width_of(cx, &shown, 13.5, 550.0);
        }
        let width = width.ceil() + 68.0;
        if used > 0.0 && used + width > free {
            lines.push(Vec::new());
            used = 0.0;
        }
        used += width + 8.0;
        if let Some(line) = lines.last_mut() {
            line.push(pill(shared, person, &doc.letter.from, &shown, field, index));
        }
    }
    let input = &doc.inputs[field];
    let typed = width_of(cx, &input.text(), 14.5, 450.0);
    if used > 0.0 && free - used < (typed + 8.0).max(90.0) {
        lines.push(Vec::new());
    }
    let writing = parts::bare_field(
        look,
        input,
        14.5,
        450.0,
        "",
        Some(wrap(Msg::Changed(field))),
        Some(wrap(Msg::Entered(field))),
    )
    .name(name);
    if let Some(line) = lines.last_mut() {
        line.push(writing);
    }
    let count = lines.len() as f32;
    let tall = (count * PILL + (count - 1.0) * 6.0 + 16.0).max(ROW);
    let first = (tall - (count - 1.0) * (PILL + 6.0)).max(ROW);
    let pills = column()
        .width(lightmail_kit::node::Len::Fill(1.0))
        .h(tall)
        .justify(Side::Middle)
        .gap(6.0)
        .with_all(lines.into_iter().map(|line| row().wide().h(PILL).gap(8.0).with_all(line)));
    let mut out = row()
        .wide()
        .h(tall)
        .align(Side::Start)
        .gap(10.0)
        .pads(room.pad, 0.0)
        .line_top(look.line)
        .with(row().w(LABEL).h(first).with(say(name, 13.5, 500.0, look.ink2)))
        .with(pills);
    if field == 0 {
        let more = |which: usize, name: &str| {
            (!doc.cc[which - 1]).then(|| {
                row()
                    .h(28.0)
                    .pads(6.0, 0.0)
                    .round(7.0)
                    .hover(look.field)
                    .with(say(name, 13.0, 500.0, look.ink2))
                    .on_click(wrap(Msg::Show(which)))
                    .no_focus()
                    .name(name)
            })
        };
        let side = if room.narrow {
            let plus = (!doc.cc[0] || !doc.cc[1]).then(|| {
                let which = if doc.cc[0] { 2 } else { 1 };
                tool(shared, icons::PLUS, "Add Cc or Bcc", false, 44.0, Msg::Show(which))
            });
            row().h(first).justify(Side::End).maybe(plus)
        } else {
            row().h(first).gap(2.0).justify(Side::End).maybe(more(1, "Cc")).maybe(more(2, "Bcc"))
        };
        out = out.with(side.w(extra));
    }
    (out, tall)
}

fn from_row(doc: &Doc, shared: &Shared, room: &Room) -> E {
    let look = &shared.look;
    let from: &str = &doc.letter.from;
    let several = shared.accounts.len() > 1;
    let chip = row()
        .h(PILL)
        .inset(10.0, 0.0, 10.0, 0.0)
        .gap(7.0)
        .round(PILL / 2.0)
        .fill(look.field)
        .shrink()
        .with(account_dot(shared, from))
        .with(tell(from, 13.5, 550.0, look.ink, 18.0, 1).shrink());
    let chip = if several {
        chip.with(icon(icons::CHEVRON_DOWN, 14.0, look.ink).stroke(2.0))
            .on_click(wrap(Msg::Open(Pop::From)))
            .no_focus()
            .name(format!("From {from}"))
    } else {
        chip.name(format!("From {from}"))
    };
    let proxy = shared.proxy_of(from).filter(|_| !room.narrow).map(|proxy| {
        row().gap(8.0).with(icon(icons::SHIELD_CHECK, 15.0, look.ink2)).with(say(
            format!("Sent through your {} proxy", proxy.via.name()),
            13.0,
            500.0,
            look.ink2,
        ))
    });
    row()
        .wide()
        .h(ROW + 1.0)
        .gap(10.0)
        .pads(room.pad, 0.0)
        .line_top(look.line)
        .with(row().w(LABEL).with(say("From", 13.5, 500.0, look.ink2)))
        .with(chip)
        .with(space())
        .maybe(proxy)
}

fn subject_row(doc: &Doc, shared: &Shared, room: &Room) -> E {
    let look = &shared.look;
    let input =
        parts::bare_field(look, &doc.subject, 14.5, 650.0, "", Some(wrap(Msg::Subject)), Some(wrap(Msg::SubjectDone)))
            .name("Subject");
    row()
        .wide()
        .h(ROW + 1.0)
        .gap(10.0)
        .pads(room.pad, 0.0)
        .line_top(look.line)
        .with(row().w(LABEL).with(say("Subject", 13.5, 500.0, look.ink2)))
        .with(input)
}

fn kind_name(kind: Kind) -> &'static str {
    match kind {
        Kind::Title => "Title",
        Kind::Heading => "Heading",
        _ => "Text",
    }
}

fn formatting(doc: &Doc, shared: &Shared, room: &Room) -> E {
    let look = &shared.look;
    let (style, kind, colour, linked) = {
        let pen = doc.body.pen.borrow();
        (pen.style(), pen.kind(), pen.colour(), pen.link().is_some())
    };
    let size = if room.narrow { 44.0 } else { 34.0 };
    let mark = |sign, name: &str, on, what| tool(shared, sign, name, on, size, Msg::Mark(what));
    let bold = mark(icons::BOLD, "Bold", style.bold, Mark::Bold);
    let italic = mark(icons::ITALIC, "Italic", style.italic, Mark::Italic);
    let underline = mark(icons::UNDERLINE, "Underline", style.underline, Mark::Underline);
    let strike = mark(icons::STRIKETHROUGH, "Strike through", style.strike, Mark::Strike);
    let marker = mark(icons::HIGHLIGHTER, "Highlight", style.marked, Mark::Marked);
    let block = |sign, name: &str, what| tool(shared, sign, name, kind == what, size, Msg::Kind(what));
    let bullets = block(icons::LIST, "Bullets", Kind::Bullet);
    let numbers = block(icons::LIST_ORDERED, "Numbered list", Kind::Number);
    let quote = block(icons::TEXT_QUOTE, "Quote", Kind::Quote);
    let tinted = if colour == Colour::Default { look.ink } else { colour.rgb() };
    let swatch = stack()
        .middle()
        .size(size, size)
        .round(8.0)
        .hover(look.field)
        .with(stack().size(18.0, 18.0).round(9.0).fill(tinted).edge(look.line))
        .on_click(wrap(Msg::Open(Pop::Colour)))
        .no_focus()
        .name("Text colour");
    let link = tool(shared, icons::LINK, "Link", linked, size, Msg::Open(Pop::Link));
    let image = tool(shared, icons::IMAGE, "Picture in the text", false, size, Msg::Picture);
    let clip = tool(shared, icons::PAPERCLIP, "Attach files", false, size, Msg::Attach);
    let undo = tool(shared, icons::UNDO_2, "Undo", false, size, Msg::Undo);
    if room.narrow {
        let style_button = tool(shared, icons::TYPE, "Paragraph style", false, size, Msg::Open(Pop::Kind));
        let all = row().gap(3.0).pads(6.0, 4.0).with_all([
            bold,
            italic,
            underline,
            bullets,
            link,
            swatch,
            image,
            style_button,
            strike,
            marker,
            numbers,
            quote,
            undo,
        ]);
        return row()
            .wide()
            .h(size + 9.0)
            .line_top(look.line)
            .with(scroll_sideways(key_of("write tools"), look.paper, all))
            // Always there, whatever else there is to scroll to.
            .with(stack().size(1.0, 24.0).fill(look.line))
            .with(clip)
            .with(stack().w(6.0));
    }
    let dropdown = row()
        .h(34.0)
        .pads(10.0, 0.0)
        .gap(6.0)
        .round(8.0)
        .hover(look.field)
        .with(say(kind_name(kind), 13.5, 600.0, look.ink))
        .with(icon(icons::CHEVRON_DOWN, 14.0, look.ink).stroke(2.0))
        .on_click(wrap(Msg::Open(Pop::Kind)))
        .no_focus()
        .name("Paragraph style");
    row()
        .wide()
        .h(BAR)
        .gap(1.0)
        .pads(14.0, 0.0)
        .line_top(look.line)
        .line_bottom(look.line)
        .with(dropdown)
        .with(divider(shared))
        .with_all([bold, italic, underline, strike])
        .with(divider(shared))
        .with_all([swatch, marker])
        .with(divider(shared))
        .with_all([bullets, numbers, quote])
        .with(divider(shared))
        .with_all([link, image, clip])
        .with(space())
        .with(undo)
}

/// The frame, handles and sizes around the picture that is selected.
fn picture_tools(shared: &Shared, over: E, found: &lightmail_pen::Picture) -> E {
    let look = &shared.look;
    let at = |v: f32| v / shared.scale;
    let (x, y, w, h) = (at(found.rect.x), at(found.rect.y), at(found.rect.w), at(found.rect.h));
    let place = |el: E, x: f32, y: f32| el.place(Side::Start, Side::Start).offset(x, y);
    let frame = stack().size(w + 10.0, h + 10.0).round(12.0).edges(2.0, look.focus);
    let mut out = over.with(place(frame, x - 5.0, y - 5.0));
    for (dx, dy) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)] {
        let handle = stack().size(12.0, 12.0).round(6.0).fill(look.paper).edges(2.0, look.focus);
        out = out.with(place(handle, x - 10.0 + dx * (w + 8.0), y - 10.0 + dy * (h + 8.0)));
    }
    let choice = |name: &str, size: Size| {
        let on = found.size == size;
        let ink = if on { look.on_lead } else { look.paper };
        let one = row()
            .h(30.0)
            .pads(9.0, 0.0)
            .round(7.0)
            .with(say(name, 12.5, 600.0, ink))
            .on_click(wrap(Msg::PictureSize(size)))
            .no_focus()
            .name(name);
        if on { one.fill(look.lead) } else { one }
    };
    let remove = stack()
        .middle()
        .size(30.0, 30.0)
        .round(7.0)
        .with(icon(icons::TRASH_2, 15.0, look.paper))
        .on_click(wrap(Msg::PictureRemove))
        .no_focus()
        .name("Remove picture");
    let bar = row()
        .h(34.0)
        .pads(4.0, 0.0)
        .round(10.0)
        .fill(look.ink)
        .blocks()
        .with(choice("Small", Size::Small))
        .with(choice("Fit", Size::Fit))
        .with(choice("Full size", Size::Full))
        .with(remove);
    out.with(place(bar, x + 10.0, y + 10.0))
}

/// The mail below the answer, which only goes along.
fn earlier(doc: &Doc, shared: &Shared) -> Option<E> {
    let look = &shared.look;
    let (line, _, text) = doc.letter.quoted.as_deref()?;
    let forward = doc.letter.title == "Forward" || line.contains('\n');
    let what = if forward { "The forwarded mail goes along" } else { "The earlier mail goes along" };
    let show = match (doc.earlier, forward) {
        (true, _) => "Hide it",
        (false, true) => "Show the forwarded mail",
        (false, false) => "Show the earlier mail",
    };
    let shown = doc.earlier.then(|| {
        let end = text.floor_char_boundary(3000);
        let cut = if end < text.len() { "\n\u{2026}" } else { "" };
        let said = format!("{line}\n{}{cut}", &text[..end]);
        row()
            .wide()
            .gap(12.0)
            .align(Side::Start)
            .with(stack().w(2.0).tall().fill(look.line))
            .with(tell(said, 13.5, 450.0, look.ink2, 20.0, 0).wide())
    });
    let buttons = row()
        .wide()
        .gap(4.0)
        .with(parts::text_button(look, None, show, wrap(Msg::ShowEarlier)).no_focus())
        .with(space())
        .with(say(what, 12.5, 500.0, look.ink2).shrink())
        .with(small_x(shared, "Leave the earlier mail out", Msg::DropEarlier));
    Some(column().wide().gap(8.0).with(buttons).maybe(shown))
}

/// The text and what goes below it.
fn text_area(doc: &Doc, shared: &Shared, room: &Room, tall: f32) -> E {
    let look = &shared.look;
    let shown = doc.shown_pictures.clone();
    let below = earlier(doc, shared);
    // With the earlier mail open, it follows the text closely so that it is seen.
    let least = match below {
        Some(_) if doc.earlier => 60.0,
        Some(_) => (tall - 88.0).max(60.0),
        None => (tall - 40.0).max(60.0),
    };
    let writing = parts::writing(
        look,
        &doc.body,
        if room.narrow { 16.0 } else { 15.5 },
        "Write your mail",
        Some(Rc::new(move |key: &str| shown.borrow().get(key).cloned())),
        Some(wrap(Msg::Typed)),
    )
    .least_tall(least)
    .name("Mail text");
    let wide = (room.wide - 2.0 * room.pad).min(700.0);
    let mut over = stack().w(wide).with(writing);
    if let Some(found) = doc.body.pen.borrow().picture() {
        over = picture_tools(shared, over, &found);
    }
    let inside = column().wide().pads(room.pad, 20.0).gap(12.0).with(over).maybe(below);
    scroll(key_of(("write scroll", doc.serial)), look.paper, inside)
}

/// One file that goes along.
fn chip(shared: &Shared, thumb: Option<E>, name: &str, kind: &str, size: u64, remove: Msg) -> E {
    let look = &shared.look;
    let sign = stack()
        .middle()
        .size(40.0, 40.0)
        .round(8.0)
        .fill(look.field)
        .with(thumb.unwrap_or_else(|| parts::file_sign(name, kind)));
    let words = column().with(tell(name, 13.0, 600.0, look.ink, 17.0, 1).most_wide(200.0)).with(say(
        present::size(size),
        12.0,
        500.0,
        look.ink2,
    ));
    row()
        .h(54.0)
        .inset(6.0, 0.0, 8.0, 0.0)
        .gap(10.0)
        .round(12.0)
        .edge(look.line)
        .fill(look.paper)
        .with(sign)
        .with(words)
        .with(small_x(shared, &format!("Remove {name}"), remove))
}

impl Write {
    fn tray(&self, doc: &Doc, shared: &Shared, room: &Room, size: u64) -> Option<E> {
        let look = &shared.look;
        if doc.letter.files.is_empty() && doc.letter.forwarded.is_empty() {
            return None;
        }
        let mut chips: Vec<E> = Vec::new();
        for (index, path) in doc.letter.files.iter().enumerate() {
            let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
            let bytes = std::fs::metadata(path).map_or(0, |m| m.len());
            let thumb =
                self.thumbs.get(path).and_then(Clone::clone).map(|found| picture(found).size(40.0, 40.0).round(8.0));
            chips.push(chip(shared, thumb, &name, "", bytes, Msg::RemoveFile(index)));
        }
        for (name, kind, bytes) in &doc.letter.forwarded {
            chips.push(chip(shared, None, name, kind, *bytes, Msg::RemoveForwarded));
        }
        let note = format!("{} of 18 MB", present::size(size));
        let ink = if size > letter::LARGEST { look.danger } else { look.ink2 };
        let note = say(note, 12.5, 500.0, ink);
        let mut inside = row().gap(8.0).with_all(chips);
        let mut out = row().wide().h(TRAY).gap(8.0).pads(room.pad, 0.0).line_top(look.line);
        let beside = if room.narrow {
            inside = inside.with(row().pads(6.0, 0.0).with(note));
            None
        } else {
            Some(note)
        };
        out = out.with(scroll_sideways(key_of("write files"), look.paper, inside));
        Some(out.maybe(beside))
    }

    /// What lies over the sheet: a menu, a question or suggestions.
    fn popups(&self, doc: &Doc, shared: &Shared, room: &Room, top: &Tops) -> Vec<E> {
        let look = &shared.look;
        let mut out = Vec::new();
        let at = |el: E, x: f32, y: f32| el.place(Side::Start, Side::Start).offset(x, y);
        let above = |el: E, x: f32| el.place(Side::Start, Side::End).offset(x, -(room.under + 58.0));
        if let Some((field, list)) = &doc.suggest {
            let width = (room.wide - 2.0 * room.pad).min(360.0);
            let items = list.iter().enumerate().map(|(i, (name, address))| {
                let line = row()
                    .wide()
                    .h(46.0)
                    .gap(10.0)
                    .pads(10.0, 0.0)
                    .round(9.0)
                    .hover(look.field)
                    .with(parts::face(shared, name, address, &doc.letter.from, false, 28.0))
                    .with(
                        column()
                            .wide()
                            .with(tell(present::called(name, address), 13.5, 600.0, look.ink, 17.0, 1))
                            .with(tell(address.as_str(), 12.0, 500.0, look.ink2, 16.0, 1)),
                    )
                    .on_click(wrap(Msg::Take(i)))
                    .no_focus()
                    .name(address.as_str());
                if i == doc.chosen { line.fill(look.field) } else { line }
            });
            let menu = card(shared, width).pad(6.0).with_all(items);
            let x = if room.narrow { room.pad } else { room.pad + LABEL + 4.0 };
            out.push(at(menu, x, top.under[*field]));
        }
        let Some(pop) = doc.pop else { return out };
        let shade = if pop == Pop::Discard { 90 } else { 0 };
        out.push(parts::cover(shade, wrap(Msg::Shut)));
        match pop {
            Pop::From => {
                let choices = shared
                    .accounts
                    .iter()
                    .map(|a| {
                        let mut c = Choice::new(icons::MAIL, a.email.as_str(), wrap(Msg::From(a.email.clone())));
                        c.on = a.email == doc.letter.from;
                        c
                    })
                    .collect();
                let width = if room.narrow { 304.0_f32.min(room.wide - 24.0) } else { 300.0 };
                let menu = parts::menu(look, "Send from", width, choices);
                out.push(at(menu, (room.pad + LABEL).min(room.wide - width - 12.0), top.from));
            }
            Pop::Kind => {
                let kind = doc.body.pen.borrow().kind();
                let choices = [Kind::Text, Kind::Title, Kind::Heading]
                    .into_iter()
                    .map(|k| {
                        let mut c = Choice::new(icons::TYPE, kind_name(k), wrap(Msg::Kind(k)));
                        c.sign = None;
                        c.on = k == kind;
                        c
                    })
                    .collect();
                let menu = parts::menu(look, "", 180.0, choices);
                out.push(if room.narrow { above(menu, 12.0) } else { at(menu, 14.0, top.bar) });
            }
            Pop::Colour => {
                let current = doc.body.pen.borrow().colour();
                let swatches = Colour::ALL.into_iter().map(|c| {
                    let name = match c {
                        Colour::Default => "Default",
                        Colour::Red => "Red",
                        Colour::Orange => "Orange",
                        Colour::Green => "Green",
                        Colour::Blue => "Blue",
                        Colour::Purple => "Purple",
                        Colour::Grey => "Grey",
                    };
                    let ink: Ink = if c == Colour::Default { look.ink } else { c.rgb() };
                    let ring = if c == current { look.focus } else { look.paper };
                    stack()
                        .middle()
                        .size(34.0, 34.0)
                        .round(17.0)
                        .edges(2.0, ring)
                        .with(stack().size(22.0, 22.0).round(11.0).fill(ink))
                        .on_click(wrap(Msg::Colour(c)))
                        .no_focus()
                        .name(name)
                });
                let menu = card(shared, 272.0).pad(8.0).with(row().gap(3.0).with_all(swatches));
                out.push(if room.narrow { above(menu, 12.0) } else { at(menu, 250.0, top.bar) });
            }
            Pop::Link => {
                let field = parts::input(look, "Address", &doc.link, "https://", None, Some(wrap(Msg::LinkSet)));
                let buttons = row()
                    .wide()
                    .gap(8.0)
                    .justify(Side::End)
                    .with(parts::button(look, None, "Remove", wrap(Msg::LinkRemove)))
                    .with(parts::main_button(look, None, "Set link", wrap(Msg::LinkSet)));
                let menu = card(shared, 320.0).pad(12.0).gap(10.0).with(field).with(buttons);
                let x = (room.wide - 332.0).clamp(12.0, 440.0);
                out.push(if room.narrow { above(menu, 12.0) } else { at(menu, x, top.bar) });
            }
            Pop::Discard => out.push(
                question(
                    shared,
                    "Discard this mail?",
                    "What you wrote here is deleted.",
                    ("Keep", Msg::Shut),
                    ("Discard", Msg::Discard),
                )
                .place(Side::Middle, Side::Middle),
            ),
        }
        out
    }

    /// The sheet, or on a narrow window the whole screen.
    fn sheet(&self, doc: &Doc, shared: &Shared, cx: &mut Cx<crate::Msg>) -> E {
        let look = &shared.look;
        let [left, up, right, under] = cx.safe;
        let room = if shared.narrow {
            let wide = cx.size.0 - left - right;
            Room { wide, tall: cx.size.1 - up - under, pad: 20.0, narrow: true, under: 0.0 }
        } else if doc.full {
            Room { wide: cx.size.0, tall: cx.size.1, pad: 22.0, narrow: false, under: 0.0 }
        } else {
            let wide = (cx.size.0 - 48.0).min(780.0);
            Room { wide, tall: (cx.size.1 - 48.0).min(820.0), pad: 22.0, narrow: false, under: 0.0 }
        };
        let html_size = {
            let html = if doc.letter.pictures.is_empty() { String::new() } else { doc.body.pen.borrow().html() };
            letter::size_of(&doc.letter, &html)
        };

        let header = if room.narrow {
            let send =
                parts::main_button(look, Some(icons::SEND), "Send", wrap(Msg::Send)).h(44.0).round(22.0).no_focus();
            row()
                .wide()
                .h(60.0)
                .inset(6.0, 0.0, 12.0, 0.0)
                .gap(4.0)
                .with(parts::icon_button(look, icons::X, "Close", 48.0, wrap(Msg::Close)).no_focus())
                .with(tell(doc.letter.title.as_str(), 17.0, 650.0, look.ink, 22.0, 1).shrink())
                .with(space())
                .with(parts::icon_button(look, icons::TRASH_2, "Discard", 44.0, wrap(Msg::Discard)).no_focus())
                .with(send)
        } else {
            let button = |sign, name: &str, msg| parts::icon_button(look, sign, name, 36.0, wrap(msg)).no_focus();
            let full = if doc.full {
                button(icons::MINIMIZE_2, "Smaller window", Msg::Full)
            } else {
                button(icons::MAXIMIZE_2, "Fill the window", Msg::Full)
            };
            row()
                .wide()
                .h(HEADER)
                .inset(22.0, 0.0, 10.0, 0.0)
                .gap(4.0)
                .with(say(doc.letter.title.as_str(), 16.0, 650.0, look.ink))
                .with(space())
                .with(button(icons::MINUS, "Put away for now", Msg::Small(true)))
                .with(full)
                .with(button(icons::X, "Close", Msg::Close))
        };
        let head_tall = if room.narrow { 60.0 } else { HEADER };

        let trouble = (!doc.trouble.is_empty()).then(|| {
            let wide = room.wide - 2.0 * room.pad - 26.0;
            let type_ = Type { line: 19.0, ..Type::new(13.5, 550.0, look.danger) };
            let words = cx.fonts.words(&doc.trouble.as_str().into(), &type_, cx.scale, Some(wide * cx.scale), &[]);
            let tall = (words.height / cx.scale).max(19.0) + 18.0;
            let banner = row()
                .wide()
                .h(tall)
                .gap(10.0)
                .pads(room.pad, 0.0)
                .fill(look.field)
                .with(icon(icons::CIRCLE_ALERT, 16.0, look.danger).stroke(2.0))
                .with(tell(doc.trouble.as_str(), 13.5, 550.0, look.danger, 19.0, 0).wide());
            (banner, tall)
        });
        let trouble_tall = trouble.as_ref().map_or(0.0, |t| t.1);

        let mut y = head_tall + trouble_tall;
        let from = from_row(doc, shared, &room);
        y += ROW + 1.0;
        let mut top = Tops { from: y - 6.0, under: [0.0; 3], bar: 0.0 };
        let mut addresses = Vec::new();
        for field in 0..3 {
            if field == 0 || doc.cc[field - 1] {
                let (line, tall) = address_row(doc, shared, cx, &room, field);
                y += tall;
                top.under[field] = y - 4.0;
                addresses.push(line);
            }
        }
        let subject = subject_row(doc, shared, &room);
        y += ROW + 1.0;
        top.bar = y + BAR - 4.0;
        let tools = formatting(doc, shared, &room);
        let tray = self.tray(doc, shared, &room, html_size);
        let tray_tall = if tray.is_some() { TRAY } else { 0.0 };
        let fixed = y + tray_tall + if room.narrow { 53.0 } else { BAR + FOOT };
        let text_tall = (room.tall - fixed).max(80.0);
        let text = text_area(doc, shared, &room, text_tall);

        let mut sheet = column()
            .wide()
            .tall()
            .with(header)
            .maybe(trouble.map(|t| t.0))
            .with(from)
            .with_all(addresses)
            .with(subject);
        if room.narrow {
            let line = stack().wide().h(1.0).fill(look.line);
            sheet = sheet.with(line).with(text).maybe(tray).with(tools);
        } else {
            let saved =
                doc.kept_at.as_ref().map(|at| say(format!("Kept on this device at {at}"), 12.5, 500.0, look.ink2));
            let send = parts::main_button(look, Some(icons::SEND), "Send", wrap(Msg::Send))
                .h(42.0)
                .round(14.0)
                .pads(20.0, 0.0)
                .no_focus();
            let foot = row()
                .wide()
                .h(FOOT)
                .inset(22.0, 0.0, 16.0, 0.0)
                .gap(12.0)
                .line_top(look.line)
                .with(send)
                .with(say("You can undo for 10 seconds after sending.", 12.5, 500.0, look.ink2).shrink())
                .with(space())
                .maybe(saved)
                .with(parts::icon_button(look, icons::TRASH_2, "Discard", 38.0, wrap(Msg::Discard)).no_focus());
            sheet = sheet.with(tools).with(text).maybe(tray).with(foot);
        }
        let popups = self.popups(doc, shared, &room, &top);
        let body = stack().size(room.wide, room.tall).with(sheet).with_all(popups);
        if room.narrow {
            stack().wide().tall().fill(look.paper).blocks().with(body.place(Side::Start, Side::Start).offset(left, up))
        } else {
            let body = body.fill(look.paper).blocks();
            if doc.full { body } else { body.round(24.0).shadow(SHADOW).clip() }
        }
    }

    /// Everything that lies over the screen while writing.
    pub fn view(&self, shared: &Shared, cx: &mut Cx<crate::Msg>) -> E {
        let look = &shared.look;
        let mut out = stack().wide().tall();
        let mut nothing = true;
        if let Some(doc) = &self.doc {
            nothing = false;
            // Leaving a field finishes what was typed in it.
            for field in 0..3 {
                if cx.memory.focus != Some(doc.inputs[field].key) {
                    doc.commit(field);
                }
            }
            let (to, seconds) = if doc.leaving { (0.0, 0.2) } else { (1.0, 0.24) };
            let curve = if doc.leaving { Curve::Standard } else { Curve::Enter };
            let here = cx.memory.glide_from(key_of(("write", doc.serial)), 0.0, to, seconds, curve);
            if doc.small && !doc.leaving {
                let subject = doc.subject.text();
                let name = if subject.is_empty() { doc.letter.title.clone() } else { subject };
                let bar = row()
                    .size(320.0, 52.0)
                    .inset(18.0, 0.0, 8.0, 0.0)
                    .gap(4.0)
                    .round(14.0)
                    .fill(look.paper)
                    .edge(look.line)
                    .shadow(SHADOW)
                    .with(tell(name, 14.0, 650.0, look.ink, 20.0, 1).wide())
                    .with(parts::icon_button(look, icons::MAXIMIZE_2, "Go on writing", 36.0, wrap(Msg::Small(false))))
                    .with(parts::icon_button(look, icons::X, "Close", 36.0, wrap(Msg::Close)))
                    .on_click(wrap(Msg::Small(false)))
                    .name("Go on writing");
                out = out.with(bar.place(Side::End, Side::End).offset(-24.0, -24.0));
            } else {
                if !shared.narrow {
                    out = out.with(parts::cover((90.0 * here) as u8, crate::Msg::Nothing));
                }
                let sheet = self.sheet(doc, shared, cx).sheet([0; 4], here, 0.0, 0.0, (1.0 - here) * 16.0);
                out = out.with(sheet.place(Side::Middle, Side::Middle));
            }
        }
        if self.asking
            && let Some(letter) = self.offers.last()
        {
            nothing = false;
            let subject = present::called(&letter.draft.subject, "A mail you had not finished");
            out = out.with(parts::cover(90, wrap(Msg::Close))).with(
                question(
                    shared,
                    "Go on writing?",
                    subject,
                    ("Discard", Msg::Resume(false)),
                    ("Go on", Msg::Resume(true)),
                )
                .place(Side::Middle, Side::Middle),
            );
        }
        if nothing { column() } else { out }
    }
}

/// How far down things are on the sheet, for what opens below them.
struct Tops {
    from: f32,
    under: [f32; 3],
    bar: f32,
}
