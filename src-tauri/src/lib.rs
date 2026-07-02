use serde::{Deserialize, Serialize};
use std::{
    error::Error,
    fmt::{self, Display, Formatter},
    fs,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Mutex,
    },
};
use tauri::{
    menu::{Menu, MenuItem, PredefinedMenuItem},
    tray::TrayIconBuilder,
    App, AppHandle, Manager, Monitor, PhysicalPosition, PhysicalSize, RunEvent, State, WebviewUrl,
    WebviewWindow, WebviewWindowBuilder, WindowEvent,
};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};
use url::Url;

const SETTINGS_WINDOW_LABEL: &str = "settings";
const WEBSITE_WINDOW_LABEL: &str = "website";
const DEFAULT_CONFIG: &str = include_str!("../resources/default-config.json");

#[derive(Debug)]
struct AppError(String);

impl AppError {
    fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }

    fn context(context: &str, error: impl Display) -> Self {
        Self(format!("{context}: {error}"))
    }
}

impl Display for AppError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl Error for AppError {}

type AppResult<T> = Result<T, AppError>;

/// Diskte saklanan tam yapılandırma. Alan adları örnek JSON ile uyumludur.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct AppSettings {
    website_url: String,
    window_width: u32,
    window_height: u32,
    always_on_top: bool,
    toggle_shortcut: String,
    #[serde(default)]
    window_x: Option<i32>,
    #[serde(default)]
    window_y: Option<i32>,
}

/// Ayarlar ekranının değiştirmesine izin verilen alanlar. Pencere konumu Rust tarafından korunur.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SettingsInput {
    website_url: String,
    window_width: u32,
    window_height: u32,
    always_on_top: bool,
    toggle_shortcut: String,
}

struct AppState {
    settings: Mutex<AppSettings>,
    config_path: PathBuf,
    /// Eşzamanlı shortcut/tray olaylarının iki WebView oluşturmasını engeller.
    window_operation: Mutex<()>,
    quitting: AtomicBool,
}

impl AppState {
    fn new(settings: AppSettings, config_path: PathBuf) -> Self {
        Self {
            settings: Mutex::new(settings),
            config_path,
            window_operation: Mutex::new(()),
            quitting: AtomicBool::new(false),
        }
    }

    fn settings(&self) -> AppResult<AppSettings> {
        self.settings
            .lock()
            .map(|settings| settings.clone())
            .map_err(|_| AppError::new("Yapılandırma kilidi beklenmedik şekilde bozuldu"))
    }
}

#[derive(Clone, Copy)]
enum WebsiteAction {
    Show,
    Hide,
    Toggle,
}

fn validate_settings(mut settings: AppSettings) -> AppResult<AppSettings> {
    settings.website_url = settings.website_url.trim().to_owned();
    settings.toggle_shortcut = settings.toggle_shortcut.trim().to_owned();

    let url = Url::parse(&settings.website_url)
        .map_err(|error| AppError::context("Web sitesi URL'si geçersiz", error))?;
    if url.scheme() != "https" || url.host_str().is_none() {
        return Err(AppError::new(
            "Web sitesi URL'si geçerli bir HTTPS adresi olmalıdır",
        ));
    }

    if !(320..=7680).contains(&settings.window_width)
        || !(240..=4320).contains(&settings.window_height)
    {
        return Err(AppError::new(
            "Pencere genişliği 320–7680, yüksekliği 240–4320 piksel arasında olmalıdır",
        ));
    }

    let shortcut: Shortcut = settings
        .toggle_shortcut
        .parse()
        .map_err(|error| AppError::context("Klavye kısayolu geçersiz", error))?;
    if shortcut.mods.is_empty() {
        return Err(AppError::new(
            "Global kısayol en az bir değiştirici tuş içermelidir",
        ));
    }

    Ok(settings)
}

fn input_to_settings(input: SettingsInput, current: &AppSettings) -> AppResult<AppSettings> {
    validate_settings(AppSettings {
        website_url: input.website_url,
        window_width: input.window_width,
        window_height: input.window_height,
        always_on_top: input.always_on_top,
        toggle_shortcut: input.toggle_shortcut,
        window_x: current.window_x,
        window_y: current.window_y,
    })
}

