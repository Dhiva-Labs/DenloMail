//! The four colour systems, each light and dark, and the sizes of words.

use denlomail_kit::node::{El, words};
use denlomail_kit::text::Type;
use denlomail_kit::{Ink, ink};
use std::rc::Rc;

/// A colour system. Each is a field for the sidebar, a lead for what can be
/// done, a partner beside it, and paper for the mail.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Look {
    pub win: Ink,
    pub side: Ink,
    pub side_ink: Ink,
    pub side_ink2: Ink,
    pub side_sel: Ink,
    pub side_sel_ink: Ink,
    pub side_line: Ink,
    pub list: Ink,
    pub paper: Ink,
    pub field: Ink,
    pub ink: Ink,
    pub ink2: Ink,
    pub line: Ink,
    pub lead: Ink,
    pub on_lead: Ink,
    pub lead_text: Ink,
    pub lead_soft: Ink,
    pub partner: Ink,
    pub on_partner: Ink,
    pub dot: Ink,
    pub star: Ink,
    pub danger: Ink,
    pub ok: Ink,
    pub focus: Ink,
    pub dark: bool,
}

const CITRON: Look = Look {
    win: ink("#F4F3F8"),
    side: ink("#2A2040"),
    side_ink: ink("#F1EDFA"),
    side_ink2: ink("#B9AFD3"),
    side_sel: ink("#40335F"),
    side_sel_ink: ink("#FFFFFF"),
    side_line: ink("#3C3058"),
    list: ink("#F7F6FA"),
    paper: ink("#FFFFFF"),
    field: ink("#ECEAF2"),
    ink: ink("#1B1530"),
    ink2: ink("#5C556F"),
    line: ink("#E3E0EB"),
    lead: ink("#CDEB3C"),
    on_lead: ink("#1C2200"),
    lead_text: ink("#3B2C66"),
    lead_soft: ink("#EAF5B4"),
    partner: ink("#DCD5F0"),
    on_partner: ink("#2A2040"),
    dot: ink("#2A2040"),
    star: ink("#7A8F00"),
    danger: ink("#B3261E"),
    ok: ink("#2E6B1F"),
    focus: ink("#2A2040"),
    dark: false,
};

const CITRON_DARK: Look = Look {
    win: ink("#0D0A16"),
    side: ink("#0D0A16"),
    side_ink: ink("#EDE8F7"),
    side_ink2: ink("#A39ABD"),
    side_sel: ink("#2A2142"),
    side_sel_ink: ink("#FFFFFF"),
    side_line: ink("#221A36"),
    list: ink("#151022"),
    paper: ink("#1A142B"),
    field: ink("#231C38"),
    ink: ink("#F1EDFA"),
    ink2: ink("#B0A7C7"),
    line: ink("#2C2444"),
    lead: ink("#D4F03C"),
    on_lead: ink("#1C2200"),
    lead_text: ink("#D4F03C"),
    lead_soft: ink("#343C12"),
    partner: ink("#3B2F5E"),
    on_partner: ink("#EDE8F7"),
    dot: ink("#D4F03C"),
    star: ink("#D4F03C"),
    danger: ink("#FF8A80"),
    ok: ink("#A8E08A"),
    focus: ink("#D4F03C"),
    dark: true,
};

const ROSE: Look = Look {
    win: ink("#FFF8FA"),
    side: ink("#FAD9E4"),
    side_ink: ink("#4A1230"),
    side_ink2: ink("#7E3C59"),
    side_sel: ink("#FFFFFF"),
    side_sel_ink: ink("#4A1230"),
    side_line: ink("#F0C3D2"),
    list: ink("#FFF8FA"),
    paper: ink("#FFFFFF"),
    field: ink("#F8E9EE"),
    ink: ink("#26101A"),
    ink2: ink("#6B535E"),
    line: ink("#F1DDE4"),
    lead: ink("#D42A6A"),
    on_lead: ink("#FFFFFF"),
    lead_text: ink("#B81D5B"),
    lead_soft: ink("#FCE0EA"),
    partner: ink("#C3E37E"),
    on_partner: ink("#22300A"),
    dot: ink("#D42A6A"),
    star: ink("#D42A6A"),
    danger: ink("#A3201A"),
    ok: ink("#3F6B12"),
    focus: ink("#4A1230"),
    dark: false,
};

