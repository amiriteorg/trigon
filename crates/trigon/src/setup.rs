//! What every Trigon host (the iPad's native host and the desktop window) does to a fresh
//! SolidCraft: the Trigon brand, the host services the platform has, and the renderers.

use std::sync::Arc;

use solidcraft_engine::render::job::{CpuHost, ImageExecutor};
use solidcraft_ui_egui::Services;
use solidcraft_ui_egui::SolveApp;
use solidcraft_ui_egui::agent_chat::backend::{HttpRequest, Secrets};
use solidcraft_ui_egui::brand::{Brand, Features, Logo, ReleaseFeed, Urls};
use trigon_render::executor::PathTraceExecutor;

/// Trigon's colours: graphite chrome and silver accents after the icon, selection kept blue
/// (a SolidCraft theme file, `solidcraft-theme/1`).
const THEME_JSON: &str = include_str!("../../../assets/trigon-theme.json");

/// The logo on the application bar: the glass trefoil, 128 px with transparency.
const LOGO_PNG: &[u8] = include_bytes!("../../../assets/logo-128.png");
/// Trigon's own icons, drawn instead of SolidCraft's of the same ids (`build.rs` lists them).
pub(crate) const ICONS: &[(&str, &str)] = include!(concat!(env!("OUT_DIR"), "/icons.rs"));

/// Trigon's brand. No update feed or issue tracker yet, so those features are off (SolidCraft's
/// feed and tracker are not Trigon's to offer).
pub fn brand() -> Brand {
    Brand {
        name: "Trigon".into(),
        short_name: "Trigon".into(),
        logo: logo().map_or(Logo::None, |img| Logo::Image(Arc::new(img))),
        mark_colors: None,
        urls: Urls {
            website: String::new(),
            docs: String::new(),
            report_bug: String::new(),
            releases: ReleaseFeed { latest_api: String::new(), page: String::new(), prefixes: Vec::new() },
        },
        features: Features { update_check: false, one_click_updates: false, report_bug: false },
        version: Some(env!("CARGO_PKG_VERSION").into()),
        // Trigon's own theme file (assets/trigon-theme.json): built in, not "imported".
        host_themes: vec!["trigon".into()],
    }
}

fn logo() -> Option<egui::ColorImage> {
    let img = image::load_from_memory_with_format(LOGO_PNG, image::ImageFormat::Png).map_err(|e| log::warn!("Trigon logo: {e}")).ok()?.to_rgba8();
    let size = [img.width() as usize, img.height() as usize];
    Some(egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw()))
}

/// The services Trigon's hosts share: the keychain for agent keys and tokens, and HTTPS for API
/// and remote agents. File pickers come from each host.
pub fn services() -> Services {
    let http: solidcraft_ui_egui::agent_chat::backend::HttpFn = Arc::new(agent_http);
    Services { agent_http: Some(http), secrets: Some(Arc::new(Keychain)), ..Default::default() }
}

/// Brand the app, give its render jobs the GPU path tracer beside SolidCraft's CPU preview, and
/// open and save Trigon documents. Returns the open document's looks (shared with the renderer).
pub fn configure(app: &mut SolveApp) -> trigon_render::executor::Looks {
    let looks = crate::document::register();
    app.set_brand(brand());
    look(app);
    if let Err(e) = solidcraft_ui_egui::icon_svg::install_host_icons(ICONS) {
        log::error!("Trigon icons: {e}");
    }
    match render_host_with(looks.clone()) {
        Ok(host) => {
            if let Err(e) = app.session.set_render_job_host(Some(host.clone())) {
                log::error!("Trigon render host: {e}");
            } else {
                app.render_workspace.image_host = Some(host);
            }
        }
        Err(e) => log::error!("Trigon render host: {e}"),
    }
    crate::looks_panel::install_preview(app, &looks);
    crate::workspaces::register(app);
    looks
}

/// Trigon's render jobs: SolidCraft's CPU preview and the GPU path tracer for final images. The
/// tracer has its own device (a second queue on the same GPU), so a final render doesn't share
/// the UI's queue; without a GPU it is listed as unavailable and final renders fail clearly.
pub fn render_host() -> Result<CpuHost, String> {
    render_host_with(trigon_render::executor::Looks::default())
}

/// [`render_host`], rendering with the Trigon materials in `looks` (shared: whoever edits the
/// document's looks updates them).
pub fn render_host_with(looks: trigon_render::executor::Looks) -> Result<CpuHost, String> {
    let extra: Vec<Arc<dyn ImageExecutor>> = vec![Arc::new(PathTraceExecutor::headless().with_looks(looks))];
    CpuHost::for_platform_with(extra).map_err(|e| e.to_string())
}

