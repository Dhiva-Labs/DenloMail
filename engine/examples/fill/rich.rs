//! The mail that shows what the window can do.

use crate::{account, art, now};
use base64_lines::encode;
use denlomail_core::parse::parse;
use denlomail_core::pictures::Pictures;
use denlomail_core::store::{Flags, Incoming, Store};
use std::path::Path;

/// Only what MIME needs, so the example asks for no more crates.
mod base64_lines {
    pub fn encode(data: &[u8]) -> String {
        const SET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut out = String::with_capacity(data.len() * 4 / 3 + data.len() / 40 + 8);
        for (i, chunk) in data.chunks(3).enumerate() {
            let mut group = [0; 3];
            group[..chunk.len()].copy_from_slice(chunk);
            let number = u32::from_be_bytes([0, group[0], group[1], group[2]]);
            for place in 0..4 {
                let used = place <= chunk.len();
                out.push(if used { SET[(number >> (18 - 6 * place) & 63) as usize] as char } else { '=' });
            }
            if i % 19 == 18 {
                out.push_str("\r\n");
            }
        }
        out
    }
}

const ALEX: &str = "alex@example.com";
const STUDIO: &str = "alex@studio.example";
const MINUTE: i64 = 60;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;

struct File {
    name: String,
    kind: &'static str,
    content: Vec<u8>,
    cid: Option<&'static str>,
}

fn attach(name: &str, kind: &'static str, content: Vec<u8>) -> File {
    File { name: name.into(), kind, content, cid: None }
}

fn inline(cid: &'static str, content: Vec<u8>) -> File {
    File { name: format!("{cid}.jpg"), kind: "image/jpeg", content, cid: Some(cid) }
}

#[derive(Default)]
struct Mail {
    account: &'static str,
    folder: &'static str,
    from: (&'static str, &'static str),
    to: &'static str,
    subject: &'static str,
    text: String,
    html: Option<String>,
    files: Vec<File>,
    id: &'static str,
    references: &'static [&'static str],
    /// How long ago it came.
    age: i64,
    unread: bool,
    starred: bool,
    /// Sent to a list.
    list: bool,
}

impl Mail {
    fn raw(&self) -> Vec<u8> {
        let (name, address) = self.from;
        let to = match self.to {
            "" => format!("Alex Morgan <{}>", self.account),
            to => to.into(),
        };
        let mut out = format!(
            "From: {name} <{address}>\r\nTo: {to}\r\nSubject: {}\r\nMessage-ID: <{}@example.com>\r\nMIME-Version: 1.0\r\n",
            self.subject, self.id
        );
        if let Some(last) = self.references.last() {
            let all: Vec<String> = self.references.iter().map(|r| format!("<{r}@example.com>")).collect();
            out += &format!("In-Reply-To: <{last}@example.com>\r\nReferences: {}\r\n", all.join(" "));
        }
        if self.list {
            out += &format!("List-Unsubscribe: <mailto:leave@{}>\r\n", address.split('@').next_back().unwrap_or(""));
        }
        let body = match &self.html {
            Some(html) => format!("Content-Type: text/html; charset=utf-8\r\n\r\n{html}\r\n"),
            None => format!("Content-Type: text/plain; charset=utf-8\r\n\r\n{}\r\n", self.text.replace('\n', "\r\n")),
        };
        if self.files.is_empty() {
            return (out + &body).into_bytes();
        }
        out += &format!("Content-Type: multipart/mixed; boundary=part\r\n\r\n--part\r\n{body}");
        for file in &self.files {
            let disposition = match file.cid {
                Some(cid) => format!("Content-ID: <{cid}>\r\nContent-Disposition: inline; filename=\"{}\"", file.name),
                None => format!("Content-Disposition: attachment; filename=\"{}\"", file.name),
            };
            out += &format!(
                "--part\r\nContent-Type: {}\r\nContent-Transfer-Encoding: base64\r\n{disposition}\r\n\r\n{}\r\n",
                file.kind,
                encode(&file.content)
            );
        }
        (out + "--part--\r\n").into_bytes()
    }
}