const ROSE_DARK: Look = Look {
    win: ink("#150B10"),
    side: ink("#2B1220"),
    side_ink: ink("#FBE6EE"),
    side_ink2: ink("#C99AAE"),
    side_sel: ink("#452033"),
    side_sel_ink: ink("#FFFFFF"),
    side_line: ink("#3A1A2B"),
    list: ink("#1A0E14"),
    paper: ink("#20121A"),
    field: ink("#2C1823"),
    ink: ink("#FBEAF0"),
    ink2: ink("#C2A6B2"),
    line: ink("#38202C"),
    lead: ink("#FF6F9F"),
    on_lead: ink("#3A0A1E"),
    lead_text: ink("#FF8FB3"),
    lead_soft: ink("#48182D"),
    partner: ink("#C5E384"),
    on_partner: ink("#22300A"),
    dot: ink("#FF6F9F"),
    star: ink("#FF8FB3"),
    danger: ink("#FF8A80"),
    ok: ink("#C5E384"),
    focus: ink("#FF8FB3"),
    dark: true,
};

const COCOA: Look = Look {
    win: ink("#F5FAFE"),
    side: ink("#D3E9FA"),
    side_ink: ink("#33200F"),
    side_ink2: ink("#54463A"),
    side_sel: ink("#FFFFFF"),
    side_sel_ink: ink("#33200F"),
    side_line: ink("#BBD8EE"),
    list: ink("#F6FAFD"),
    paper: ink("#FFFFFF"),
    field: ink("#E9F1F7"),
    ink: ink("#2A1C12"),
    ink2: ink("#66584D"),
    line: ink("#DCE7EF"),
    lead: ink("#5C3620"),
    on_lead: ink("#FFFFFF"),
    lead_text: ink("#6B3F22"),
    lead_soft: ink("#D9ECFA"),
    partner: ink("#8CCBF7"),
    on_partner: ink("#0A2A42"),
    dot: ink("#5C3620"),
    star: ink("#8A5A2B"),
    danger: ink("#A3201A"),
    ok: ink("#2E6B3A"),
    focus: ink("#33200F"),
    dark: false,
};

const COCOA_DARK: Look = Look {
    win: ink("#120E0B"),
    side: ink("#14222E"),
    side_ink: ink("#E6F2FB"),
    side_ink2: ink("#9DB4C6"),
    side_sel: ink("#213547"),
    side_sel_ink: ink("#FFFFFF"),
    side_line: ink("#1E3040"),
    list: ink("#17120E"),
    paper: ink("#1D1712"),
    field: ink("#2A211A"),
    ink: ink("#F6EDE5"),
    ink2: ink("#BBAA9C"),
    line: ink("#33281F"),
    lead: ink("#E6B58C"),
    on_lead: ink("#2E1A0C"),
    lead_text: ink("#EBC29F"),
    lead_soft: ink("#1C3346"),
    partner: ink("#8CCBF7"),
    on_partner: ink("#0A2A42"),
    dot: ink("#8CCBF7"),
    star: ink("#E6B58C"),
    danger: ink("#FF8A80"),
    ok: ink("#A8E0B0"),
    focus: ink("#8CCBF7"),
    dark: true,
};

