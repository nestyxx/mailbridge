//! MailBridge : fine coque Tauri au-dessus de `mailbridge-core`.
//! Chaque commande est transmise au moteur ; les erreurs sont renvoyées en simples chaînes pour l'interface.

use std::path::PathBuf;
use std::sync::Arc;

use mailbridge_core::engine::{ConnectState, Engine, EngineConfig, ListenerStatus, M365Data, ProfileSecrets, Settings};
use mailbridge_core::model::{Account, MessageRecord, Profile};
use serde::Serialize;
use tauri::{
    menu::{CheckMenuItem, Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Manager, State, WindowEvent,
};
use tauri_plugin_autostart::MacosLauncher;
use tauri_plugin_notification::NotificationExt;
use tauri_plugin_opener::OpenerExt;

type Eng<'a> = State<'a, Arc<Engine>>;
type R<T> = Result<T, String>;

/// Argument ajouté par l'entrée de démarrage automatique : l'application démarre cachée dans la zone de notification.
const ARG_HIDDEN: &str = "--hidden";

fn show_window(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}

fn err<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
}

// ------------------------------------------------------------------------------------------------ vues

#[derive(Serialize)]
struct AccountView {
    account: Account,
    m365: Option<M365Data>,
    connected: bool,
}

#[derive(Serialize)]
struct CaStatus {
    path: String,
    installed_user: bool,
    installed_machine: bool,
}

// ------------------------------------------------------------------------------------------------ commandes

#[tauri::command]
fn get_settings(e: Eng) -> R<Settings> {
    e.settings().map_err(err)
}

#[tauri::command]
async fn save_settings(e: Eng<'_>, settings: Settings) -> R<Vec<ListenerStatus>> {
    e.save_settings(settings).await.map_err(err)
}

#[tauri::command]
fn listeners(e: Eng) -> Vec<ListenerStatus> {
    e.listeners()
}

#[tauri::command]
fn list_profiles(e: Eng) -> R<Vec<Profile>> {
    e.store.list_profiles().map_err(err)
}

#[tauri::command]
fn save_profile(e: Eng, profile: Profile, secrets: ProfileSecrets) -> R<Profile> {
    e.save_profile(profile, secrets).map_err(err)
}

#[tauri::command]
fn delete_profile(e: Eng, id: String) -> R<()> {
    e.delete_profile(&id).map_err(err)
}

#[tauri::command]
fn local_password(e: Eng, id: String) -> Option<String> {
    e.local_password(&id)
}

#[tauri::command]
fn set_local_password(e: Eng, id: String, password: String) -> R<()> {
    e.set_local_password(&id, &password).map_err(err)
}

#[tauri::command]
fn regenerate_local_password(e: Eng, id: String) -> R<String> {
    e.regenerate_local_password(&id).map_err(err)
}

#[tauri::command]
fn test_profile(e: Eng, id: String, to: String) -> R<i64> {
    e.enqueue_test(&id, &to).map_err(err)
}

#[tauri::command]
async fn list_accounts(e: Eng<'_>) -> R<Vec<AccountView>> {
    let mut out = vec![];
    for account in e.store.list_accounts().map_err(err)? {
        let m365 = serde_json::from_value::<M365Data>(account.data.clone()).ok();
        let connected = if account.kind == "m365" { e.account_connected(&account.id).await } else { true };
        out.push(AccountView { account, m365, connected });
    }
    Ok(out)
}

/// Ouvre le navigateur système sur la page de connexion Microsoft et renvoie l'identifiant de tentative à interroger.
#[tauri::command]
async fn connect_m365(app: AppHandle, e: Eng<'_>) -> R<String> {
    let engine: Arc<Engine> = e.inner().clone();
    let (attempt, url) = engine.connect_m365_begin().await.map_err(err)?;
    app.opener().open_url(url, None::<&str>).map_err(err)?;
    Ok(attempt)
}

#[tauri::command]
fn connect_state(e: Eng, attempt: String) -> Option<ConnectState> {
    e.connect_state(&attempt)
}

#[tauri::command]
async fn add_mailbox(e: Eng<'_>, account_id: String, address: String) -> R<()> {
    e.add_mailbox(&account_id, &address).await.map_err(err)
}

#[tauri::command]
fn remove_mailbox(e: Eng, account_id: String, address: String) -> R<()> {
    e.remove_mailbox(&account_id, &address).map_err(err)
}

