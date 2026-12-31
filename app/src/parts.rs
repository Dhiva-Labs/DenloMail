//! The pieces that all screens are made of.

use crate::look::{Look, SHADOW, say};
use crate::present::{self, FileKind};
use crate::shared::{Input, Shared};
use denlomail_kit::node::{
    El, Field, FieldLook, Len, Pictures, Role, column, field, icon, picture, row, scroll, space, stack,
};
use denlomail_kit::text::{FAMILY, Side};
use denlomail_kit::{Icon, Ink, icons, ink, thin};
use std::rc::Rc;

const RED: Ink = ink("#C63D2F");
const BLUE: Ink = ink("#2D62C9");
const GREEN: Ink = ink("#1F7A45");
const GREY: Ink = ink("#6B6B76");
const WHITE: Ink = [255; 4];

/// The colours behind the letters of people without a picture: background and
/// letters, chosen to be told apart and to be readable.
const PEOPLE: [(Ink, Ink); 8] = [
    (ink("#F2C6B4"), ink("#5A2312")),
    (ink("#C5DDF2"), ink("#143A5A")),
    (ink("#CFE3B8"), ink("#29420F")),
    (ink("#E2CDF0"), ink("#43215C")),
    (ink("#F5DDA0"), ink("#4F3A05")),
    (ink("#BFE3DA"), ink("#0F4439")),
    (ink("#F3C4D6"), ink("#5E1436")),
    (ink("#D5D3E8"), ink("#2F2B5A")),
];

/// The main thing to do here.
pub fn main_button<M: Clone>(look: &Look, sign: Option<Icon>, name: &str, then: M) -> El<M> {
    let lit = denlomail_kit::node::blend(look.lead, if look.dark { WHITE } else { [0, 0, 0, 255] }, 0.07);
    row()
        .justify(Side::Middle)
        .gap(8.0)
        .h(38.0)
        .pads(16.0, 0.0)
        .round(12.0)
        .fill(look.lead)
        .hover(lit)
        .maybe(sign.map(|s| icon(s, 17.0, look.on_lead).stroke(2.0)))
        .with(say(name, 14.0, 650.0, look.on_lead))
        .on_click(then)
        .name(name)
}

/// Something else to do.
pub fn button<M: Clone>(look: &Look, sign: Option<Icon>, name: &str, then: M) -> El<M> {
    row()
        .justify(Side::Middle)
        .gap(8.0)
        .h(38.0)
        .pads(16.0, 0.0)
        .round(12.0)
        .fill(look.paper)
        .edge(look.line)
        .hover(look.field)
        .maybe(sign.map(|s| icon(s, 16.0, look.ink).stroke(2.0)))
        .with(say(name, 14.0, 650.0, look.ink))
        .on_click(then)
        .name(name)
}

/// Words that can be clicked.
pub fn text_button<M: Clone>(look: &Look, sign: Option<Icon>, name: &str, then: M) -> El<M> {
    row()
        .gap(6.0)
        .h(32.0)
        .pads(10.0, 0.0)
        .round(9.0)
        .hover(look.field)
        .maybe(sign.map(|s| icon(s, 15.0, look.lead_text).stroke(2.0)))
        .with(say(name, 13.5, 650.0, look.lead_text))
        .on_click(then)
        .name(name)
}

/// A button that is only a drawing. `name` is read out and shown when the
/// pointer rests on it.
pub fn icon_button<M: Clone>(look: &Look, sign: Icon, name: &str, size: f32, then: M) -> El<M> {
    let drawn = if size >= 44.0 { 22.0 } else { 18.0 };
    stack()
        .middle()
        .size(size, size)
        .round(if size >= 44.0 { size / 2.0 } else { 10.0 })
        .hover(look.field)
        .with(icon(sign, drawn, if size >= 44.0 { look.ink } else { look.ink2 }))
        .on_click(then)
        .name(name)
}