fn write_settings(path: &Path, settings: &AppSettings) -> AppResult<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|error| AppError::context("Yapılandırma klasörü oluşturulamadı", error))?;
    }

    let json = serde_json::to_string_pretty(settings)
        .map_err(|error| AppError::context("Yapılandırma JSON'a dönüştürülemedi", error))?;
    fs::write(path, format!("{json}\n"))
        .map_err(|error| AppError::context("Yapılandırma dosyası yazılamadı", error))
}

fn load_settings(app: &AppHandle) -> AppResult<(AppSettings, PathBuf)> {
    let config_dir = app
        .path()
        .app_config_dir()
        .map_err(|error| AppError::context("Uygulama yapılandırma dizini bulunamadı", error))?;
    let config_path = config_dir.join("config.json");

    let defaults: AppSettings = serde_json::from_str(DEFAULT_CONFIG)
        .map_err(|error| AppError::context("Paketlenmiş varsayılan yapılandırma bozuk", error))?;
    let defaults = validate_settings(defaults)?;

    if !config_path.exists() {
        write_settings(&config_path, &defaults)?;
        return Ok((defaults, config_path));
    }

    let loaded = fs::read_to_string(&config_path)
        .map_err(|error| AppError::context("Yapılandırma dosyası okunamadı", error))
        .and_then(|json| {
            serde_json::from_str::<AppSettings>(&json)
                .map_err(|error| AppError::context("Yapılandırma JSON'u geçersiz", error))
        })
        .and_then(validate_settings);

    match loaded {
        Ok(settings) => Ok((settings, config_path)),
        Err(error) => {
            // Bozuk kullanıcı dosyasını kaybetmeden uygulamayı güvenli varsayılanlarla açar.
            let invalid_path = config_dir.join("config.invalid.json");
            let _ = fs::remove_file(&invalid_path);
            fs::rename(&config_path, &invalid_path).map_err(|rename_error| {
                AppError::new(format!(
                    "{error}; bozuk yapılandırma da yedeklenemedi: {rename_error}"
                ))
            })?;
            eprintln!(
                "Geçersiz yapılandırma {:?} konumuna taşındı: {error}",
                invalid_path
            );
            write_settings(&config_path, &defaults)?;
            Ok((defaults, config_path))
        }
    }
}

fn ensure_settings_caller(window: &WebviewWindow) -> AppResult<()> {
    if window.label() == SETTINGS_WINDOW_LABEL {
        Ok(())
    } else {
        Err(AppError::new(
            "Bu komut yalnızca yerel ayarlar penceresine açıktır",
        ))
    }
}

fn create_settings_window(app: &AppHandle) -> AppResult<WebviewWindow> {
    if let Some(window) = app.get_webview_window(SETTINGS_WINDOW_LABEL) {
        return Ok(window);
    }

    let window = WebviewWindowBuilder::new(
        app,
        SETTINGS_WINDOW_LABEL,
        WebviewUrl::App("index.html".into()),
    )
    .title("PoE Wiki Tray — Ayarlar")
    .inner_size(680.0, 760.0)
    .min_inner_size(560.0, 680.0)
    .resizable(true)
    .visible(false)
    .focused(false)
    .build()
    .map_err(|error| AppError::context("Ayarlar penceresi oluşturulamadı", error))?;

    let event_window = window.clone();
    window.on_window_event(move |event| {
        if let WindowEvent::CloseRequested { api, .. } = event {
            api.prevent_close();
            if let Err(error) = event_window.hide() {
                eprintln!("Ayarlar penceresi gizlenemedi: {error}");
            }
        }
    });

    Ok(window)
}

fn show_settings_window(app: &AppHandle) -> AppResult<()> {
    let window = create_settings_window(app)?;
    if window.is_minimized().unwrap_or(false) {
        window
            .unminimize()
            .map_err(|error| AppError::context("Ayarlar penceresi geri yüklenemedi", error))?;
    }
    window
        .show()
        .map_err(|error| AppError::context("Ayarlar penceresi gösterilemedi", error))?;
    window
        .set_focus()
        .map_err(|error| AppError::context("Ayarlar penceresine odaklanılamadı", error))
}

