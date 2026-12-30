//! Draws screens of the app into pictures, without a window. Each word after
//! the folder is something to do: "wait:0.5", "click:Settings", "type:hello",
//! "save:name", "size:360x640", "scale:3", "calm" (no notice about missing mail).
//!
//!     look <data> <wide|phone> <out> [what to do ...]

use lightmail_app::seen::Seen;
use lightmail_core::secrets::MemoryStore;
use lightmail_core::tls::Tls;
use lightmail_engine::Setup;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().collect();
    let out = std::path::PathBuf::from(&args[3]);
    let start = Setup {
        data: args[1].clone().into(),
        secrets: Box::new(MemoryStore::default()),
        tls: Tls::system()?,
        save: Box::new(|_, _| Err("not here".into())),
    };
    let phone = args[2] == "phone";
    let (w, h, scale) = if phone { (363.4, 800.0, 2.0) } else { (1440.0, 900.0, 1.0) };
    let mut seen = Seen::new(start, phone, w, h, scale)?;
    if phone {
        seen.stage.safe = [0.0, 40.3, 0.0, 24.0];
    }
    seen.run(1.0);
    let mut screen = Screen::new();
    for step in &args[4..] {
        let (what, with) = step.split_once(':').unwrap_or((step, ""));
        match what {
            "wait" => seen.run(with.parse()?),
            "click" => {
                if !seen.click(with) {
                    eprintln!("nothing here is called {with:?}");
                }
                seen.run(0.7);
            }
            "type" => {
                seen.typed(with);
                seen.run(0.4);
            }
            "scroll" => {
                let now = seen.now();
                seen.stage.wheel(0.0, with.parse()?, true, now);
                seen.run(0.3);
            }
            // Scrolls for a second and says how long the frames took.
            "fling" => {
                let (w, h) = seen.stage.size;
                let (mut times, mut parts) = (Vec::new(), (0.0, 0.0));
                for i in 0..120 {
                    let now = seen.now();
                    // A finger pushes the list up and lets go, then down again.
                    let step = i % 60;
                    let way = if i < 60 { -1.0 } else { 1.0 };
                    let y = h * 0.5 + way * 40.0 * step.min(8) as f32;
                    match step {
                        0 => seen.stage.finger_down(w * 0.4, y, now),
                        1..=8 => seen.stage.finger_moved(w * 0.4, y, now),
                        9 => seen.stage.finger_up(w * 0.4, y, now),
                        _ => {}
                    }
                    let start = std::time::Instant::now();
                    screen.frame(&mut seen, now);
                    let took = start.elapsed().as_secs_f64();
                    times.push(took * 1000.0);
                    std::thread::sleep(std::time::Duration::from_secs_f64((0.0083 - took).max(0.0)));
                    let (a, b) = seen.stage.times;
                    parts = (parts.0 + a, parts.1 + b);
                }
                times.sort_by(f64::total_cmp);
                let sum: f64 = times.iter().sum();
                println!(
                    "frame: {:.1} ms on average, {:.1} ms at 95 %, {:.1} ms at most; describing {:.1}, drawing {:.1}",
                    sum / 120.0,
                    times[114],
                    times[119],
                    parts.0 * 1000.0 / 120.0,
                    parts.1 * 1000.0 / 120.0
                );
            }
            // Clicks something and says how long the frames after it took.
            "time" => {
                let now = seen.now();
                screen.frame(&mut seen, now);
                seen.stage.painter.waited = (0, 0.0);
                let clicked = std::time::Instant::now();
                if !seen.click(with) {
                    eprintln!("nothing here is called {with:?}");
                }
                let mut times = Vec::new();
                while clicked.elapsed().as_secs_f64() < 0.6 {
                    seen.listen();
                    let start = std::time::Instant::now();
                    let now = seen.now();
                    screen.frame(&mut seen, now);
                    let took = start.elapsed().as_secs_f64() * 1000.0;
                    times.push((clicked.elapsed().as_secs_f64() * 1000.0, took, seen.stage.times.0 * 1000.0));
                    std::thread::sleep(std::time::Duration::from_secs_f64((8.3 - took).max(0.0) / 1000.0));
                }
                let slow: Vec<String> = times
                    .iter()
                    .filter(|t| t.1 > 8.3)
                    .map(|t| format!("{:.0} ({:.0}) at {:.0}", t.1, t.2, t.0))
                    .collect();
                let (parts, waited) = std::mem::take(&mut seen.stage.painter.waited);
                println!("waited for {parts} parts, {:.1} ms", waited * 1000.0);
                println!("{with}: first frame after {:.1} ms; slower than 8.3 ms: {slow:?}", times[0].0);
            }
            // Says whether frames are still wanted though nothing happens.
            "idle" => {
                seen.run(1.5);
                let now = seen.now();
                seen.stage.frame(now);
                println!("{with}: {:?}, moving: {:?}", seen.stage.next(), seen.stage.memory.moving());
            }
            "scale" => {
                let (w, h) = seen.stage.size;
                seen.stage.resize(w, h, with.parse()?);
                seen.run(0.5);
            }
            "size" => {
                let (w, h) = with.split_once('x').ok_or("size:WxH")?;
                seen.stage.resize(w.parse()?, h.parse()?, scale);
                seen.run(0.5);
            }
            "names" => {
                for n in seen.stage.named().iter().filter(|n| n.seen) {
                    println!("{:?} {:?} {:?}", n.role, n.name.chars().take(60).collect::<String>(), n.at);
                }
            }
            "calm" => seen.calm(),
            "save" => seen.save(&out.join(format!("{with}.png")))?,
            _ => eprintln!("{what:?} means nothing"),
        }
    }
    Ok(())
}

/// What the frames are drawn for: on a phone its graphics chip, as in the app.
#[cfg(target_os = "android")]
struct Screen(Option<(lightmail_kit::shell::chip::Unseen, (f32, f32, f32))>);

#[cfg(target_os = "android")]
impl Screen {
    fn new() -> Self {
        Screen(None)
    }

    fn frame(&mut self, seen: &mut Seen, now: f64) {
        let size = (seen.stage.size.0, seen.stage.size.1, seen.stage.scale);
        if self.0.as_ref().is_none_or(|(_, of)| *of != size) {
            let (w, h) = ((size.0 * size.2).round() as i32, (size.1 * size.2).round() as i32);
            self.0 =
                lightmail_kit::shell::chip::Unseen::new(w, h).map_err(|e| eprintln!("{e}")).ok().map(|c| (c, size));
        }
        match &mut self.0 {
            Some((chip, _)) => chip.frame(&mut seen.stage, now),
            None => {
                seen.stage.frame(now);
            }
        }
    }
}

#[cfg(not(target_os = "android"))]
struct Screen;

#[cfg(not(target_os = "android"))]
impl Screen {
    fn new() -> Self {
        Screen
    }

    fn frame(&mut self, seen: &mut Seen, now: f64) {
        seen.stage.frame(now);
    }
}