/// One of several choices beside each other; the chosen one is lifted.
pub fn choices<M: Clone + 'static>(look: &Look, options: &[&str], chosen: usize, then: impl Fn(usize) -> M) -> El<M> {
    let raised = if look.dark { look.side_sel } else { look.paper };
    row().fill(look.field).round(12.0).pad(3.0).gap(2.0).with_all(options.iter().enumerate().map(|(i, name)| {
        let on = i == chosen;
        let one = row()
            .justify(Side::Middle)
            .h(32.0)
            .pads(13.0, 0.0)
            .round(9.0)
            .with(say(*name, 13.0, 600.0, if on { look.ink } else { look.ink2 }))
            .on_click(then(i))
            .role(Role::Switch(on))
            .name(*name);
        if on { one.fill(raised).edge(look.line) } else { one }
    }))
}

/// On or off.
pub fn switch<M: Clone>(look: &Look, on: bool, name: &str, then: M) -> El<M> {
    let (back, knob) = if on { (look.lead, look.on_lead) } else { (look.field, look.ink2) };
    stack()
        .size(44.0, 26.0)
        .round(13.0)
        .fill(back)
        .edge(if on { look.lead } else { look.line })
        .with(
            stack()
                .size(18.0, 18.0)
                .round(9.0)
                .fill(knob)
                .place(if on { Side::End } else { Side::Start }, Side::Middle)
                .offset(if on { -4.0 } else { 4.0 }, 0.0),
        )
        .on_click(then)
        .role(Role::Switch(on))
        .name(name)
}

pub fn line<M>(look: &Look) -> El<M> {
    stack().wide().h(1.0).fill(look.line)
}

pub fn pen_look(look: &Look, size: f32, weight: f32) -> denlomail_pen::Look {
    denlomail_pen::Look {
        family: FAMILY.into(),
        size,
        line_height: 1.4,
        weight,
        ink: look.ink,
        soft: look.ink2,
        link: look.lead_text,
        marker: look.lead_soft,
        scale: 1.0,
    }
}

fn field_look(look: &Look, size: f32, weight: f32, hint: &str) -> FieldLook {
    FieldLook {
        words: pen_look(look, size, weight),
        caret: look.lead_text,
        selection: thin(look.lead, if look.dark { 90 } else { 130 }),
        hint: hint.into(),
        hint_ink: look.ink2,
        one_line: true,
    }
}

/// Just the words of a one-line field, without a box around it.
pub fn bare_field<M: Clone>(
    look: &Look,
    input: &Input,
    size: f32,
    weight: f32,
    hint: &str,
    changed: Option<M>,
    entered: Option<M>,
) -> El<M> {
    let inside =
        Field { pen: input.pen.clone(), look: field_look(look, size, weight, hint), pictures: None, changed, entered };
    field(inside).key(input.key).wide()
}

/// Several lines of writing. `pictures` finds those that are in the text.
pub fn writing<M: Clone>(
    look: &Look,
    input: &Input,
    size: f32,
    hint: &str,
    pictures: Option<Pictures>,
    changed: Option<M>,
) -> El<M> {
    let mut own = field_look(look, size, 400.0, hint);
    own.one_line = false;
    own.words.line_height = 1.6;
    field(Field { pen: input.pen.clone(), look: own, pictures, changed, entered: None }).key(input.key).wide()
}

/// A field with its name above it.
pub fn input<M: Clone>(
    look: &Look,
    name: &str,
    input: &Input,
    hint: &str,
    changed: Option<M>,
    entered: Option<M>,
) -> El<M> {
    let inside = bare_field(look, input, 14.5, 450.0, hint, changed, entered).name(name);
    column()
        .wide()
        .gap(5.0)
        .with(say(name, 12.5, 600.0, look.ink2))
        .with(row().wide().h(42.0).pads(12.0, 0.0).round(12.0).fill(look.paper).edge(look.line).with(inside))
}

/// A person as a round picture, an organisation as a rounded square, so a list
/// can be scanned by shape.
pub fn face<M>(shared: &Shared, name: &str, address: &str, account: &str, bulk: bool, size: f32) -> El<M> {
    face_of(shared, name, address, account, bulk, size, true)
}