#[tauri::command]
async fn probe_mailbox(e: Eng<'_>, account_id: String, address: String) -> R<()> {
    e.probe_mailbox(&account_id, &address).await.map_err(err)
}

#[tauri::command]
async fn send_mailbox_test(e: Eng<'_>, account_id: String, mailbox: String, to: String) -> R<()> {
    e.send_mailbox_test(&account_id, &mailbox, &to).await.map_err(err)
}

#[tauri::command]
fn disconnect_account(e: Eng, id: String) -> R<()> {
    e.disconnect_account(&id).map_err(err)
}

#[tauri::command]
fn list_messages(e: Eng, profile_id: Option<String>, text: Option<String>, limit: Option<i64>) -> R<Vec<MessageRecord>> {
    e.store.list_messages(profile_id.as_deref(), text.as_deref(), limit.unwrap_or(500)).map_err(err)
}

#[tauri::command]
fn resend(e: Eng, id: i64) -> R<()> {
    e.resend(id).map_err(err)
}

#[tauri::command]
fn redo_copy(e: Eng, id: i64) -> R<()> {
    e.redo_copy(id).map_err(err)
}

#[tauri::command]
async fn brevo_status(e: Eng<'_>, id: i64) -> R<Option<String>> {
    e.refresh_brevo_status(id).await.map_err(err)
}

/// Enregistre le message brut tel qu'il a été reçu de Sage (et envoyé) dans un fichier .eml du dossier Téléchargements.
#[tauri::command]
fn save_eml(app: AppHandle, e: Eng, id: i64) -> R<String> {
    let raw = e.store.raw_message(id).map_err(err)?.ok_or("Le contenu de ce message a été purgé (voir le réglage de conservation).")?;
    let dir = app.path().download_dir().map_err(err)?;
    let path = dir.join(format!("mailbridge-message-{id}.eml"));
    std::fs::write(&path, raw).map_err(err)?;
    Ok(path.display().to_string())
}

/// Écrit l'historique en CSV dans le dossier Téléchargements et renvoie le chemin du fichier.
#[tauri::command]
fn export_csv(app: AppHandle, e: Eng, profile_id: Option<String>, text: Option<String>) -> R<String> {
    let csv = e.history_csv(profile_id.as_deref(), text.as_deref()).map_err(err)?;
    let dir = app.path().download_dir().map_err(err)?;
    let name = format!("mailbridge-history-{}.csv", mailbridge_core::time::iso(now()).replace(':', "-"));
    let path = dir.join(name);
    std::fs::write(&path, csv).map_err(err)?;
    Ok(path.display().to_string())
}

fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

/// Pourquoi les statuts de distribution Brevo ne peuvent pas être rafraîchis (IP non autorisée, clé invalide…), le cas échéant.
#[tauri::command]
fn brevo_error(e: Eng) -> Option<String> {
    e.brevo_error()
}

#[tauri::command]
fn paused(e: Eng) -> bool {
    e.paused()
}

#[tauri::command]
fn set_paused(app: AppHandle, e: Eng, on: bool) -> R<()> {
    e.set_paused(on).map_err(err)?;
    sync_pause_item(&app);
    Ok(())
}

/// Écrit les profils et les réglages (sans secrets) en JSON dans le dossier Téléchargements et renvoie le chemin du fichier.
#[tauri::command]
fn export_config(app: AppHandle, e: Eng) -> R<String> {
    let json = e.export_config().map_err(err)?;
    let dir = app.path().download_dir().map_err(err)?;
    let path = dir.join(format!("mailbridge-config-{}.json", mailbridge_core::time::iso(now()).replace(':', "-")));
    std::fs::write(&path, json).map_err(err)?;
    Ok(path.display().to_string())
}

/// Importe un fichier de configuration écrit par `export_config`.
#[tauri::command]
async fn import_config(e: Eng<'_>, path: String) -> R<mailbridge_core::engine::ImportReport> {
    let json = std::fs::read_to_string(&path).map_err(err)?;
    e.import_config(&json).await.map_err(err)
}

/// « Tester la connexion » du profil tel que saisi dans le formulaire : s'authentifie auprès du transport et vérifie la boîte d'archivage.
#[tauri::command]
async fn test_transport(e: Eng<'_>, profile: Profile, secrets: ProfileSecrets) -> R<Vec<mailbridge_core::engine::CheckResult>> {
    Ok(e.test_transport(profile, secrets).await)
}

#[tauri::command]
fn network_info(e: Eng) -> mailbridge_core::engine::NetworkInfo {
    e.network_info()
}