/// The iPad's default interface scale. (On a portrait 13" iPad the ribbon then shortens a few
/// labels, "Cham…"; the icons stay.)
const IPAD_UI_SCALE: f32 = 1.2;

/// Trigon's theme, chosen unless the user picked another, and the touch layout on touch devices.
fn look(app: &mut SolveApp) {
    match add_theme(app) {
        // "dark" is SolidCraft's default: nothing chosen yet.
        Ok(id) if app.preferences.theme == "dark" => app.preferences.theme = id,
        Ok(_) => {}
        Err(e) => log::error!("Trigon theme: {e}"),
    }
    if cfg!(target_os = "ios") {
        touch_defaults(app);
    }
}

/// Which of the iPad's defaults saved preferences have seen; one more each time a default is
/// added to `touch_defaults` that older files would otherwise override (`upgrade_touch_defaults`).
pub const TOUCH_DEFAULTS: u32 = 1;

/// The iPad's defaults; what the user chose (saved preferences, loaded after this) wins.
fn touch_defaults(app: &mut SolveApp) {
    app.preferences.touch_layout = true;
    // Held at arm's length and aimed at with a fingertip, the interface reads and hits better
    // larger, as touch CAD apps size theirs.
    app.preferences.ui_scale = IPAD_UI_SCALE;
    // A finger turns the model about what it touched, else the model's middle (as Shapr3D does),
    // not about the middle of the screen, which after a pan can be far off the model.
    app.preferences.orbit_around = solidcraft_ui_egui::prefs::OrbitAround::Cursor;
    // The model turns any way a finger drags it, past straight up or down, and two fingers twist
    // it, as on Shapr3D: a finger has no axis to keep upright, as a mouse's turntable does.
    app.preferences.free_orbit = true;
}

/// Trigon's theme file as this build ships it, replacing any copy with its id.
fn add_theme(app: &mut SolveApp) -> Result<String, String> {
    use solidcraft_ui_egui::theme_files;
    theme_files::parse(THEME_JSON).and_then(|t| theme_files::add(&mut app.preferences.custom_themes, t))
}

/// After saved preferences are loaded: they carry the theme file as an earlier version shipped
/// it, so put this version's back (the choice of theme stays the user's). On the iPad, a file
/// saved before a touch default existed gets it (`saved`: the file's stamp, `None` with no file).
pub fn after_prefs(app: &mut SolveApp, saved: Option<u32>) {
    if let Err(e) = add_theme(app) {
        log::error!("Trigon theme: {e}");
    }
    if cfg!(target_os = "ios") {
        upgrade_touch_defaults(app, saved);
    }
}

/// Saved preferences hold every setting, chosen or not, so a file from before a touch default
/// holds SolidCraft's value for it and would hide the new default for good. Put in, once, the
/// defaults added since the file's stamp; later the file carries the stamp and the user's choice.
fn upgrade_touch_defaults(app: &mut SolveApp, saved: Option<u32>) {
    let Some(seen) = saved else { return };
    if seen < 1 {
        // Free orbit and turning about what a finger touched.
        app.preferences.orbit_around = solidcraft_ui_egui::prefs::OrbitAround::Cursor;
        app.preferences.free_orbit = true;
        log::info!("Trigon: saved preferences get the touch defaults (free orbit, orbit about the model)");
    }
}

/// Agent keys and remote-agent tokens in the system keychain (Keychain on iPadOS and macOS),
/// never in Trigon's settings.
struct Keychain;

impl Keychain {
    fn entry(id: &str) -> Result<keyring::Entry, String> {
        keyring::Entry::new("Trigon agent chat", id).map_err(|e| e.to_string())
    }
}

impl Secrets for Keychain {
    fn get(&self, id: &str) -> Result<Option<String>, String> {
        match Self::entry(id)?.get_password() {
            Ok(p) => Ok(Some(p)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(e.to_string()),
        }
    }
    fn set(&self, id: &str, secret: &str) -> Result<(), String> {
        Self::entry(id)?.set_password(secret).map_err(|e| e.to_string())
    }
    fn delete(&self, id: &str) -> Result<(), String> {
        match Self::entry(id)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(e.to_string()),
        }
    }
}