/// A one-page document that every viewer opens.
fn pdf(title: &str, lines: &[&str]) -> Vec<u8> {
    let mut page = format!("BT /F1 22 Tf 60 760 Td ({title}) Tj /F1 12 Tf 0 -20 Td ");
    for line in lines {
        page += &format!("0 -20 Td ({line}) Tj ");
    }
    page += "ET";
    let objects = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_owned(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_owned(),
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Contents 4 0 R /Resources << /Font << /F1 5 0 R >> >> >>"
            .to_owned(),
        format!("<< /Length {} >>\nstream\n{page}\nendstream", page.len()),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_owned(),
    ];
    let mut out = "%PDF-1.4\n".to_owned();
    let mut places = Vec::new();
    for (i, object) in objects.iter().enumerate() {
        places.push(out.len());
        out += &format!("{} 0 obj\n{object}\nendobj\n", i + 1);
    }
    let table = out.len();
    out += &format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1);
    for place in places {
        out += &format!("{place:010} 00000 n \n");
    }
    out += &format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{table}\n%%EOF\n", objects.len() + 1);
    out.into_bytes()
}

/// The frame of a designed mail: a card on a tinted page, built the way real
/// senders build them, with tables and styles in the elements.
fn designed(page: &str, card: &str, brand: &str, ink: &str, preheader: &str, body: &str) -> String {
    format!(
        r#"<!DOCTYPE html><html><head><meta charset="utf-8"><style>body{{margin:0}}a{{color:{ink}}}</style></head>
<body style="margin:0;background:{page}">
<div style="display:none;max-height:0;overflow:hidden">{preheader}&#8199;&#847;&zwnj;&nbsp;&#8199;&#847;&zwnj;&nbsp;</div>
<table role="presentation" width="100%" cellpadding="0" cellspacing="0" style="background:{page}"><tr><td align="center" style="padding:20px 8px">
<table role="presentation" width="600" cellpadding="0" cellspacing="0" style="width:600px;max-width:100%;background:{card};border-radius:8px;font-family:Arial,Helvetica,sans-serif;color:#26261f">
<tr><td style="padding:18px 28px;font-family:Georgia,serif;font-size:22px;font-weight:bold;color:{ink}">{brand}</td></tr>
{body}
<tr><td style="padding:20px 28px;border-top:1px solid #e4e0d3;font-size:12px;color:#77756a">You get this mail because you have an account with us. <a href="https://example.com/settings">Mail settings</a></td></tr>
</table></td></tr></table></body></html>"#
    )
}

fn hero(cid: &str, alt: &str) -> String {
    format!(
        r#"<tr><td><img src="cid:{cid}" width="600" height="236" alt="{alt}" style="display:block;width:100%;height:auto"></td></tr>"#
    )
}