const PEACH: Look = Look {
    win: ink("#FFF9F5"),
    side: ink("#FFD9C2"),
    side_ink: ink("#4A0F1A"),
    side_ink2: ink("#75403D"),
    side_sel: ink("#FFFFFF"),
    side_sel_ink: ink("#4A0F1A"),
    side_line: ink("#F5C3A6"),
    list: ink("#FFF9F5"),
    paper: ink("#FFFFFF"),
    field: ink("#FAEBE2"),
    ink: ink("#2B1114"),
    ink2: ink("#6D5355"),
    line: ink("#F2E0D6"),
    lead: ink("#7B1C2E"),
    on_lead: ink("#FFFFFF"),
    lead_text: ink("#7B1C2E"),
    lead_soft: ink("#FFE3D2"),
    partner: ink("#FFB590"),
    on_partner: ink("#3B0D10"),
    dot: ink("#7B1C2E"),
    star: ink("#7B1C2E"),
    danger: ink("#A3201A"),
    ok: ink("#3A6B2E"),
    focus: ink("#4A0F1A"),
    dark: false,
};

const PEACH_DARK: Look = Look {
    win: ink("#150B0C"),
    side: ink("#2E1218"),
    side_ink: ink("#FFE8DC"),
    side_ink2: ink("#D2A29A"),
    side_sel: ink("#4A2028"),
    side_sel_ink: ink("#FFFFFF"),
    side_line: ink("#3D1A21"),
    list: ink("#1A0F10"),
    paper: ink("#201314"),
    field: ink("#2D1B1D"),
    ink: ink("#FBECE6"),
    ink2: ink("#C4A8A4"),
    line: ink("#3A2325"),
    lead: ink("#FFAE8A"),
    on_lead: ink("#3B0D10"),
    lead_text: ink("#FFB899"),
    lead_soft: ink("#4D1B24"),
    partner: ink("#F0738A"),
    on_partner: ink("#2B0A10"),
    dot: ink("#FFAE8A"),
    star: ink("#FFAE8A"),
    danger: ink("#FF8A80"),
    ok: ink("#B5E0A0"),
    focus: ink("#FFB899"),
    dark: true,
};

const CLEAR: Look = Look {
    win: ink("#F6F8FC"),
    side: ink("#F6F8FC"),
    side_ink: ink("#1F1F1F"),
    side_ink2: ink("#50555B"),
    side_sel: ink("#D3E3FD"),
    side_sel_ink: ink("#041E49"),
    side_line: ink("#E3E8F0"),
    list: ink("#FFFFFF"),
    paper: ink("#FFFFFF"),
    field: ink("#EAF1FB"),
    ink: ink("#1F1F1F"),
    ink2: ink("#5A5F64"),
    line: ink("#E4E8EC"),
    lead: ink("#0B57D0"),
    on_lead: ink("#FFFFFF"),
    lead_text: ink("#0B57D0"),
    lead_soft: ink("#D3E3FD"),
    partner: ink("#C2E7FF"),
    on_partner: ink("#001D35"),
    dot: ink("#0B57D0"),
    star: ink("#C26401"),
    danger: ink("#B3261E"),
    ok: ink("#146C2E"),
    focus: ink("#0B57D0"),
    dark: false,
};

const CLEAR_DARK: Look = Look {
    win: ink("#111111"),
    side: ink("#1B1B1B"),
    side_ink: ink("#E3E3E3"),
    side_ink2: ink("#A9ACB0"),
    side_sel: ink("#004A77"),
    side_sel_ink: ink("#C2E7FF"),
    side_line: ink("#2B2C2E"),
    list: ink("#131314"),
    paper: ink("#1B1B1C"),
    field: ink("#282A2C"),
    ink: ink("#E3E3E3"),
    ink2: ink("#A9ACB0"),
    line: ink("#333537"),
    lead: ink("#A8C7FA"),
    on_lead: ink("#062E6F"),
    lead_text: ink("#A8C7FA"),
    lead_soft: ink("#0B3A62"),
    partner: ink("#004A77"),
    on_partner: ink("#C2E7FF"),
    dot: ink("#A8C7FA"),
    star: ink("#FDD663"),
    danger: ink("#F2B8B5"),
    ok: ink("#6DD58C"),
    focus: ink("#A8C7FA"),
    dark: true,
};