/// HTTPS for API agents, certificates checked by the operating system. Follows SolidCraft's
/// desktop host (apps/solidcraft/src/main.rs, MIT OR Apache-2.0).
fn agent_http(r: &HttpRequest) -> Result<(u16, Vec<u8>), String> {
    use std::time::Duration;
    let tls = ureq::tls::TlsConfig::builder()
        .root_certs(ureq::tls::RootCerts::PlatformVerifier)
        .unversioned_rustls_crypto_provider(Arc::new(rustls::crypto::ring::default_provider()))
        .build();
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .tls_config(tls)
        .http_status_as_error(false)
        .timeout_global(Some(Duration::from_secs(r.timeout_s.clamp(1, 900))))
        .timeout_connect(Some(Duration::from_secs(10)))
        .user_agent("Trigon")
        .max_redirects(0)
        .build()
        .into();
    let mut response = if r.method == "POST" {
        let mut req = agent.post(&r.url);
        for (k, v) in &r.headers {
            req = req.header(k, v);
        }
        req.send(r.body.as_deref().unwrap_or_default())
    } else {
        let mut req = agent.get(&r.url);
        for (k, v) in &r.headers {
            req = req.header(k, v);
        }
        req.call()
    }
    .map_err(|e| e.to_string())?;
    let status = response.status().as_u16();
    let body = response.body_mut().with_config().limit(16 << 20).read_to_vec().map_err(|e| e.to_string())?;
    Ok((status, body))
}

#[cfg(test)]
mod tests {
    #[test]
    fn on_the_ipad_a_finger_orbits_about_the_model_unless_the_user_chose_otherwise() {
        use solidcraft_ui_egui::SolveApp;
        use solidcraft_ui_egui::prefs::OrbitAround;
        let mut app = SolveApp::new(Default::default(), Default::default());
        assert_eq!(app.preferences.orbit_around, OrbitAround::ViewCentre, "SolidCraft's own default");
        super::touch_defaults(&mut app);
        assert_eq!(app.preferences.orbit_around, OrbitAround::Cursor);
        assert!(app.preferences.touch_layout);
        assert!(!SolveApp::new(Default::default(), Default::default()).preferences.free_orbit, "SolidCraft keeps the view upright");
        assert!(app.preferences.free_orbit, "a finger turns the model freely");

        let mut saved = SolveApp::new(Default::default(), Default::default());
        saved.preferences.orbit_around = OrbitAround::Origin;
        saved.preferences.free_orbit = false;
        let text = saved.prefs();
        app.load_prefs(&text);
        assert_eq!(app.preferences.orbit_around, OrbitAround::Origin, "a saved choice wins");
        assert!(!app.preferences.free_orbit, "and a saved upright view");
    }

