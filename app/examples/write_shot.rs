//! Temporary: draws the writing sheet with files, pictures and keys.
use denlomail_app::seen::Seen;
use denlomail_core::secrets::MemoryStore;
use denlomail_core::tls::Tls;
use denlomail_engine::Setup;
use denlomail_kit::stage::{Key, Mods};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().collect();
    let out = std::path::PathBuf::from(&args[3]);
    let start = Setup {
        data: args[1].clone().into(),
        secrets: Box::new(MemoryStore::default()),
        tls: Tls::system()?,
        save: Box::new(|_, _| Err("not here".into())),
    };
    let phone = args[2] != "wide";
    let (w, h, scale) = match args[2].as_str() {
        "phone" => (412.0, 915.0, 1.0),
        "small" => (360.0, 720.0, 1.0),
        _ => (1440.0, 900.0, 1.0),
    };
    let mut seen = Seen::new(start, phone, w, h, scale)?;
    if phone {
        seen.stage.safe = [0.0, 30.0, 0.0, 16.0];
    }
    seen.run(1.0);
    for step in &args[4..] {
        let (what, with) = step.split_once(':').unwrap_or((step, ""));
        let now = seen.now();
        match what {
            "at" => {
                let (x, y) = with.split_once(',').ok_or("at:x,y")?;
                let (x, y): (f32, f32) = (x.parse()?, y.parse()?);
                if phone {
                    seen.stage.finger_down(x, y, now);
                    seen.stage.finger_up(x, y, now + 0.02);
                } else {
                    seen.stage.mouse_down(x, y, now);
                    seen.stage.mouse_up(x, y, now + 0.02);
                }
                seen.run(0.6);
            }
            "dark" => {
                seen.stage.hear(denlomail_app::News::Dark(true));
                seen.run(0.5);
            }
            "wait" => seen.run(with.parse()?),
            "click" => {
                if !seen.click(with) {
                    eprintln!("nothing here is called {with:?}");
                }
                seen.run(0.6);
            }
            "type" => {
                seen.typed(with);
                seen.run(0.4);
            }
            "drop" => {
                seen.stage.dropped(with.split(',').map(Into::into).collect());
                seen.run(1.5);
            }
            "key" => {
                let (mods, name) = with.strip_prefix("ctrl+").map_or((false, with), |n| (true, n));
                let key = match name {
                    "enter" => Key::Enter,
                    "down" => Key::Down,
                    "esc" => Key::Escape,
                    "back" => Key::Backspace,
                    "tab" => Key::Tab,
                    "end" => Key::End,
                    "up" => Key::Up,
                    other => Key::Char(other.into()),
                };
                seen.stage.key(&key, Mods { ctrl: mods, ..Default::default() }, None, now);
                seen.run(0.3);
            }
            "names" => {
                for n in seen.stage.named().iter().filter(|n| n.seen) {
                    println!("{:?} {:?}", n.name.chars().take(60).collect::<String>(), n.at);
                }
            }
            "save" => seen.save(&out.join(format!("{with}.png")))?,
            _ => eprintln!("{what:?} means nothing"),
        }
    }
    Ok(())
}
