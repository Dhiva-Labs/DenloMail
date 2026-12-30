use parley::{FontContext, LayoutContext};

use super::*;
use crate::doc::snap;

fn look() -> Look {
    Look {
        family: "sans-serif".into(),
        size: 15.0,
        line_height: 1.6,
        weight: 400.0,
        ink: [27, 21, 48, 255],
        soft: [92, 85, 111, 255],
        link: [59, 44, 102, 255],
        marker: [234, 245, 180, 255],
        scale: 1.0,
    }
}

struct Room {
    fonts: FontContext,
    layouts: LayoutContext<Brush>,
}

impl Room {
    fn new() -> Room {
        Room { fonts: FontContext::new(), layouts: LayoutContext::new() }
    }

    fn lay(&mut self, pen: &mut Pen, width: f32) -> f32 {
        pen.lay_out(&mut Fonts { fonts: &mut self.fonts, layouts: &mut self.layouts }, &look(), width)
    }
}

fn typed(mut pen: Pen, text: &str) -> Pen {
    for c in text.chars() {
        match c {
            '\n' => pen.enter(),
            c => pen.type_text(&c.to_string()),
        }
    }
    pen
}

fn rich(text: &str) -> Pen {
    typed(Pen::rich(), text)
}

fn kinds(pen: &Pen) -> Vec<Kind> {
    pen.blocks.iter().map(|b| b.body.kind).collect()
}

fn check(pen: &Pen) {
    assert!(!pen.blocks.is_empty());
    for b in &pen.blocks {
        let body = &b.body;
        assert_eq!(body.is_picture(), body.kind == Kind::Picture);
        assert!(!body.text.contains('\n'));
        assert_eq!(body.runs.iter().map(|r| r.len).sum::<usize>(), body.text.len());
        for (range, _) in body.spans() {
            assert!(range.start < range.end);
            assert!(body.text.is_char_boundary(range.start) && body.text.is_char_boundary(range.end));
        }
    }
    for pos in [pen.anchor, pen.head] {
        let body = &pen.blocks[pos.block].body;
        assert!(pos.at <= body.len(), "cursor past the end");
        assert!(body.is_picture() || body.text.is_char_boundary(pos.at), "cursor inside a letter");
    }
}

#[test]
fn a_field_stays_one_line() {
    let mut pen = typed(Pen::line("one"), "\ntwo");
    pen.paste(&Clip { text: "\r\nthree\r\n".into(), html: Some("<b>no</b>".into()) });
    assert_eq!(pen.text(), "onetwo three");
    assert_eq!(pen.blocks.len(), 1);
    pen.toggle(Mark::Bold);
    assert_eq!(pen.style(), Style::default());
    pen.set_text("a\nb");
    assert_eq!(pen.text(), "a b");
    assert!(!pen.can_undo());
}

#[test]
fn a_secret_never_copies_out() {
    let mut room = Room::new();
    let mut pen = typed(Pen::secret(""), "pa ss😀");
    pen.select_all();
    assert_eq!(pen.selected(), None);
    assert_eq!(pen.copy(), None);
    assert_eq!(pen.cut(), None);
    assert_eq!(pen.text(), "pa ss😀");
    room.lay(&mut pen, 300.0);
    assert!(!pen.selection_rects().is_empty());
    pen.step(Move::End, false);
    pen.backspace(false);
    assert_eq!(pen.text(), "pa ss");
    room.lay(&mut pen, 300.0);
    pen.press(0.0, 5.0, 2, false);
    assert_eq!((pen.anchor.at, pen.head.at), (0, 5));
}

#[test]
fn movement_and_deleting_go_by_cluster_and_word() {
    let mut pen = Pen::line("a e\u{301}👩‍👩‍👧 words here");
    pen.step(Move::Start, false);
    pen.step(Move::Right, false);
    pen.step(Move::Right, false);
    pen.step(Move::Right, false);
    assert_eq!(pen.head.at, "a e\u{301}".len());
    pen.delete(false);
    assert_eq!(pen.text(), "a e\u{301} words here");
    pen.step(Move::WordRight, false);
    assert_eq!(&pen.text()[pen.head.at..], " here");
    pen.backspace(true);
    assert_eq!(pen.text(), "a e\u{301}  here");
    pen.delete(true);
    assert_eq!(pen.text(), "a e\u{301} ");
    check(&pen);
}

#[test]
fn a_combining_mark_never_splits_under_the_cursor() {
    let mut pen = Pen::line("\u{301}x");
    pen.step(Move::Start, false);
    pen.type_text("e");
    assert_eq!(pen.head.at, "e\u{301}".len());
}