/// Like [`face`]. Without `logo` its sender's site isn't asked for one, which
/// would tell the senders of junk that someone looks at it.
pub fn face_of<M>(
    shared: &Shared,
    name: &str,
    address: &str,
    account: &str,
    bulk: bool,
    size: f32,
    logo: bool,
) -> El<M> {
    let bulk = bulk || (present::is_organisation(address) && !shared.is_me(address));
    let radius = if bulk { (size * 0.27).round() } else { size / 2.0 };
    let (back, front) = PEOPLE[present::number_of(address, PEOPLE.len() as u32)];
    let letters = present::initials(name, address);
    let mut out = stack().middle().size(size, size).round(radius).fill(back).with(say(
        letters,
        (size * 0.36).round(),
        700.0,
        front,
    ));
    let domain = present::domain(address).to_lowercase();
    if logo && bulk && !domain.is_empty() {
        let px = size * shared.scale;
        if let Some((logo, age)) = shared.pictures.get(&format!("logo:{domain}"), account, px, px) {
            let drawn = picture(logo).size(size, size).round(radius).alpha((age / 0.18).min(1.0) as f32);
            out = out.with(stack().size(size, size).round(radius).fill(WHITE)).with(drawn);
        }
    }
    out
}

/// A picture that fades in where a quiet tile was, so nothing jumps.
pub fn tile<M>(shared: &Shared, key: &str, account: &str, width: f32, height: f32, radius: f32) -> El<M> {
    let look = &shared.look;
    let out = stack().size(width, height).round(radius).fill(look.field).middle();
    match shared.pictures.get(key, account, width * shared.scale, height * shared.scale) {
        Some((found, age)) => {
            out.with(picture(found).size(width, height).round(radius).alpha((age / 0.18).clamp(0.05, 1.0) as f32))
        }
        None if shared.pictures.is_missing(key) => out.with(icon(icons::IMAGE, 20.0, look.ink2)),
        None => out,
    }
}

/// The same on top of a card, whose upper corners it shares.
pub fn poster<M>(shared: &Shared, key: &str, account: &str, width: f32, height: f32, radius: f32) -> El<M> {
    let corners = [radius, radius, 0.0, 0.0];
    let out = stack().size(width, height).rounds(corners).fill(shared.look.field).middle();
    match shared.pictures.get(key, account, width * shared.scale, height * shared.scale) {
        Some((found, age)) => {
            let shown = picture(found).size(width, height).rounds(corners);
            out.with(shown.alpha((age / 0.18).clamp(0.05, 1.0) as f32))
        }
        None => out,
    }
}

/// The small sign that says what kind of file it is.
pub fn file_sign<M>(name: &str, kind: &str) -> El<M> {
    let (letters, sort) = present::file(name, kind);
    let back = match sort {
        FileKind::Pdf => RED,
        FileKind::Table => GREEN,
        FileKind::Text | FileKind::Picture => BLUE,
        FileKind::Other => GREY,
    };
    row().h(15.0).pads(4.0, 0.0).round(4.0).fill(back).with(say(letters, 9.0, 700.0, WHITE))
}

/// A file as a small label.
pub fn file_chip<M: Clone>(look: &Look, name: &str, kind: &str, note: &str, most: f32) -> El<M> {
    row()
        .h(28.0)
        .inset(6.0, 0.0, 9.0, 0.0)
        .gap(6.0)
        .round(8.0)
        .fill(look.paper)
        .edge(look.line)
        .most_wide(most)
        .with(file_sign(name, kind))
        .with(say(name, 12.5, 550.0, look.ink).shrink())
        .with(say(note, 12.5, 500.0, look.ink2))
}

/// A word in a thin frame, such as "Receipt".
pub fn tag<M>(look: &Look, name: &str) -> El<M> {
    row().h(19.0).pads(6.0, 0.0).round(6.0).fill(look.paper).edge(look.line).with(say(name, 11.5, 600.0, look.ink2))
}

/// The name of a label, in its colour.
pub fn label_chip<M>(look: &Look, name: &str, colour: u8, height: f32) -> El<M> {
    let ink = crate::look::label_ink(colour);
    row()
        .h(height)
        .pads(height * 0.38, 0.0)
        .round(height * 0.32)
        .gap(6.0)
        .most_wide(170.0)
        .fill(denlomail_kit::node::blend(look.paper, ink, if look.dark { 0.3 } else { 0.14 }))
        .with(stack().size(7.0, 7.0).round(3.5).fill(ink))
        .with(say(name, if height < 24.0 { 12.0 } else { 13.0 }, 600.0, look.ink).shrink())
}