fn active_monitor(window: &WebviewWindow) -> Option<Monitor> {
    window
        .cursor_position()
        .ok()
        .and_then(|cursor| window.monitor_from_point(cursor.x, cursor.y).ok().flatten())
        .or_else(|| window.current_monitor().ok().flatten())
        .or_else(|| window.primary_monitor().ok().flatten())
}

fn position_inside_work_area(x: i32, y: i32, monitor: &Monitor) -> bool {
    let area = monitor.work_area();
    let right = i64::from(area.position.x) + i64::from(area.size.width);
    let bottom = i64::from(area.position.y) + i64::from(area.size.height);
    i64::from(x) >= i64::from(area.position.x)
        && i64::from(x) < right
        && i64::from(y) >= i64::from(area.position.y)
        && i64::from(y) < bottom
}

/// İstenen fiziksel piksel boyutunu aktif monitörün çalışma alanına sığdırır.
fn apply_website_geometry(window: &WebviewWindow, settings: &AppSettings) -> AppResult<()> {
    let Some(monitor) = active_monitor(window) else {
        window
            .center()
            .map_err(|error| AppError::context("Pencere ortalanamadı", error))?;
        return Ok(());
    };

    let area = monitor.work_area();
    // Başlık çubuğu ve pencere kenarları için küçük bir pay bırakılır.
    let maximum_width = area.size.width.saturating_sub(24).max(1);
    let maximum_height = area.size.height.saturating_sub(56).max(1);
    let width = settings.window_width.min(maximum_width);
    let height = settings.window_height.min(maximum_height);

    window
        .set_size(PhysicalSize::new(width, height))
        .map_err(|error| AppError::context("Web sitesi penceresi boyutlandırılamadı", error))?;

    let outer_size = window
        .outer_size()
        .unwrap_or_else(|_| PhysicalSize::new(width, height));
    let min_x = area.position.x;
    let min_y = area.position.y;
    let max_x = (i64::from(area.position.x) + i64::from(area.size.width)
        - i64::from(outer_size.width))
    .max(i64::from(min_x)) as i32;
    let max_y = (i64::from(area.position.y) + i64::from(area.size.height)
        - i64::from(outer_size.height))
    .max(i64::from(min_y)) as i32;

    let centered_x = min_x + (max_x - min_x) / 2;
    let centered_y = min_y + (max_y - min_y) / 2;
    let (x, y) = match (settings.window_x, settings.window_y) {
        (Some(saved_x), Some(saved_y)) if position_inside_work_area(saved_x, saved_y, &monitor) => {
            (saved_x.clamp(min_x, max_x), saved_y.clamp(min_y, max_y))
        }
        _ => (centered_x, centered_y),
    };

    window
        .set_position(PhysicalPosition::new(x, y))
        .map_err(|error| AppError::context("Web sitesi penceresi konumlandırılamadı", error))
}

fn save_window_position(app: &AppHandle, position: PhysicalPosition<i32>) -> AppResult<()> {
    let state = app.state::<AppState>();
    let snapshot = {
        let mut settings = state
            .settings
            .lock()
            .map_err(|_| AppError::new("Yapılandırma kilidi beklenmedik şekilde bozuldu"))?;
        settings.window_x = Some(position.x);
        settings.window_y = Some(position.y);
        settings.clone()
    };
    write_settings(&state.config_path, &snapshot)
}

fn create_website_window(app: &AppHandle, settings: &AppSettings) -> AppResult<WebviewWindow> {
    let url = Url::parse(&settings.website_url)
        .map_err(|error| AppError::context("Web sitesi URL'si açılamadı", error))?;

    let window = WebviewWindowBuilder::new(app, WEBSITE_WINDOW_LABEL, WebviewUrl::External(url))
        .title("PoE Wiki")
        .inner_size(settings.window_width as f64, settings.window_height as f64)
        .always_on_top(settings.always_on_top)
        .prevent_overflow()
        .visible(false)
        .focused(false)
        .devtools(false)
        // Uzak içerik yeni ve yönetilmeyen WebView pencereleri oluşturamaz.
        .on_new_window(|_, _| tauri::webview::NewWindowResponse::Deny)
        // HTTPS dışındaki üst seviye navigasyonları engeller.
        .on_navigation(|candidate| candidate.scheme() == "https")
        // Uzak sayfanın doğrudan dosya indirmesine izin verilmez.
        .on_download(|_, _| false)
        .build()
        .map_err(|error| AppError::context("Web sitesi WebView penceresi oluşturulamadı", error))?;

    let event_window = window.clone();
    let event_app = app.clone();
    window.on_window_event(move |event| match event {
        WindowEvent::CloseRequested { api, .. } => {
            api.prevent_close();
            if let Err(error) = event_window.hide() {
                eprintln!("Web sitesi penceresi gizlenemedi: {error}");
            }
        }
        WindowEvent::Moved(position) => {
            if let Err(error) = save_window_position(&event_app, *position) {
                eprintln!("Pencere konumu kaydedilemedi: {error}");
            }
        }
        _ => {}
    });

    Ok(window)
}