#[test]
fn composing_is_shown_but_not_written() {
    let mut room = Room::new();
    let mut pen = Pen::line("ab");
    room.lay(&mut pen, 300.0);
    let before = pen.caret().x;
    pen.compose("ni", Some((2, 2)));
    room.lay(&mut pen, 300.0);
    assert!(pen.caret().x > before);
    assert!(!pen.scene().composing.is_empty());
    assert_eq!(pen.text(), "ab");
    pen.type_text("你");
    assert_eq!(pen.text(), "ab你");
    room.lay(&mut pen, 300.0);
    assert!(pen.scene().composing.is_empty());
}

#[test]
fn enter_splits_and_ends_lists() {
    let pen = rich("- one\ntwo\n\nafter");
    assert_eq!(kinds(&pen), [Kind::Bullet, Kind::Bullet, Kind::Text]);
    assert_eq!(pen.text(), "- one\n- two\nafter");
    let pen = rich("1. a\nb\nc");
    assert_eq!(pen.text(), "1. a\n2. b\n3. c");
}

#[test]
fn an_automatic_list_can_be_undone() {
    let mut pen = rich("* ");
    assert_eq!(pen.kind(), Kind::Bullet);
    pen.undo();
    assert_eq!((pen.kind(), pen.text().as_str()), (Kind::Text, "* "));
}

#[test]
fn backspace_turns_to_text_then_joins() {
    let mut pen = rich("x\n- y");
    pen.step(Move::LineStart, false);
    pen.backspace(false);
    assert_eq!(kinds(&pen), [Kind::Text, Kind::Text]);
    pen.backspace(false);
    assert_eq!((pen.text().as_str(), pen.head), ("xy", Pos { block: 0, at: 1 }));
}

#[test]
fn a_title_is_followed_by_text() {
    let mut pen = Pen::rich();
    pen.set_kind(Kind::Title);
    let pen = typed(pen, "Plan\nbody");
    assert_eq!(kinds(&pen), [Kind::Title, Kind::Text]);
}

#[test]
fn links_appear_and_do_not_grow() {
    let mut pen = rich("see www.example.com. then");
    assert_eq!(pen.text(), "see www.example.com. then");
    pen.step(Move::Start, false);
    for _ in 0..6 {
        pen.step(Move::Right, false);
    }
    assert_eq!(pen.link().as_deref(), Some("https://www.example.com"));
    pen.set_link(Some("example.com/b"));
    assert_eq!(pen.selected().as_deref(), Some("www.example.com"));
    assert_eq!(pen.link().as_deref(), Some("https://example.com/b"));
    pen.step(Move::Right, false);
    pen.type_text("x");
    assert_eq!(pen.link(), None);
    pen.set_link(Some("javascript:alert(1)"));
    assert_eq!(pen.link(), None);
    let pen = rich("go https://example.com/a\n");
    assert!(pen.html().contains("<a href=\"https://example.com/a\">https://example.com/a</a></p>"));
}

#[test]
fn marks_continue_and_typing_over_keeps_the_start() {
    let mut pen = rich("ab");
    pen.toggle(Mark::Bold);
    pen.type_text("cd");
    pen.toggle(Mark::Bold);
    pen.type_text("ef");
    assert!(pen.html().contains("ab<b>cd</b>ef"));
    pen.step(Move::Start, false);
    for _ in 0..3 {
        pen.step(Move::Right, false);
    }
    assert!(pen.style().bold);
    for _ in 0..2 {
        pen.step(Move::Right, true);
    }
    assert!(!pen.style().bold);
    pen.type_text("Z");
    assert!(pen.html().contains("ab<b>cZ</b>f"), "{}", pen.html());
}

#[test]
fn actions_reach_over_blocks_and_pictures() {
    let mut pen = rich("one\n");
    pen.insert_picture("cabin.jpg", 800, 600);
    let mut pen = typed(pen, "two");
    assert_eq!(kinds(&pen), [Kind::Text, Kind::Picture, Kind::Text]);
    pen.select_all();
    pen.toggle(Mark::Italic);
    pen.set_colour(Colour::Blue);
    pen.set_kind(Kind::Quote);
    assert_eq!(kinds(&pen), [Kind::Quote, Kind::Picture, Kind::Quote]);
    assert_eq!(pen.text(), "> one\n[cabin.jpg]\n> two");
    let clip = pen.cut().unwrap();
    assert!(pen.is_empty() || pen.text().is_empty());
    pen.paste(&clip);
    assert_eq!(pen.text(), "> one\n[cabin.jpg]\n> two");
    pen.undo();
    pen.undo();
    assert_eq!(pen.text(), "> one\n[cabin.jpg]\n> two");
    check(&pen);
}

