#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(not(target_os = "android"))]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use denlomail_core::Mail;
    use denlomail_core::secrets;
    use denlomail_core::tls::Tls;
    use denlomail_engine::Setup;
    use denlomail_kit::shell::Desktop;

    let data = Mail::data_folder()?;
    #[allow(unused_mut)]
    let mut desktop = Desktop::default();
    #[cfg(target_os = "linux")]
    if denlomail_core::sandbox::inside() {
        desktop.open = denlomail_core::sandbox::open;
    }
    let start = Setup {
        secrets: secrets::open(&data)?,
        data,
        tls: Tls::system()?,
        save: Box::new(denlomail_app::files::save_to_downloads),
    };
    denlomail_app::run(denlomail_app::Outside {
        start,
        // For looking at the phone's screens on a computer.
        touch: std::env::var_os("DENLOMAIL_TOUCH").is_some(),
        host: Box::new(desktop),
        pick_files: Box::new(|| {
            // The dialog has a thread of its own, so the window goes on working.
            std::thread::spawn(|| {
                if let Some(files) = rfd::FileDialog::new().set_title("Attach files").pick_files() {
                    denlomail_app::add_files(files);
                }
            });
        }),
    })
}

#[cfg(target_os = "android")]
fn main() {}