    /// Preferences saved by a build older than a touch default hold SolidCraft's value for it
    /// (the file keeps every preference, chosen or not): the new default is put in once, and what
    /// the user sets after that stays.
    #[test]
    fn an_older_builds_preferences_get_the_new_touch_defaults_once() {
        use crate::prefs_file::PrefsFile;
        use solidcraft_ui_egui::SolveApp;
        use solidcraft_ui_egui::prefs::OrbitAround;
        let dir = std::env::temp_dir().join(format!("trigon-touch-defaults-{}", std::process::id()));
        let path = dir.join("prefs.json");
        let _ = std::fs::remove_dir_all(&dir);
        assert!(std::fs::create_dir_all(&dir).is_ok());
        // As the build before free orbit wrote it: no stamp, SolidCraft's upright view.
        assert!(std::fs::write(&path, SolveApp::new(Default::default(), Default::default()).prefs()).is_ok());

        let launch = || {
            let mut app = SolveApp::new(Default::default(), Default::default());
            super::touch_defaults(&mut app);
            let mut file = PrefsFile::at(Some(path.clone()));
            let saved = file.load(&mut app, super::TOUCH_DEFAULTS);
            super::upgrade_touch_defaults(&mut app, saved);
            (app, file)
        };
        let (mut app, mut file) = launch();
        assert!(app.preferences.free_orbit, "the older file's upright view gives way to free orbit");
        assert_eq!(app.preferences.orbit_around, OrbitAround::Cursor);
        file.save_if_changed(&app, true);

        app.preferences.free_orbit = false;
        file.save_if_changed(&app, true);
        let (app, _) = launch();
        assert!(!app.preferences.free_orbit, "a choice made after the upgrade stays");
        assert_eq!(app.preferences.orbit_around, OrbitAround::Cursor);

        let fresh = dir.join("none.json");
        let mut app = SolveApp::new(Default::default(), Default::default());
        assert_eq!(PrefsFile::at(Some(fresh)).load(&mut app, super::TOUCH_DEFAULTS), None, "a first launch has nothing to upgrade");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Every Trigon icon parses (one that didn't would keep SolidCraft's whole set), and the
    /// navigation bar's and the main tools' icons are Trigon's.
    #[test]
    fn trigons_icons_parse_and_replace_the_navigation_bar_and_main_tools() {
        use solidcraft_ui_egui::icon_svg;
        assert!(icon_svg::install_host_icons(super::ICONS).is_ok(), "every drawing parses");
        let ids: Vec<&str> = super::ICONS.iter().map(|(id, _)| *id).collect();
        for id in [
            "orbit",
            "spin",
            "pan",
            "zoom",
            "fit",
            "lookat",
            "home",
            "perspective",
            "style",
            "settings",
            "sketch",
            "extrude",
            "fillet",
            "line",
            "rect",
            "circle",
        ] {
            assert!(ids.contains(&id), "{id} is Trigon's");
            assert!(!icon_svg::resolve(id).placeholder, "{id} resolves");
        }
        for (id, svg) in super::ICONS {
            assert!(icon_svg::Doc::parse(svg).is_ok(), "{id} parses");
        }
    }

    /// An app configured as the hosts do draws the document's looks in its Render preview.
    #[test]
    fn the_render_preview_shows_the_documents_looks() -> Result<(), String> {
        let _turn = crate::document::LOOKS_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mut app = solidcraft_ui_egui::SolveApp::new(Default::default(), Default::default());
        let looks = super::configure(&mut app);
        app.run("solid.box", serde_json::json!({"length": 10, "width": 10, "height": 10, "body_name": "Shiny"}))?;
        let gold = trigon_studio::material::library().into_iter().find(|m| m.id == "gold");
        crate::document::edit(&looks, |s| crate::looks_panel::apply(s, &[trigon_studio::Target::Body { body: "Shiny".into() }], gold.as_ref()))
            .ok_or("looks")?;
        let scene = solidcraft_ui_egui::render_workspace::preview_scene(&app)?;
        let mesh = scene.meshes.iter().find(|m| m.name == "Shiny").ok_or("the box is in the scene")?;
        assert_eq!(mesh.surface.map(|s| s.metallic()), Some(0.15), "gold in the preview");
        let gold_key = solidcraft_ui_egui::render_workspace::gpu_scene(&scene)?.0;
        // Glass, which the preview's opaque PBR can't draw, is a see-through colour it can.
        let glass = trigon_studio::material::library().into_iter().find(|m| m.id == "glass-clear");
        crate::document::edit(&looks, |s| crate::looks_panel::apply(s, &[trigon_studio::Target::Body { body: "Shiny".into() }], glass.as_ref()))
            .ok_or("looks")?;
        let scene = solidcraft_ui_egui::render_workspace::preview_scene(&app)?;
        if let Ok(mut l) = looks.write() {
            *l = None;
        }
        let glass_key = solidcraft_ui_egui::render_workspace::gpu_scene(&scene)?.0;
        assert_ne!(gold_key, glass_key);
        Ok(())
    }

    #[test]
    fn the_theme_file_is_valid_and_chosen_by_default() {
        assert_eq!(solidcraft_ui_egui::theme_files::parse(super::THEME_JSON).map(|t| t.id), Ok("trigon".to_string()), "Trigon's theme parses");
        let mut app = solidcraft_ui_egui::SolveApp::new(Default::default(), Default::default());
        super::configure(&mut app);
        assert_eq!(app.preferences.theme, "trigon");
    }

    #[test]
    fn saved_preferences_get_this_versions_theme_file_and_keep_the_users_choice() {
        let mut app = solidcraft_ui_egui::SolveApp::new(Default::default(), Default::default());
        super::configure(&mut app);
        let mut saved: serde_json::Value = serde_json::from_str(&app.prefs()).unwrap_or_default();
        saved["preferences"]["theme"] = "light".into();
        saved["preferences"]["custom_themes"][0]["name"] = "Trigon (an older release)".into();
        let mut next = solidcraft_ui_egui::SolveApp::new(Default::default(), Default::default());
        super::configure(&mut next);
        next.load_prefs(&saved.to_string());
        assert_eq!(next.preferences.custom_themes.first().map(|t| t.name.as_str()), Some("Trigon (an older release)"));
        super::after_prefs(&mut next, None);
        let names: Vec<&str> = next.preferences.custom_themes.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(names, ["Trigon"]);
        assert_eq!(next.preferences.theme, "light");
    }

    #[test]
    fn the_brand_is_trigon_with_its_logo_and_no_borrowed_links() {
        let b = super::brand();
        assert_eq!(b.name, "Trigon");
        assert!(matches!(b.logo, solidcraft_ui_egui::brand::Logo::Image(_)), "the logo PNG decodes");
        assert!(!b.features.update_check && !b.features.report_bug, "SolidCraft's feed and tracker are not Trigon's");
        assert!(b.urls.releases.latest_api.is_empty() && b.urls.releases.prefixes.is_empty(), "no SolidCraft release feed");
        assert_eq!(b.shown_version(), env!("CARGO_PKG_VERSION"), "the app bar shows Trigon's version");
        let theme = solidcraft_ui_egui::theme_files::parse(super::THEME_JSON).map(|t| t.id);
        assert_eq!(theme.ok().map(|id| b.host_themes.contains(&id)), Some(true), "Trigon's theme counts as built in");
    }
}