#[test]
fn pictures_are_selected_sized_and_removed() {
    let mut room = Room::new();
    let mut pen = rich("above\n");
    pen.insert_picture("a.png", 1000, 500);
    room.lay(&mut pen, 700.0);
    let r = pen.scene().pictures[0].rect;
    assert_eq!((r.w, r.h), (560.0, 280.0));
    pen.press(r.x + 10.0, r.y + 10.0, 1, false);
    assert_eq!(pen.picture().unwrap().size, Size::Fit);
    pen.size_picture(Size::Small);
    room.lay(&mut pen, 700.0);
    assert_eq!(pen.picture().unwrap().rect.w, 240.0);
    pen.backspace(false);
    assert_eq!(kinds(&pen), [Kind::Text, Kind::Text]);
    pen.undo();
    assert_eq!(pen.picture().unwrap().size, Size::Small);
    // Backspace below a picture takes it in two steps.
    pen.step(Move::End, false);
    pen.backspace(false);
    assert!(pen.picture().is_some());
    pen.backspace(false);
    assert!(pen.blocks.iter().all(|b| !b.body.is_picture()));
}

#[test]
fn up_and_down_remember_the_column() {
    let mut room = Room::new();
    let mut pen = rich("a much longer first line than the third one is\nx\nanother long line here");
    room.lay(&mut pen, 600.0);
    let column = pen.caret().x;
    pen.step(Move::Up, false);
    assert_eq!(pen.head, Pos { block: 1, at: 1 });
    pen.step(Move::Up, false);
    assert!((pen.caret().x - column).abs() < 10.0);
    pen.step(Move::Down, false);
    pen.step(Move::Down, false);
    assert!((pen.caret().x - column).abs() < 1.0);
    pen.step(Move::PageUp(1000.0), false);
    assert_eq!(pen.head.block, 0);
}

#[test]
fn wrapped_lines_have_their_own_ends() {
    let mut room = Room::new();
    let mut pen = Pen::plain(&"word ".repeat(60));
    room.lay(&mut pen, 200.0);
    pen.step(Move::Start, false);
    pen.step(Move::LineEnd, false);
    let first = pen.caret();
    assert!(pen.head.at > 0 && pen.head.at < 300);
    assert_eq!(first.y, 0.0);
    pen.step(Move::LineStart, false);
    assert_eq!(pen.head.at, 0);
    pen.step(Move::Down, false);
    assert!(pen.caret().y > 0.0);
}

#[test]
fn presses_take_places_words_and_paragraphs() {
    let mut room = Room::new();
    let mut pen = rich("alpha beta\ngamma delta");
    room.lay(&mut pen, 600.0);
    pen.press(2.0, 5.0, 2, false);
    assert_eq!(pen.selected().as_deref(), Some("alpha"));
    pen.drag(590.0, 200.0);
    assert_eq!(pen.selected().as_deref(), Some("alpha beta\ngamma delta"));
    pen.press(2.0, 5.0, 3, false);
    assert_eq!(pen.selected().as_deref(), Some("alpha beta"));
    pen.press(590.0, 5.0, 1, false);
    assert_eq!(pen.head, Pos { block: 0, at: 10 });
    assert!(pen.scene().caret.is_some());
}

#[test]
fn right_to_left_moves_the_way_it_looks() {
    let mut room = Room::new();
    let mut pen = Pen::plain("שלום");
    room.lay(&mut pen, 300.0);
    pen.step(Move::Right, false);
    assert_eq!(pen.head.at, "שלו".len());
}

#[test]
fn undo_goes_by_word() {
    let mut pen = rich("one two");
    pen.undo();
    assert_eq!(pen.text(), "one ");
    pen.undo();
    assert_eq!(pen.text(), "");
    pen.redo();
    pen.redo();
    assert_eq!(pen.text(), "one two");
}