/// Copie l'autorité de certification utilisée dans le dossier Téléchargements (à installer sur les autres ordinateurs).
#[tauri::command]
fn export_ca(app: AppHandle, e: Eng) -> R<String> {
    let dir = app.path().download_dir().map_err(err)?;
    e.export_ca(&dir).map(|p| p.display().to_string()).map_err(err)
}

/// Heure Unix de la dernière connexion locale réussie d'un profil (Sage qui se connecte), s'il y en a une.
#[tauri::command]
fn last_login(e: Eng, id: String) -> Option<i64> {
    e.last_login(&id)
}

#[tauri::command]
fn diag_lines(e: Eng) -> Vec<String> {
    e.diag.lines()
}

#[tauri::command]
fn diag_enabled(e: Eng) -> bool {
    e.diag.enabled()
}

#[tauri::command]
fn set_diag(e: Eng, on: bool) {
    e.diag.set_enabled(on);
}

#[tauri::command]
fn clear_diag(e: Eng) {
    e.diag.clear();
}

#[tauri::command]
fn ca_status(e: Eng) -> CaStatus {
    let (installed_user, installed_machine) = e.ca_installed();
    CaStatus { path: e.ca_path().display().to_string(), installed_user, installed_machine }
}

#[tauri::command]
async fn install_ca(e: Eng<'_>, machine: bool) -> R<()> {
    let engine: Arc<Engine> = e.inner().clone();
    tauri::async_runtime::spawn_blocking(move || engine.install_ca(machine)).await.map_err(err)?.map_err(err)
}

// ------------------------------------------------------------------------------------------------ exécution

/// Dossier de données : `MAILBRIDGE_DATA_DIR` remplace celui par défaut (instance isolée pour les captures et les tests).
fn data_dir(app: &tauri::App) -> PathBuf {
    std::env::var_os("MAILBRIDGE_DATA_DIR").map(PathBuf::from).unwrap_or_else(|| app.path().app_data_dir().expect("app data dir"))
}

#[cfg(windows)]
fn secret_store() -> Arc<dyn mailbridge_core::secrets::SecretStore> {
    // L'instance isolée garde ses secrets en mémoire pour ne jamais toucher aux vraies entrées du Gestionnaire d'identifiants.
    if std::env::var_os("MAILBRIDGE_DATA_DIR").is_some() {
        return Arc::new(mailbridge_core::secrets::MemorySecrets::default());
    }
    Arc::new(mailbridge_core::secrets::KeyringSecrets::new("MailBridge"))
}

#[cfg(not(windows))]
fn secret_store() -> Arc<dyn mailbridge_core::secrets::SecretStore> {
    Arc::new(mailbridge_core::secrets::MemorySecrets::default())
}

/// L'entrée « pause » du menu de la zone de notification, gardée pour suivre l'état réel (l'interface a son propre bouton de pause).
struct PauseItem(CheckMenuItem<tauri::Wry>);

fn sync_pause_item(app: &AppHandle) {
    if let (Some(item), Some(engine)) = (app.try_state::<PauseItem>(), app.try_state::<Arc<Engine>>()) {
        let _ = item.0.set_checked(engine.paused());
    }
}