fn words(html: &str) -> String {
    format!(r#"<tr><td style="padding:22px 28px 6px;font-size:15px;line-height:1.55">{html}</td></tr>"#)
}

fn button(label: &str, colour: &str) -> String {
    format!(
        r#"<tr><td style="padding:12px 28px 24px"><table role="presentation" cellpadding="0" cellspacing="0"><tr><td style="background:{colour};border-radius:24px;padding:13px 26px"><a href="https://example.com/open" style="color:#ffffff;text-decoration:none;font-weight:bold;font-size:14px">{label}</a></td></tr></table></td></tr>"#
    )
}

fn rows(items: &[(&str, &str)], total: (&str, &str)) -> String {
    let line = |(a, b): &(&str, &str), weight: &str| {
        format!(
            r#"<tr><td style="padding:9px 0;border-bottom:1px solid #e4e0d3;font-size:14px;{weight}">{a}</td><td align="right" style="padding:9px 0;border-bottom:1px solid #e4e0d3;font-size:14px;{weight}">{b}</td></tr>"#
        )
    };
    let all: String = items.iter().map(|i| line(i, "")).collect();
    format!(
        r#"<tr><td style="padding:6px 28px 18px"><table role="presentation" width="100%" cellpadding="0" cellspacing="0">{all}{}</table></td></tr>"#,
        line(&total, "font-weight:bold")
    )
}

fn schema(kind: &str) -> String {
    format!(r#"<script type="application/ld+json">{{"@context":"http://schema.org","@type":"{kind}"}}</script>"#)
}

fn juniper() -> Mail {
    let body = hero("table@juniper", "A bowl, a vase and a cup on a table")
        + &words(
            "<h1 style=\"font-family:Georgia,serif;font-size:28px;margin:0 0 12px\">It&rsquo;s on its way, Alex.</h1><p>Three pieces left our workshop this morning, wrapped in paper and packed by hand. They should reach you on <b>Monday 4 January</b>.</p>",
        )
        + &button("Track your parcel", "#1f4536")
        + &words("<h2 style=\"font-family:Georgia,serif;font-size:19px;margin:0\">In this parcel</h2>")
        + &rows(
            &[
                ("Serving bowl, clay red, 24 cm", "$38.00"),
                ("Stem vase, sea green", "$27.00"),
                ("Morning cup, chalk", "$18.00"),
            ],
            ("Total", "$83.00"),
        )
        + &schema("ParcelDelivery");
    Mail {
        account: ALEX,
        folder: "INBOX",
        from: ("Juniper Table", "orders@junipertable.example"),
        subject: "Your order is on its way",
        html: Some(designed(
            "#e9e4d6",
            "#fffdf7",
            "Juniper Table",
            "#1f4536",
            "Three pieces left our workshop this morning, wrapped in paper and packed by hand.",
            &body,
        )),
        files: vec![
            inline("table@juniper", art::table(1200, 472)),
            attach(
                "Receipt-2041.pdf",
                "application/pdf",
                pdf("Receipt 2041", &["Serving bowl 38.00", "Stem vase 27.00", "Morning cup 18.00", "Total 83.00"]),
            ),
        ],
        id: "juniper-2041",
        age: 12 * MINUTE,
        ..Default::default()
    }
}

fn northline() -> Mail {
    let body = hero("line@northline", "Hills at dawn")
        + &words(
            "<h1 style=\"font-size:25px;margin:0 0 10px\">Your ticket for 14 January</h1><p>Coach C, seat 42A. Departs 08:12 from platform 3. Show this mail at the gate.</p>",
        )
        + &rows(
            &[("Harbour Central", "08:12"), ("Northfield", "09:47"), ("Coach and seat", "C, 42A")],
            ("Booking", "NR48213"),
        )
        + &button("Open the ticket", "#14213d")
        + &schema("TrainReservation");
    Mail {
        account: ALEX,
        folder: "INBOX",
        from: ("Northline Rail", "tickets@northline.example"),
        subject: "Your ticket for 14 January",
        html: Some(designed(
            "#dfe5f0",
            "#ffffff",
            "Northline Rail",
            "#14213d",
            "Coach C, seat 42A. Departs 08:12 from platform 3.",
            &body,
        )),
        files: vec![
            inline("line@northline", art::landscape(1200, 472, 3)),
            attach(
                "Ticket-NR48213.pdf",
                "application/pdf",
                pdf("Northline Rail ticket", &["14 January, 08:12, platform 3", "Coach C, seat 42A", "NR48213"]),
            ),
        ],
        id: "northline-48213",
        age: 85 * MINUTE,
        ..Default::default()
    }
}

struct Issue {
    age: i64,
    subject: &'static str,
    id: &'static str,
    cid: &'static str,
    picture: Vec<u8>,
    lead: &'static str,
}

fn newsletter(from: (&'static str, &'static str), colours: (&str, &str, &str), issue: Issue) -> Mail {
    let (page, card, ink) = colours;
    let article = |title: &str, text: &str| {
        format!(
            "<h2 style=\"font-family:Georgia,serif;font-size:19px;margin:18px 0 6px\">{title}</h2><p style=\"margin:0\">{text}</p>"
        )
    };
    let body = hero(issue.cid, "Cover picture")
        + &words(&format!(
            "<h1 style=\"font-family:Georgia,serif;font-size:26px;margin:0 0 10px\">{}</h1><p>{}</p>{}{}",
            issue.subject,
            issue.lead,
            article(
                "Worth repairing",
                "A wooden ruler with a split end takes ten minutes and a drop of glue, and then lasts another twenty years."
            ),
            article(
                "Three short reads",
                "On sharpening without a jig. On why a good hinge is quiet. On labelling boxes so that someone else understands them."
            )
        ))
        + &button("Read it online", ink);
    Mail {
        account: ALEX,
        folder: "INBOX",
        from,
        subject: issue.subject,
        html: Some(designed(page, card, from.0, ink, issue.lead, &body)),
        files: vec![inline(issue.cid, issue.picture)],
        id: issue.id,
        age: issue.age,
        list: true,
        ..Default::default()
    }
}

fn plain(from: (&'static str, &'static str), subject: &'static str, id: &'static str, age: i64, text: &str) -> Mail {
    Mail { account: ALEX, folder: "INBOX", from, subject, id, age, text: text.into(), ..Default::default() }
}

const EMMA: (&str, &str) = ("Emma Hart", "emma@example.com");
const SAM: (&str, &str) = ("Sam Reed", "sam@example.com");
const NINA: (&str, &str) = ("Nina Brandt", "nina@example.com");
const LEO: (&str, &str) = ("Leo Marsh", "leo@example.com");
const ADA: (&str, &str) = ("Ada Winter", "ada@example.com");
const OMAR: (&str, &str) = ("Omar Vale", "omar@studio.example");
const ME: (&str, &str) = ("Alex Morgan", ALEX);
const WORK: (&str, &str) = ("Alex Morgan", STUDIO);

fn lake_talk() -> Vec<Mail> {
    let photo = |name: &str, content| attach(name, "image/jpeg", content);
    vec![
        Mail {
            unread: false,
            ..plain(
                EMMA,
                "Photos from the lake",
                "lake-1",
                2 * DAY,
                "Hello both,\n\nwe got back last night. The light on the second evening was unreal. I will put the pictures together tomorrow.\n\nEmma",
            )
        },
        Mail {
            to: "Emma Hart <emma@example.com>, Sam Reed <sam@example.com>",
            folder: "Sent",
            references: &["lake-1"],
            ..plain(
                ME,
                "Re: Photos from the lake",
                "lake-2",
                DAY + 3 * HOUR,
                "Yes please. Send everything, also the blurry ones.\n\nAlex",
            )
        },
        Mail {
            references: &["lake-1", "lake-2"],
            files: vec![photo("canoe.jpg", art::lake(1600, 1200, true)), photo("cabin.jpg", art::cabin(1600, 1200))],
            ..plain(
                SAM,
                "Re: Photos from the lake",
                "lake-3",
                5 * HOUR,
                "Here are mine first. The canoe one is my favourite.\n\nSam",
            )
        },
        Mail {
            unread: true,
            references: &["lake-1", "lake-2", "lake-3"],
            files: vec![
                photo("sunset.jpg", art::lake(1600, 1200, false)),
                photo("morning.jpg", art::landscape(1600, 1200, 1)),
                photo("evening.jpg", art::landscape(1600, 1200, 0)),
                photo("night.jpg", art::landscape(1600, 1200, 2)),
                attach(
                    "Packing-list.pdf",
                    "application/pdf",
                    pdf("Packing list", &["Rope", "Two paddles", "Stove", "Dry bags"]),
                ),
            ],
            ..plain(
                EMMA,
                "Re: Photos from the lake",
                "lake-4",
                39 * MINUTE,
                "The best ones are attached. Tell me which you want printed and I will order them tonight.\n\nEmma\n\nOn Monday, Sam Reed wrote:\n> Here are mine first. The canoe one is my favourite.\n> Sam",
            )
        },
    ]
}

fn others() -> Vec<Mail> {
    let long = "Here are the three points we agreed on.\n\n1. Ship the small version first, and leave the calendar for later.\n2. Measure the memory again after a week of real use.\n3. Talk on Friday, with the numbers in front of us.\n\n".to_owned()
        + &"The longer story is that nothing here is urgent, but each of these gets harder the longer it waits. I would rather we decide something small now and change it than keep the question open. Tell me where you disagree.\n\n".repeat(6)
        + "I will send the draft budget by Thursday.\n\nNina";
    vec![
        Mail {
            unread: true,
            starred: true,
            text: long,
            ..plain(NINA, "Notes from this morning", "notes", 63 * MINUTE, "")
        },
        plain(
            LEO,
            "Deposit for the cabin",
            "deposit",
            DAY + HOUR,
            "Sent it just now. Can you confirm it arrived before the end of the week?\n\nLeo",
        ),
        Mail {
            starred: true,
            files: vec![attach(
                "Programme.pdf",
                "application/pdf",
                pdf("Winter evenings", &["Friday: soup and songs", "Saturday: the long walk"]),
            )],
            ..plain(
                ADA,
                "The programme for January",
                "programme",
                DAY + 6 * HOUR,
                "Hi Alex,\n\nthe programme is attached. Come to as much or as little as you like.\n\nAda",
            )
        },
        Mail {
            folder: "Sent",
            to: "Ada Winter <ada@example.com>",
            references: &["programme"],
            ..plain(
                ME,
                "Re: The programme for January",
                "programme-2",
                DAY + 4 * HOUR,
                "Saturday for sure. I will bring bread.\n\nAlex",
            )
        },
        plain(
            SAM,
            "See you tomorrow",
            "tomorrow",
            2 * DAY + 2 * HOUR,
            "Tomorrow at five works for me. I will send the address later.\n\nSam",
        ),
        plain(
            ("Google Play", "no-reply@play.example"),
            "Your app update is live",
            "live",
            3 * DAY,
            "Your update is live and can be installed by everyone.",
        ),
        plain(
            ("Hill and Vale Books", "noreply@hillvale.example"),
            "Receipt for your order 5531",
            "books",
            5 * DAY,
            "Thank you. Two books, 31.80 in total. They leave the shop tomorrow.",
        ),
        plain(LEO, "The package arrived", "package", 9 * DAY, "The package came yesterday. Thank you!"),
        plain(
            EMMA,
            "Recipe for the flat bread",
            "bread",
            16 * DAY,
            "500 g flour, 320 g water, 10 g salt, a spoon of oil. Rest it for an hour, roll thin, hot pan.\n\nEmma",
        ),
        plain(
            ADA,
            "Books to borrow",
            "borrow",
            27 * DAY,
            "I still have the two about gardens. Want them back, or shall I hold on to them until spring?",
        ),
        plain(NINA, "Re: Weekend in the hills", "hills-2", 45 * DAY, "Count me in. I can drive."),
        plain(LEO, "Weekend in the hills", "hills-1", 46 * DAY, "Who wants to come? Nina, you said you might."),
        plain(SAM, "The old photographs", "photographs", 74 * DAY, "Found a box of them. Some have dates on the back."),
        plain(EMMA, "Happy autumn", "autumn", 118 * DAY, "First cold morning here. Thinking of you."),
        Mail {
            account: STUDIO,
            ..plain(
                OMAR,
                "The draft budget",
                "budget",
                3 * HOUR,
                "Alex, the draft is attached. The second sheet has the open questions.\n\nOmar",
            )
        },
        Mail {
            account: STUDIO,
            folder: "Sent",
            to: "Omar Vale <omar@studio.example>",
            references: &["budget"],
            ..plain(
                WORK,
                "Re: The draft budget",
                "budget-2",
                2 * HOUR,
                "Looks right. One question on travel, let us talk at three.",
            )
        },
        Mail {
            account: STUDIO,
            unread: true,
            references: &["budget", "budget-2"],
            files: vec![attach(
                "Budget-v2.pdf",
                "application/pdf",
                pdf("Budget", &["Travel 1,200", "Materials 3,450"]),
            )],
            ..plain(
                OMAR,
                "Re: The draft budget",
                "budget-3",
                30 * MINUTE,
                "Fixed the travel line. Version two is attached.\n\nOmar",
            )
        },
        Mail {
            account: STUDIO,
            unread: true,
            ..plain(
                ("Priya North", "priya@client.example"),
                "Can we move the review?",
                "review",
                4 * HOUR,
                "Would Thursday at ten work instead of Wednesday?\n\nPriya",
            )
        },
        Mail {
            account: STUDIO,
            ..plain(
                ("Priya North", "priya@client.example"),
                "Signed copy",
                "signed",
                12 * DAY,
                "The signed copy is in the shared folder.",
            )
        },
        Mail {
            folder: "Drafts",
            to: "Nina Brandt <nina@example.com>",
            ..plain(ME, "Holiday plans", "draft-1", 20 * HOUR, "Could we go together in January? I was thinking of")
        },
        Mail {
            folder: "Drafts",
            to: "Leo Marsh <leo@example.com>",
            ..plain(ME, "Re: Deposit for the cabin", "draft-2", 22 * HOUR, "It arrived, thank you.")
        },
        Mail { folder: "Archive", ..plain(ADA, "Keys", "keys", 33 * DAY, "The spare keys are with the neighbour.") },
        Mail {
            folder: "Family",
            ..plain(
                ("Mum", "mum@example.com"),
                "Call me when you can",
                "call",
                6 * DAY,
                "Nothing urgent. I found your old school reports.",
            )
        },
        Mail {
            folder: "Junk",
            unread: true,
            ..plain(
                ("Prize Centre", "win@prizes.example"),
                "You have been chosen",
                "junk",
                2 * DAY,
                "Claim your prize today.",
            )
        },
        Mail {
            folder: "Trash",
            ..plain(
                ("Weather Daily", "noreply@weather.example"),
                "Rain tomorrow",
                "rain",
                4 * DAY,
                "Light rain from noon.",
            )
        },
    ]
}

fn designed_mails() -> Vec<Mail> {
    let field = ("Field Notes Weekly", "hello@fieldnotes.example");
    let paper = ("#e8e2d2", "#fffcf2", "#6b4e16");
    let garden = ("Green Corner", "news@greencorner.example");
    let green = ("#dbe7d8", "#fbfef9", "#2f5d34");
    let mut travel = newsletter(
        ("Vale Stays", "offers@valestays.example"),
        ("#f2e1da", "#fffaf7", "#8a3b2b"),
        Issue {
            age: 8 * DAY,
            subject: "Four cabins with a view",
            id: "stays",
            cid: "view@stays",
            picture: art::landscape(1200, 472, 0),
            lead: "Quiet places for late January, each with a stove and a long view.",
        },
    );
    travel.folder = "Travel";
    let mut old_receipt = juniper();
    (old_receipt.folder, old_receipt.id, old_receipt.age, old_receipt.subject) =
        ("Receipts", "juniper-1980", 40 * DAY, "Your receipt, order 1980");
    vec![
        juniper(),
        northline(),
        newsletter(
            field,
            paper,
            Issue {
                age: 2 * HOUR + 37 * MINUTE,
                subject: "Issue 48: small tools that last",
                id: "field-48",
                cid: "tools@field",
                picture: art::tools(1200, 472),
                lead: "A pocket knife older than its owner, a ruler worth repairing, and why we keep a list of both.",
            },
        ),
        newsletter(
            garden,
            green,
            Issue {
                age: 2 * DAY + 5 * HOUR,
                subject: "What to sow in January",
                id: "green-1",
                cid: "sow@green",
                picture: art::fields(1200, 472, [0xdfe9c9, 0x5f8f4e, 0xf2c14e, 0x2f5d34]),
                lead: "Not much yet, but enough to make a windowsill worth looking at.",
            },
        ),
        newsletter(
            field,
            paper,
            Issue {
                age: 7 * DAY,
                subject: "Issue 47: paper that keeps",
                id: "field-47",
                cid: "paper@field",
                picture: art::fields(1200, 472, [0xefe6cf, 0xb4552d, 0x2f4858, 0xd9a441]),
                lead: "Which notebooks survive a wet pocket, tried over one autumn.",
            },
        ),
        newsletter(
            ("Atlas Museum", "news@atlasmuseum.example"),
            ("#dde0ee", "#fdfdff", "#2e3470"),
            Issue {
                age: 21 * DAY,
                subject: "Late opening: maps of the sea",
                id: "museum",
                cid: "sea@museum",
                picture: art::fields(1200, 472, [0x1f2a63, 0x3fa7a3, 0xf29f7a, 0xf6e7c1]),
                lead: "Old charts, new light, and the doors open until nine on Thursdays.",
            },
        ),
        travel,
        old_receipt,
    ]
}

/// The made-up companies that have a sign.
const LOGOS: [(&str, u32, u32, usize); 7] = [
    ("junipertable.example", 0x1f4536, 0xf4efe0, 0),
    ("northline.example", 0x14213d, 0xfca311, 1),
    ("fieldnotes.example", 0xf4d35e, 0x1d1a10, 2),
    ("greencorner.example", 0xdfe9c9, 0x2f5d34, 0),
    ("valestays.example", 0x8a3b2b, 0xfbe9d0, 3),
    ("atlasmuseum.example", 0x2e3470, 0xf6e7c1, 4),
    ("play.example", 0xffffff, 0x1f8a70, 3),
];

pub fn fill(folder: &Path) -> denlomail_core::Result<()> {
    for name in ["mail.db", "pictures.db"] {
        for end in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(folder.join(format!("{name}{end}")));
        }
    }
    let mut store = Store::open(&folder.join("mail.db"))?;
    let pictures = Pictures::open(&folder.join("pictures.db"))?;
    account(&mut store, ALEX, "Alex Morgan")?;
    account(&mut store, STUDIO, "Alex Morgan")?;
    let now = now();
    let mut mails = designed_mails();
    mails.extend(lake_talk());
    mails.extend(others());
    mails.sort_by_key(|m| m.age);
    let total = mails.len();
    for (i, mail) in mails.iter().enumerate() {
        let raw = mail.raw();
        let folders = store.folders(mail.account)?;
        let Some(into) = folders.iter().find(|f| f.name == mail.folder) else { continue };
        let seen = if mail.unread { 0 } else { Flags::SEEN };
        let starred = if mail.starred { Flags::FLAGGED } else { 0 };
        let incoming = Incoming {
            uid: (total - i) as u32,
            flags: Flags(seen | starred),
            size: raw.len() as u32,
            received: now - mail.age,
            partial: false,
            content: parse(&raw),
        };
        let files = incoming.content.attachments.clone();
        for (_, id) in store.add_messages(into.id, &[incoming])? {
            // Everything that would be asked of the server is kept already.
            for (index, file) in files.iter().enumerate().filter(|(_, f)| f.kind.starts_with("image/")) {
                let key = match &file.cid {
                    Some(cid) if file.inline => format!("cid:{id}:{cid}"),
                    _ => format!("file:{id}:{index}"),
                };
                pictures.make(&key, &raw)?;
                if !file.inline {
                    pictures.make(&format!("thumb:{id}:{index}"), &raw)?;
                }
            }
        }
    }
    for (domain, background, ink, figure) in LOGOS {
        pictures.put(&format!("logo:{domain}"), &art::logo(background, ink, figure))?;
    }
    // The other senders have none, and nothing needs to be asked about that.
    for domain in
        ["example.com", "studio.example", "client.example", "hillvale.example", "prizes.example", "weather.example"]
    {
        pictures.put_none(&format!("logo:{domain}"), 3650 * DAY)?;
    }
    println!("{total} mails are ready in {}", folder.display());
    Ok(())
}