/// All colours that a label can have; `chosen` is ringed.
pub fn label_colours<M: Clone>(look: &Look, chosen: u8, then: impl Fn(u8) -> M) -> El<M> {
    let dots = (0..crate::look::LABELS.len() as u8).map(|i| {
        let on = i == chosen;
        let dot = stack().size(24.0, 24.0).round(12.0).fill(crate::look::label_ink(i));
        let ring = stack().middle().size(34.0, 34.0).round(17.0).with(dot);
        let ring = if on { ring.edges(2.0, look.ink) } else { ring.hover(look.field) };
        ring.on_click(then(i)).role(Role::Switch(on)).name(crate::look::LABEL_NAMES[usize::from(i)])
    });
    dots.enumerate()
        .fold(row().wide(), |out, (i, dot)| if i == 0 { out.with(dot) } else { out.with(space()).with(dot) })
}

/// One line of a menu.
pub struct Choice<M> {
    pub sign: Option<Icon>,
    /// The colour of its sign, when that means something.
    pub ink: Option<denlomail_kit::Ink>,
    pub name: Rc<str>,
    pub note: Rc<str>,
    pub on: bool,
    pub then: M,
}

impl<M> Choice<M> {
    pub fn new(sign: Icon, name: impl Into<Rc<str>>, then: M) -> Self {
        Choice { sign: Some(sign), ink: None, name: name.into(), note: "".into(), on: false, then }
    }
}

/// A list of things to do, above everything else. Put it into a stack with
/// [`cover`] below it.
pub fn menu<M: Clone>(look: &Look, title: &str, width: f32, items: Vec<Choice<M>>) -> El<M> {
    long_menu(look, title, width, f32::INFINITY, items)
}

/// The same, scrolling when it would get taller than `most`.
pub fn long_menu<M: Clone>(look: &Look, title: &str, width: f32, most: f32, items: Vec<Choice<M>>) -> El<M> {
    let height = if width > 300.0 { 46.0 } else { 38.0 };
    let all = items.len() as f32 * height;
    let lines = items.into_iter().map(|item| {
        let base = row()
            .wide()
            .h(height)
            .gap(11.0)
            .pads(10.0, 0.0)
            .round(9.0)
            .hover(look.field)
            .maybe(item.sign.map(|s| icon(s, 17.0, item.ink.unwrap_or(look.ink2))))
            .with(say(item.name.clone(), 14.0, 550.0, look.ink).shrink())
            .with(space())
            .with(say(item.note, 12.5, 500.0, look.ink2))
            .on_click(item.then)
            .name(item.name);
        if item.on { base.with(icon(icons::CHECK, 16.0, look.lead_text).stroke(2.2)) } else { base }
    });
    let heading = (!title.is_empty()).then(|| row().pads(10.0, 0.0).h(30.0).with(say(title, 12.0, 600.0, look.ink2)));
    column().w(width).pad(6.0).round(14.0).fill(look.paper).edge(look.line).shadow(SHADOW).blocks().maybe(heading).with(
        if all > most {
            scroll(denlomail_kit::text::key_of(("menu", title)), look.paper, column().wide().with_all(lines)).h(most)
        } else {
            column().wide().with_all(lines)
        },
    )
}

/// Catches clicks beside a menu or sheet. `shade` is how dark it is.
pub fn cover<M: Clone>(shade: u8, then: M) -> El<M> {
    let base = stack().wide().tall().blocks();
    let base = if shade > 0 { base.fill([16, 10, 24, shade]) } else { base };
    base.on_click(then).no_focus().role(Role::None).pointer(denlomail_kit::node::Pointer::Arrow)
}

/// Grey shapes where words will be.
pub fn bone<M>(look: &Look, width: Len, height: f32, pulse: f32) -> El<M> {
    let fade = denlomail_kit::node::blend(look.field, look.list, pulse * 0.6);
    stack().width(width).h(height).round((height / 2.0).min(6.0)).fill(fade)
}