const OFFICE: Look = Look {
    win: ink("#F5F5F5"),
    side: ink("#EBEBEB"),
    side_ink: ink("#242424"),
    side_ink2: ink("#565656"),
    side_sel: ink("#FFFFFF"),
    side_sel_ink: ink("#0F548C"),
    side_line: ink("#DADADA"),
    list: ink("#FAFAFA"),
    paper: ink("#FFFFFF"),
    field: ink("#EFEFEF"),
    ink: ink("#242424"),
    ink2: ink("#5C5C5C"),
    line: ink("#E0E0E0"),
    lead: ink("#0F6CBD"),
    on_lead: ink("#FFFFFF"),
    lead_text: ink("#115EA3"),
    lead_soft: ink("#CFE4FA"),
    partner: ink("#B4D6FA"),
    on_partner: ink("#0C3B5E"),
    dot: ink("#0F6CBD"),
    star: ink("#BC4B09"),
    danger: ink("#B10E1C"),
    ok: ink("#0E700E"),
    focus: ink("#0F6CBD"),
    dark: false,
};

const OFFICE_DARK: Look = Look {
    win: ink("#141414"),
    side: ink("#0F0F0F"),
    side_ink: ink("#EDEDED"),
    side_ink2: ink("#ADADAD"),
    side_sel: ink("#2B2B2B"),
    side_sel_ink: ink("#FFFFFF"),
    side_line: ink("#242424"),
    list: ink("#1B1B1B"),
    paper: ink("#1F1F1F"),
    field: ink("#2E2E2E"),
    ink: ink("#F0F0F0"),
    ink2: ink("#B0B0B0"),
    line: ink("#363636"),
    lead: ink("#479EF5"),
    on_lead: ink("#05233D"),
    lead_text: ink("#62ABF5"),
    lead_soft: ink("#0C3F68"),
    partner: ink("#0F548C"),
    on_partner: ink("#EBF3FC"),
    dot: ink("#479EF5"),
    star: ink("#F7894A"),
    danger: ink("#F1707B"),
    ok: ink("#7BC67B"),
    focus: ink("#62ABF5"),
    dark: true,
};

const GRAPHITE: Look = Look {
    win: ink("#F2F2F2"),
    side: ink("#E6E6E6"),
    side_ink: ink("#1A1A1A"),
    side_ink2: ink("#505050"),
    side_sel: ink("#FFFFFF"),
    side_sel_ink: ink("#111111"),
    side_line: ink("#D6D6D6"),
    list: ink("#F7F7F7"),
    paper: ink("#FFFFFF"),
    field: ink("#EBEBEB"),
    ink: ink("#161616"),
    ink2: ink("#595959"),
    line: ink("#E0E0E0"),
    lead: ink("#262626"),
    on_lead: ink("#FFFFFF"),
    lead_text: ink("#262626"),
    lead_soft: ink("#DEDEDE"),
    partner: ink("#CFCFCF"),
    on_partner: ink("#1A1A1A"),
    dot: ink("#262626"),
    star: ink("#4D4D4D"),
    danger: ink("#A3201A"),
    ok: ink("#2B6B2B"),
    focus: ink("#262626"),
    dark: false,
};

const GRAPHITE_DARK: Look = Look {
    win: ink("#000000"),
    side: ink("#000000"),
    side_ink: ink("#EDEDED"),
    side_ink2: ink("#A0A0A0"),
    side_sel: ink("#242424"),
    side_sel_ink: ink("#FFFFFF"),
    side_line: ink("#1E1E1E"),
    list: ink("#0E0E0E"),
    paper: ink("#141414"),
    field: ink("#202020"),
    ink: ink("#F0F0F0"),
    ink2: ink("#A6A6A6"),
    line: ink("#2A2A2A"),
    lead: ink("#E4E4E4"),
    on_lead: ink("#141414"),
    lead_text: ink("#E4E4E4"),
    lead_soft: ink("#2C2C2C"),
    partner: ink("#3A3A3A"),
    on_partner: ink("#F2F2F2"),
    dot: ink("#F0F0F0"),
    star: ink("#D8D8D8"),
    danger: ink("#FF8A80"),
    ok: ink("#9BD89B"),
    focus: ink("#E4E4E4"),
    dark: true,
};