fn show_website_window(app: &AppHandle) -> AppResult<()> {
    let state = app.state::<AppState>();
    let _operation = state
        .window_operation
        .lock()
        .map_err(|_| AppError::new("Pencere işlem kilidi beklenmedik şekilde bozuldu"))?;
    let settings = state.settings()?;
    let window = match app.get_webview_window(WEBSITE_WINDOW_LABEL) {
        Some(window) => window,
        None => create_website_window(app, &settings)?,
    };

    window
        .set_always_on_top(settings.always_on_top)
        .map_err(|error| AppError::context("Always-on-top ayarı uygulanamadı", error))?;
    if window.is_minimized().unwrap_or(false) {
        window
            .unminimize()
            .map_err(|error| AppError::context("Web sitesi penceresi geri yüklenemedi", error))?;
    }
    apply_website_geometry(&window, &settings)?;
    window
        .show()
        .map_err(|error| AppError::context("Web sitesi penceresi gösterilemedi", error))?;
    window
        .set_focus()
        .map_err(|error| AppError::context("Web sitesi penceresine odaklanılamadı", error))
}

fn hide_website_window(app: &AppHandle) -> AppResult<()> {
    if let Some(window) = app.get_webview_window(WEBSITE_WINDOW_LABEL) {
        window
            .hide()
            .map_err(|error| AppError::context("Web sitesi penceresi gizlenemedi", error))?;
    }
    Ok(())
}

fn toggle_website_window(app: &AppHandle) -> AppResult<()> {
    if let Some(window) = app.get_webview_window(WEBSITE_WINDOW_LABEL) {
        let is_visible = window.is_visible().unwrap_or(false);
        let is_minimized = window.is_minimized().unwrap_or(false);
        if is_visible && !is_minimized {
            return hide_website_window(app);
        }
    }
    show_website_window(app)
}

/// Tray ve global-shortcut callback'lerinde WebView oluşturmak yerine işi async runtime'a taşır.
/// Bu ayrım özellikle Windows'ta WebView2 oluşturulurken event-loop deadlock'unu önler.
fn schedule_website_action(app: AppHandle, action: WebsiteAction) {
    tauri::async_runtime::spawn(async move {
        let result = match action {
            WebsiteAction::Show => show_website_window(&app),
            WebsiteAction::Hide => hide_website_window(&app),
            WebsiteAction::Toggle => toggle_website_window(&app),
        };
        if let Err(error) = result {
            eprintln!("Pencere işlemi başarısız: {error}");
        }
    });
}

fn register_configured_shortcut(app: &AppHandle) -> AppResult<()> {
    let shortcut = app.state::<AppState>().settings()?.toggle_shortcut;
    app.global_shortcut()
        .register(shortcut.as_str())
        .map_err(|error| AppError::context("Global kısayol kaydedilemedi", error))
}

fn replace_shortcut(app: &AppHandle, old: &str, new: &str) -> AppResult<()> {
    if old == new {
        return Ok(());
    }

    app.global_shortcut()
        .unregister(old)
        .map_err(|error| AppError::context("Eski global kısayol kaldırılamadı", error))?;

    if let Err(error) = app.global_shortcut().register(new) {
        if let Err(rollback_error) = app.global_shortcut().register(old) {
            return Err(AppError::new(format!(
                "Yeni kısayol kaydedilemedi ({error}); eski kısayol da geri yüklenemedi ({rollback_error})"
            )));
        }
        return Err(AppError::context(
            "Yeni kısayol kaydedilemedi; başka bir uygulama kullanıyor olabilir",
            error,
        ));
    }

    Ok(())
}