#[test]
fn html_comes_back_as_it_was() {
    let mut pen = Pen::rich();
    pen.set_kind(Kind::Title);
    let mut pen = typed(pen, "Cabin  weekend\n\n  spaced <&> \"out\"  \n");
    for (mark, word) in [(Mark::Bold, "bold "), (Mark::Italic, "it"), (Mark::Underline, "un"), (Mark::Marked, "ma")] {
        pen.toggle(mark);
        pen.type_text(word);
        pen.toggle(mark);
    }
    pen.toggle(Mark::Strike);
    pen.set_colour(Colour::Red);
    pen.type_text("red");
    pen.set_colour(Colour::Default);
    pen.toggle(Mark::Strike);
    pen.enter();
    let mut pen = typed(pen, "- a\nsee https://example.com/x?a=1&b=2 \n\n1. n\n\nq");
    pen.set_kind(Kind::Quote);
    pen.enter();
    pen.set_kind(Kind::Heading);
    pen.type_text("Head");
    pen.enter();
    pen.insert_picture("p&1", 1200, 800);
    let back = Pen::from_html(&pen.html());
    let bodies: Vec<&Body> = pen.bodies().collect();
    assert_eq!(back.bodies().collect::<Vec<_>>(), bodies);
}

#[test]
fn foreign_html_becomes_sensible_text() {
    let pen = Pen::from_html(
        "<html><head><title>no</title><style>p{}</style></head><body><script>var a='<p>';</script>\
         <table><tr><td>left</td><td>right</td></tr></table><div>  two\n  words <custom>here</custom></div>\
         <div style='display:none'>hidden</div><img src='http://example.com/t.png' alt='logo'><pre>a\n  b</pre>\
         <a href='javascript:x()'>bad</a>",
    );
    assert_eq!(pen.text(), "left right\ntwo words here\n[logo]\na\n  b\nbad");
}

#[test]
fn hostile_html_does_not_hurt() {
    for piece in ["<div>", "<b>x", "</p>", "<li>y", "<img src=cid:", "<", "&#0;", "<br>"] {
        let pen = Pen::from_html(&piece.repeat(100_000));
        check(&pen);
        assert!(pen.blocks.len() <= 5_000);
    }
}

#[test]
fn huge_input_is_cut_and_quick() {
    let start = std::time::Instant::now();
    for piece in ["<b>x</b>y", "&nbsp;x ", "http://a.example ", "word "] {
        check(&Pen::from_html(&piece.repeat(200_000)));
    }
    let mut pen = Pen::rich();
    pen.paste(&Clip { text: "http://a.example ".repeat(100_000), html: None });
    pen.paste(&Clip { text: "\n".repeat(2_000_000), html: None });
    assert!(pen.blocks.len() <= 10_001);
    check(&pen);
    assert!(start.elapsed() < std::time::Duration::from_secs(20), "{:?}", start.elapsed());
}

#[test]
fn a_keyboard_report_keeps_the_chosen_mark() {
    let mut pen = rich("ab");
    pen.toggle(Mark::Bold);
    pen.replace_paragraph("ab", 2, 2, None);
    pen.replace_paragraph("abc", 3, 3, None);
    assert!(pen.html().contains("ab<b>c</b>"));
}

#[test]
fn a_phone_keyboard_edits_the_paragraph() {
    let mut pen = rich("x\nhello world");
    pen.step(Move::LineStart, false);
    for _ in 0..5 {
        pen.step(Move::Right, true);
    }
    pen.toggle(Mark::Bold);
    pen.step(Move::End, false);
    assert_eq!(pen.paragraph(), ("hello world".into(), 11, 11));
    pen.replace_paragraph("hello brave world", 12, 12, Some((6, 11)));
    assert!(pen.html().contains("<b>hello</b> brave world"));
    pen.replace_paragraph("hello brave world\n", 18, 18, None);
    assert_eq!((pen.blocks.len(), pen.head), (3, Pos { block: 2, at: 0 }));
    pen.replace_paragraph("-", 1, 1, None);
    pen.replace_paragraph("- ", 2, 2, None);
    assert_eq!(pen.kind(), Kind::Bullet);
    let mut pen = Pen::line("aa😀");
    pen.replace_paragraph("aaa😀", 3, 3, None);
    assert_eq!((pen.text().as_str(), pen.head.at), ("aaa😀", 3));
    check(&pen);
}

/// A small generator, so a failing run can be repeated.
struct Dice(u64);

impl Dice {
    fn roll(&mut self, sides: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % sides as u64) as usize
    }
}

const PIECES: &[&str] = &[
    "a",
    "word",
    " ",
    " ",
    "-",
    "1.",
    "é",
    "\u{301}",
    "😀",
    "👩‍👩‍👧",
    "🇸🇪",
    "\u{200d}",
    "שלום",
    "عربى",
    "\n",
    "\t",
    "https://example.com ",
    "<&>",
    "\u{a0}",
];