/// What the person can choose from, in the order it is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Scheme {
    #[default]
    Citron,
    Rose,
    Cocoa,
    Peach,
    /// White with a clear blue, as many know it from their webmail.
    Clear,
    /// Light greys with a deep blue, as many know it from work.
    Office,
    /// Black, white and what lies between.
    Graphite,
}

impl Scheme {
    pub const ALL: [Scheme; 7] =
        [Scheme::Citron, Scheme::Rose, Scheme::Cocoa, Scheme::Peach, Scheme::Clear, Scheme::Office, Scheme::Graphite];

    pub fn name(self) -> &'static str {
        match self {
            Scheme::Citron => "Citron and Blackberry",
            Scheme::Rose => "Rose and Pistachio",
            Scheme::Cocoa => "Cocoa and Sky",
            Scheme::Peach => "Peach and Oxblood",
            Scheme::Clear => "Clear White",
            Scheme::Office => "Office Blue",
            Scheme::Graphite => "Graphite",
        }
    }

    /// The word it is kept as in the settings.
    pub fn word(self) -> &'static str {
        match self {
            Scheme::Citron => "citron",
            Scheme::Rose => "rose",
            Scheme::Cocoa => "cocoa",
            Scheme::Peach => "peach",
            Scheme::Clear => "clear",
            Scheme::Office => "office",
            Scheme::Graphite => "graphite",
        }
    }

    pub fn from_word(word: &str) -> Self {
        Self::ALL.into_iter().find(|s| s.word() == word).unwrap_or_default()
    }

    pub fn look(self, dark: bool) -> Look {
        match (self, dark) {
            (Scheme::Citron, false) => CITRON,
            (Scheme::Citron, true) => CITRON_DARK,
            (Scheme::Rose, false) => ROSE,
            (Scheme::Rose, true) => ROSE_DARK,
            (Scheme::Cocoa, false) => COCOA,
            (Scheme::Cocoa, true) => COCOA_DARK,
            (Scheme::Peach, false) => PEACH,
            (Scheme::Peach, true) => PEACH_DARK,
            (Scheme::Clear, false) => CLEAR,
            (Scheme::Clear, true) => CLEAR_DARK,
            (Scheme::Office, false) => OFFICE,
            (Scheme::Office, true) => OFFICE_DARK,
            (Scheme::Graphite, false) => GRAPHITE,
            (Scheme::Graphite, true) => GRAPHITE_DARK,
        }
    }
}

/// Whether to be light or dark.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[allow(clippy::enum_variant_names)]
pub enum Light {
    /// Like the rest of the system.
    #[default]
    System,
    Light,
    Dark,
}

impl Light {
    pub const ALL: [Light; 3] = [Light::System, Light::Light, Light::Dark];

    pub fn name(self) -> &'static str {
        match self {
            Light::System => "Like the system",
            Light::Light => "Light",
            Light::Dark => "Dark",
        }
    }

    pub fn word(self) -> &'static str {
        match self {
            Light::System => "system",
            Light::Light => "light",
            Light::Dark => "dark",
        }
    }

    pub fn from_word(word: &str) -> Self {
        Self::ALL.into_iter().find(|l| l.word() == word).unwrap_or_default()
    }
}

pub const SHADOW: Ink = [20, 10, 30, 71];