fn setup_tray(app: &App) -> AppResult<()> {
    let show = MenuItem::with_id(app, "show", "Pencereyi Aç", true, None::<&str>)
        .map_err(|error| AppError::context("Tray menüsü oluşturulamadı", error))?;
    let hide = MenuItem::with_id(app, "hide", "Pencereyi Gizle", true, None::<&str>)
        .map_err(|error| AppError::context("Tray menüsü oluşturulamadı", error))?;
    let settings = MenuItem::with_id(app, "settings", "Ayarlar", true, None::<&str>)
        .map_err(|error| AppError::context("Tray menüsü oluşturulamadı", error))?;
    let separator = PredefinedMenuItem::separator(app)
        .map_err(|error| AppError::context("Tray ayırıcısı oluşturulamadı", error))?;
    let quit = MenuItem::with_id(app, "quit", "Uygulamadan Çık", true, None::<&str>)
        .map_err(|error| AppError::context("Tray menüsü oluşturulamadı", error))?;
    let menu = Menu::with_items(app, &[&show, &hide, &settings, &separator, &quit])
        .map_err(|error| AppError::context("Tray menüsü oluşturulamadı", error))?;

    let icon = app
        .default_window_icon()
        .cloned()
        .ok_or_else(|| AppError::new("Paketlenmiş uygulama ikonu bulunamadı"))?;

    TrayIconBuilder::with_id("main-tray")
        .icon(icon)
        .icon_as_template(true)
        .tooltip("PoE Wiki Tray")
        .menu(&menu)
        .show_menu_on_left_click(true)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "show" => schedule_website_action(app.clone(), WebsiteAction::Show),
            "hide" => schedule_website_action(app.clone(), WebsiteAction::Hide),
            "settings" => {
                if let Err(error) = show_settings_window(app) {
                    eprintln!("Ayarlar açılamadı: {error}");
                }
            }
            "quit" => {
                app.state::<AppState>()
                    .quitting
                    .store(true, Ordering::SeqCst);
                app.exit(0);
            }
            _ => {}
        })
        .build(app)
        .map_err(|error| AppError::context("System tray ikonu oluşturulamadı", error))?;

    Ok(())
}

fn setup_application(app: &mut App) -> AppResult<()> {
    let (settings, config_path) = load_settings(app.handle())?;
    app.manage(AppState::new(settings, config_path));

    #[cfg(target_os = "macos")]
    app.set_activation_policy(tauri::ActivationPolicy::Accessory);

    // Gizli yerel pencere cursor/monitor sorguları için de güvenli bir referans sağlar.
    create_settings_window(app.handle())?;
    setup_tray(app)?;
    register_configured_shortcut(app.handle())?;

    Ok(())
}

#[tauri::command]
fn get_settings(window: WebviewWindow, state: State<'_, AppState>) -> Result<AppSettings, String> {
    ensure_settings_caller(&window).map_err(|error| error.to_string())?;
    state.settings().map_err(|error| error.to_string())
}

#[tauri::command]
async fn save_settings(
    window: WebviewWindow,
    app: AppHandle,
    state: State<'_, AppState>,
    settings: SettingsInput,
) -> Result<AppSettings, String> {
    ensure_settings_caller(&window).map_err(|error| error.to_string())?;

    let old_settings = state.settings().map_err(|error| error.to_string())?;
    let new_settings =
        input_to_settings(settings, &old_settings).map_err(|error| error.to_string())?;

    replace_shortcut(
        &app,
        &old_settings.toggle_shortcut,
        &new_settings.toggle_shortcut,
    )
    .map_err(|error| error.to_string())?;

    let persist_result = state
        .settings
        .lock()
        .map_err(|_| AppError::new("Yapılandırma kilidi beklenmedik şekilde bozuldu"))
        .and_then(|mut current| {
            write_settings(&state.config_path, &new_settings)?;
            *current = new_settings.clone();
            Ok(())
        });

    if let Err(error) = persist_result {
        let _ = replace_shortcut(
            &app,
            &new_settings.toggle_shortcut,
            &old_settings.toggle_shortcut,
        );
        return Err(error.to_string());
    }

    if let Some(website_window) = app.get_webview_window(WEBSITE_WINDOW_LABEL) {
        website_window
            .set_always_on_top(new_settings.always_on_top)
            .map_err(|error| format!("Always-on-top ayarı uygulanamadı: {error}"))?;

        if old_settings.website_url != new_settings.website_url {
            let url = Url::parse(&new_settings.website_url)
                .map_err(|error| format!("Yeni URL açılamadı: {error}"))?;
            website_window
                .navigate(url)
                .map_err(|error| format!("WebView yeni adrese yönlendirilemedi: {error}"))?;
        }

        if website_window.is_visible().unwrap_or(false) {
            apply_website_geometry(&website_window, &new_settings)
                .map_err(|error| error.to_string())?;
        }
    }

    Ok(new_settings)
}

