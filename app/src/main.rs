#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(not(target_os = "android"))]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use lightmail_core::Mail;
    use lightmail_core::secrets::SystemStore;
    use lightmail_core::tls::Tls;
    use lightmail_engine::Setup;

    let start = Setup {
        data: Mail::data_folder()?,
        secrets: Box::new(SystemStore::open()?),
        tls: Tls::system()?,
        save: Box::new(lightmail_app::files::save_to_downloads),
    };
    lightmail_app::run(lightmail_app::Outside {
        start,
        // For looking at the phone's screens on a computer.
        touch: std::env::var_os("LIGHTMAIL_TOUCH").is_some(),
        host: Box::new(lightmail_kit::shell::Desktop::default()),
        pick_files: Box::new(|| {
            // The dialog has a thread of its own, so the window goes on working.
            std::thread::spawn(|| {
                if let Some(files) = rfd::FileDialog::new().set_title("Attach files").pick_files() {
                    lightmail_app::add_files(files);
                }
            });
        }),
    })
}

#[cfg(target_os = "android")]
fn main() {}