/// Words with one of the sizes of the design. `ink` is separate, because the
/// same size is used in several colours.
/// The colours of labels, clear on white and on black.
pub const LABELS: [Ink; 8] = [
    [214, 69, 61, 255],
    [201, 106, 18, 255],
    [158, 126, 0, 255],
    [47, 143, 78, 255],
    [20, 139, 147, 255],
    [59, 116, 219, 255],
    [138, 87, 214, 255],
    [200, 75, 142, 255],
];

pub const LABEL_NAMES: [&str; 8] = ["Red", "Orange", "Yellow", "Green", "Teal", "Blue", "Violet", "Pink"];

pub fn label_ink(colour: u8) -> Ink {
    LABELS[usize::from(colour) % LABELS.len()]
}

pub fn say<M>(text: impl Into<Rc<str>>, size: f32, weight: f32, ink: Ink) -> El<M> {
    words(text, Type { line: (size * 1.4).round(), ..Type::new(size, weight, ink) })
}

/// The same, over up to `lines` lines (0 for any number) of this height.
pub fn tell<M>(text: impl Into<Rc<str>>, size: f32, weight: f32, ink: Ink, line: f32, lines: u16) -> El<M> {
    words(text, Type { line, lines, ..Type::new(size, weight, ink) })
}

/// A title, set a little tighter.
pub fn title<M>(text: impl Into<Rc<str>>, size: f32, ink: Ink, lines: u16) -> El<M> {
    words(text, Type { line: (size * 1.2).round(), tracking: -0.016, lines, ..Type::new(size, 650.0, ink) })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How strongly two colours stand apart, from 1 to 21.
    fn contrast(a: Ink, b: Ink) -> f64 {
        let light = |ink: Ink| {
            let part = |v: u8| {
                let v = f64::from(v) / 255.0;
                if v <= 0.040_45 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
            };
            0.2126 * part(ink[0]) + 0.7152 * part(ink[1]) + 0.0722 * part(ink[2])
        };
        let (a, b) = (light(a), light(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    #[test]
    fn everything_can_be_read_in_every_look() {
        let mut bad = Vec::new();
        for scheme in Scheme::ALL {
            for dark in [false, true] {
                let l = scheme.look(dark);
                let words = [
                    ("ink on list", l.ink, l.list),
                    ("ink on paper", l.ink, l.paper),
                    ("ink on field", l.ink, l.field),
                    ("ink on selected", l.ink, l.lead_soft),
                    ("second on list", l.ink2, l.list),
                    ("second on paper", l.ink2, l.paper),
                    ("second on field", l.ink2, l.field),
                    ("second on selected", l.ink2, l.lead_soft),
                    ("button", l.on_lead, l.lead),
                    ("link", l.lead_text, l.paper),
                    ("side", l.side_ink, l.side),
                    ("side second", l.side_ink2, l.side),
                    ("side chosen", l.side_sel_ink, l.side_sel),
                    ("partner", l.on_partner, l.partner),
                    ("danger", l.danger, l.paper),
                    ("ok", l.ok, l.paper),
                    ("message", l.paper, l.ink),
                ];
                let signs = [("dot", l.dot, l.list), ("star", l.star, l.list), ("focus", l.focus, l.list)];
                let words = words.into_iter().map(|w| (w, 4.5)).chain(signs.into_iter().map(|w| (w, 3.0)));
                for ((name, a, b), least) in words {
                    let found = contrast(a, b);
                    if found < least {
                        bad.push(format!(
                            "{} {}: {name} {found:.2}",
                            scheme.word(),
                            if dark { "dark" } else { "light" }
                        ));
                    }
                }
            }
        }
        assert!(bad.is_empty(), "{bad:#?}");
    }

    #[test]
    fn choices_are_kept_by_their_words() {
        assert!(Scheme::ALL.iter().all(|s| Scheme::from_word(s.word()) == *s));
        assert!(Light::ALL.iter().all(|l| Light::from_word(l.word()) == *l));
        assert_eq!(Scheme::from_word("unknown"), Scheme::Citron);
    }
}