#[tauri::command]
async fn open_website(window: WebviewWindow, app: AppHandle) -> Result<(), String> {
    ensure_settings_caller(&window).map_err(|error| error.to_string())?;
    // Async command worker'ı üzerinde oluşturmak Windows WebView2 deadlock'unu önler.
    show_website_window(&app).map_err(|error| error.to_string())
}

pub fn run() {
    let global_shortcut_plugin = tauri_plugin_global_shortcut::Builder::new()
        .with_handler(|app, _shortcut, event| {
            if event.state() == ShortcutState::Pressed {
                schedule_website_action(app.clone(), WebsiteAction::Toggle);
            }
        })
        .build();

    let builder = tauri::Builder::default()
        // Resmi single-instance eklentisi ilk sırada olmalıdır.
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            schedule_website_action(app.clone(), WebsiteAction::Show);
        }))
        .plugin(global_shortcut_plugin)
        .invoke_handler(tauri::generate_handler![
            get_settings,
            save_settings,
            open_website
        ])
        .setup(|app| setup_application(app).map_err(Into::into));

    let app = builder
        .build(tauri::generate_context!())
        .expect("Tauri uygulaması başlatılamadı");

    app.run(|app, event| {
        if let RunEvent::ExitRequested { api, .. } = event {
            let quitting = app
                .try_state::<AppState>()
                .map(|state| state.quitting.load(Ordering::SeqCst))
                .unwrap_or(false);
            if !quitting {
                api.prevent_exit();
                let _ = hide_website_window(app);
                if let Some(settings) = app.get_webview_window(SETTINGS_WINDOW_LABEL) {
                    let _ = settings.hide();
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn valid_settings() -> AppSettings {
        AppSettings {
            website_url: "https://poe-wiki.gurer.me".to_owned(),
            window_width: 1920,
            window_height: 1080,
            always_on_top: true,
            toggle_shortcut: "CommandOrControl+Shift+Space".to_owned(),
            window_x: None,
            window_y: None,
        }
    }

    #[test]
    fn accepts_the_default_configuration() {
        assert!(validate_settings(valid_settings()).is_ok());
    }

    #[test]
    fn rejects_non_https_urls() {
        let mut settings = valid_settings();
        settings.website_url = "http://example.test".to_owned();

        let error = validate_settings(settings).expect_err("HTTP URL kabul edilmemelidir");
        assert!(error.to_string().contains("HTTPS"));
    }

    #[test]
    fn rejects_shortcuts_without_a_modifier() {
        let mut settings = valid_settings();
        settings.toggle_shortcut = "Space".to_owned();

        let error = validate_settings(settings).expect_err("Tek tuş kabul edilmemelidir");
        assert!(error.to_string().contains("değiştirici"));
    }

    #[test]
    fn settings_input_preserves_the_saved_position() {
        let mut current = valid_settings();
        current.window_x = Some(120);
        current.window_y = Some(240);
        let input = SettingsInput {
            website_url: current.website_url.clone(),
            window_width: 1280,
            window_height: 720,
            always_on_top: false,
            toggle_shortcut: current.toggle_shortcut.clone(),
        };

        let updated = input_to_settings(input, &current).expect("Ayarlar geçerli olmalıdır");
        assert_eq!(updated.window_x, Some(120));
        assert_eq!(updated.window_y, Some(240));
    }
}