/// L'icône de l'application avec une pastille rouge en bas à droite (quelque chose demande de l'attention).
fn icon_with_dot(base: &tauri::image::Image<'_>, count: usize) -> tauri::image::Image<'static> {
    // Chiffres en bitmap 3x5 (un bit par pixel, ligne par ligne) : de quoi lire « 1 » à « 9 » sur une icône de 16 à 32 px.
    const DIGITS: [[u8; 5]; 10] = [[7, 5, 5, 5, 7], [2, 6, 2, 2, 7], [7, 1, 7, 4, 7], [7, 1, 7, 1, 7], [5, 5, 7, 1, 1], [7, 4, 7, 1, 7], [7, 4, 7, 5, 7], [7, 1, 1, 1, 1], [7, 5, 7, 5, 7], [7, 5, 7, 1, 7]];
    let (w, h) = (base.width(), base.height());
    let mut px = base.rgba().to_vec();
    let r = w as f32 * 0.30;
    let (cx, cy) = (w as f32 - r - 1.0, h as f32 - r - 1.0);
    for y in 0..h {
        for x in 0..w {
            let d = ((x as f32 + 0.5 - cx).powi(2) + (y as f32 + 0.5 - cy).powi(2)).sqrt();
            let i = ((y * w + x) * 4) as usize;
            if d <= r {
                px[i..i + 4].copy_from_slice(&[0xE1, 0x1D, 0x48, 0xFF]);
            } else if d <= r + 1.5 {
                px[i..i + 4].copy_from_slice(&[0xFF, 0xFF, 0xFF, 0xFF]);
            }
        }
    }
    // Le nombre dans la pastille (« 9 » à partir de neuf ; un « + » sans barre est illisible à cette taille).
    let glyph = DIGITS[count.min(9)];
    let scale = ((r * 2.0 / 7.0).floor() as u32).max(1);
    let (gw, gh) = (3 * scale, 5 * scale);
    let (ox, oy) = ((cx - gw as f32 / 2.0).round() as i64, (cy - gh as f32 / 2.0).round() as i64);
    for (row, bits) in glyph.iter().enumerate() {
        for col in 0..3u32 {
            if bits & (4 >> col) == 0 {
                continue;
            }
            for dy in 0..scale {
                for dx in 0..scale {
                    let (x, y) = (ox + (col * scale + dx) as i64, oy + (row as u32 * scale + dy) as i64);
                    if x >= 0 && y >= 0 && (x as u32) < w && (y as u32) < h {
                        let i = ((y as u32 * w + x as u32) * 4) as usize;
                        px[i..i + 4].copy_from_slice(&[0xFF, 0xFF, 0xFF, 0xFF]);
                    }
                }
            }
        }
    }
    tauri::image::Image::new_owned(px, w, h)
}

/// Veille en arrière-plan : notification Windows pour chaque nouvel échec (si activée), et une zone de notification qui dit ce qui se passe :
/// infobulle, pastille rouge sur l'icône quand quelque chose a échoué, entrée de pause tenue à jour.
/// Les échecs sont annoncés une fois (la base s'en souvient), de nouveau si l'utilisateur réessaie et que cela échoue encore.
fn watch_failures(app: AppHandle) {
    std::thread::spawn(move || {
        let mut shown: usize = 0;
        loop {
            std::thread::sleep(std::time::Duration::from_secs(10));
            let Some(engine) = app.try_state::<Arc<Engine>>() else { continue };
            let notify = engine.settings().map(|s| s.notify_failures).unwrap_or(true);
            let failures = engine.take_failures();
            if notify && failures.len() == 1 {
                let m = &failures[0];
                let why = m.transport_error.clone().or_else(|| m.copy_error.clone()).unwrap_or_default();
                let what = if m.transport_error.is_some() { "envoi impossible" } else { "copie non archivée" };
                let to = m.recipients.first().cloned().unwrap_or_default();
                let _ = app.notification().builder().title(format!("MailBridge : {what}")).body(format!("{} → {to}\n{why}", if m.subject.is_empty() { "(sans objet)" } else { &m.subject })).show();
            } else if notify && failures.len() > 1 {
                let _ = app.notification().builder().title("MailBridge : des envois ont échoué").body(format!("{} messages à vérifier dans l'historique.", failures.len())).show();
            }
            if notify {
                for a in engine.quota_alerts() {
                    let (title, body) = if a.reached {
                        ("MailBridge : limite d'envois atteinte".to_string(), format!("Profil « {} » : {} messages sur {} en 24 h. Les suivants attendent et partiront seuls dès qu'une place se libère.", a.profile, a.used, a.limit))
                    } else {
                        ("MailBridge : limite d'envois bientôt atteinte".to_string(), format!("Profil « {} » : {} messages sur {} en 24 h.", a.profile, a.used, a.limit))
                    };
                    let _ = app.notification().builder().title(title).body(body).show();
                }
            }
            {
                use chrono::{Local, Timelike};
                let now = Local::now();
                if let Some(d) = engine.summary_due(now.hour(), &now.format("%Y-%m-%d").to_string()) {
                    let mut parts = vec![format!("{} envoyé(s)", d.sent)];
                    if d.failed > 0 {
                        parts.push(format!("{} échec(s)", d.failed));
                    }
                    if d.copy_failed > 0 {
                        parts.push(format!("{} copie(s) non archivée(s)", d.copy_failed));
                    }
                    if d.bounced > 0 {
                        parts.push(format!("{} rebond(s)", d.bounced));
                    }
                    if d.queued > 0 {
                        parts.push(format!("{} en attente", d.queued));
                    }
                    let _ = app.notification().builder().title("MailBridge : résumé des dernières 24 h").body(parts.join(", ")).show();
                }
            }
            let bad = engine
                .store
                .list_messages(None, None, 200)
                .map(|v| {
                    v.iter()
                        .filter(|m| m.transport_status == mailbridge_core::model::TransportStatus::Failed || (m.transport_status == mailbridge_core::model::TransportStatus::Sent && m.copy_status == mailbridge_core::model::CopyStatus::Failed))
                        .count()
                })
                .unwrap_or(0);
            let up = engine.listeners().iter().any(|l| l.address.is_some());
            sync_pause_item(&app);
            if let Some(tray) = app.tray_by_id("main") {
                let mut state = if up { "serveur actif".to_string() } else { "serveur arrêté".to_string() };
                if engine.paused() {
                    state.push_str(", envois en pause");
                }
                let tip = if bad > 0 { format!("MailBridge — {state} — {bad} échec(s) à vérifier") } else { format!("MailBridge — {state}") };
                let _ = tray.set_tooltip(Some(tip));
                if bad != shown {
                    shown = bad;
                    if let Some(base) = app.default_window_icon() {
                        let _ = tray.set_icon(Some(if bad > 0 { icon_with_dot(base, bad) } else { base.clone() }));
                    }
                }
            }
        }
    });
}

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _, _| show_window(app)))
        .plugin(tauri_plugin_autostart::init(MacosLauncher::LaunchAgent, Some(vec![ARG_HIDDEN])))
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            let cfg = EngineConfig::new(data_dir(app), secret_store());
            let engine = tauri::async_runtime::block_on(Engine::start(cfg)).map_err(|e| e.to_string())?;
            app.manage(engine);

            let open = MenuItem::with_id(app, "open", "Ouvrir MailBridge", true, None::<&str>)?;
            let pause = CheckMenuItem::with_id(app, "pause", "Mettre les envois en pause", true, app.state::<Arc<Engine>>().paused(), None::<&str>)?;
            let quit = MenuItem::with_id(app, "quit", "Quitter", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&open, &pause, &quit])?;
            app.manage(PauseItem(pause));
            TrayIconBuilder::with_id("main")
                .icon(app.default_window_icon().cloned().expect("window icon"))
                .tooltip("MailBridge")
                .menu(&menu)
                .show_menu_on_left_click(false)
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "open" => show_window(app),
                    "pause" => {
                        let engine = app.state::<Arc<Engine>>();
                        let _ = engine.set_paused(!engine.paused());
                        sync_pause_item(app);
                    }
                    "quit" => app.exit(0),
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event {
                        show_window(tray.app_handle());
                    }
                })
                .build(app)?;
            watch_failures(app.handle().clone());
            if std::env::args().any(|a| a == ARG_HIDDEN) {
                if let Some(w) = app.get_webview_window("main") {
                    let _ = w.hide();
                }
            }
            Ok(())
        })
        // Fermer la fenêtre ne fait que la cacher : le serveur SMTP local doit continuer de tourner.
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                let _ = window.hide();
            }
        })
        .invoke_handler(tauri::generate_handler![
            get_settings, save_settings, listeners, list_profiles, save_profile, delete_profile, local_password, set_local_password, regenerate_local_password, test_profile,
            list_accounts, connect_m365, connect_state, add_mailbox, remove_mailbox, probe_mailbox, send_mailbox_test, disconnect_account,
            list_messages, resend, redo_copy, brevo_status, brevo_error, last_login, save_eml, paused, set_paused, export_config, import_config, test_transport, network_info, export_ca, export_csv, diag_lines, diag_enabled, set_diag, clear_diag, ca_status, install_ca
        ])
        .run(tauri::generate_context!())
        .expect("erreur au lancement de MailBridge");
}

#[cfg(test)]
mod tests {
    use super::icon_with_dot;

    #[test]
    fn the_tray_badge_draws_for_any_count_and_size_without_panicking() {
        for size in [16u32, 24, 32, 64] {
            let base = tauri::image::Image::new_owned(vec![0x20; (size * size * 4) as usize], size, size);
            let one = icon_with_dot(&base, 1);
            let nine = icon_with_dot(&base, 9);
            assert_ne!(one.rgba(), base.rgba(), "badge drawn at {size}px");
            assert_ne!(one.rgba(), nine.rgba(), "the digit differs at {size}px");
            for n in [0usize, 2, 10, 500] {
                assert_eq!(icon_with_dot(&base, n).rgba().len(), base.rgba().len());
            }
        }
    }
}