fn act(pen: &mut Pen, dice: &mut Dice, room: &mut Room) {
    let piece = PIECES[dice.roll(PIECES.len())];
    let flag = dice.roll(2) == 0;
    let (x, y) = (dice.roll(500) as f32 - 20.0, dice.roll(600) as f32 - 20.0);
    match dice.roll(30) {
        0..=6 => pen.type_text(piece),
        7 => pen.enter(),
        8 => pen.backspace(flag),
        9 => pen.delete(flag),
        10 | 11 => {
            let moves = [Move::Left, Move::Right, Move::WordLeft, Move::WordRight, Move::Up, Move::Down];
            pen.step(moves[dice.roll(6)], flag);
        }
        12 => {
            let moves =
                [Move::LineStart, Move::LineEnd, Move::Start, Move::End, Move::PageUp(80.0), Move::PageDown(80.0)];
            pen.step(moves[dice.roll(6)], flag);
        }
        13 => pen.press(x, y, 1 + dice.roll(3) as u32, flag),
        14 => pen.drag(x, y),
        15 => pen.toggle([Mark::Bold, Mark::Italic, Mark::Underline, Mark::Strike, Mark::Marked][dice.roll(5)]),
        16 => pen.set_colour(Colour::ALL[dice.roll(7)]),
        17 => pen
            .set_kind([Kind::Text, Kind::Title, Kind::Heading, Kind::Bullet, Kind::Number, Kind::Quote][dice.roll(6)]),
        18 => pen.set_link(flag.then_some("example.com")),
        19 => pen.insert_picture("k", 1 + dice.roll(900) as u32, 1 + dice.roll(900) as u32),
        20 => pen.size_picture([Size::Small, Size::Fit, Size::Full][dice.roll(3)]),
        21 => pen.remove_picture(),
        22 => {
            let clip = if flag { pen.cut() } else { pen.copy() };
            if let Some(mut clip) = clip {
                if dice.roll(3) == 0 {
                    clip.html = None;
                }
                pen.paste(&clip);
            }
        }
        23 => pen.compose(piece, Some((dice.roll(8), dice.roll(8)))),
        24 => {
            let (mut text, _, _) = pen.paragraph();
            let at = snap(&text, dice.roll(text.len() + 1));
            if flag {
                text.insert_str(at, piece);
            } else {
                text.truncate(at);
            }
            let units = text[..snap(&text, at)].encode_utf16().count();
            pen.replace_paragraph(&text, units, units + dice.roll(3), flag.then_some((0, units)));
        }
        25 => pen.select_all(),
        26 => pen.undo(),
        27 => pen.redo(),
        _ => {
            room.lay(pen, [60.0, 200.0, 480.0][dice.roll(3)]);
        }
    }
}

#[test]
fn random_actions_keep_it_whole() {
    let mut room = Room::new();
    for seed in 1..=60u64 {
        let mut dice = Dice(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15));
        let start = "Some text\nשלום abc\n\n😀";
        let mut pen = match seed % 4 {
            0 => Pen::line(start),
            1 => Pen::secret(start),
            2 => Pen::plain(start),
            _ => Pen::from_html(&format!("<p>{start}</p><ul><li><br></ul><img src=cid:k><h1>T</h1>")),
        };
        let first: Vec<Body> = pen.bodies().cloned().collect();
        for step in 0..600 {
            act(&mut pen, &mut dice, &mut room);
            check(&pen);
            if step % 7 == 0 {
                room.lay(&mut pen, 300.0);
                let _ = (pen.scene(), pen.caret(), pen.selection_rects(), pen.picture(), pen.style(), pen.link());
            }
        }
        let _ = Pen::from_html(&pen.html());
        while pen.can_undo() {
            pen.undo();
            check(&pen);
        }
        assert_eq!(pen.bodies().cloned().collect::<Vec<_>>(), first, "seed {seed}");
    }
}

#[test]
fn typing_in_a_long_mail_is_quick() {
    let mut room = Room::new();
    let mut pen = Pen::rich();
    let text = "A paragraph of an ordinary letter, long enough to wrap once or twice in the window.\n".repeat(2000);
    pen.paste(&Clip { text, html: None });
    pen.step(Move::Start, false);
    room.lay(&mut pen, 500.0);
    let start = std::time::Instant::now();
    for _ in 0..100 {
        pen.type_text("a");
        room.lay(&mut pen, 500.0);
        let _ = (pen.visible(0.0, 800.0), pen.caret());
    }
    let each = start.elapsed() / 100;
    println!("per key: {each:?}");
    // Unoptimised builds are many times slower.
    let most = if cfg!(debug_assertions) { 40 } else { 2 };
    assert!(each < std::time::Duration::from_millis(most), "{each:?}");
}
