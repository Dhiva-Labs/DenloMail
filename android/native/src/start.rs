//! Starts the mail app.

use crate::{Phone, Problem, java};
use lightmail_app::Outside;
pub(crate) use lightmail_app::{News, say};
use lightmail_core::dns;
use lightmail_core::secrets::SystemStore;
use lightmail_core::tls::Tls;
use lightmail_engine::Setup;
use winit::platform::android::activity::AndroidApp;

pub(crate) fn start(app: AndroidApp) -> Result<(), Problem> {
    java::with_activity(|env, activity| {
        let activity = env.new_local_ref(activity)?;
        Ok(rustls_platform_verifier::android::init_with_env(env, activity)?)
    })?;
    dns::use_name_servers(|| {
        // An address with a "%zone" can't be parsed, and is only a spare one.
        java::name_servers().split(',').filter_map(|address| address.parse().ok()).collect()
    });
    let data = app.internal_data_path().ok_or("Android gave the app no folder")?;
    let setup = Setup {
        data,
        secrets: Box::new(SystemStore::open()?),
        tls: Tls::system()?,
        save: Box::new(|file, content| {
            let name = lightmail_app::files::safe_name(&file.name);
            java::save_to_downloads(&name, &file.kind, content).map_err(|e| format!("The file could not be saved: {e}"))
        }),
    };
    lightmail_app::run(Outside {
        start: setup,
        touch: true,
        host: Box::new(Phone),
        pick_files: Box::new(java::pick_files),
        android: app,
    })
}
