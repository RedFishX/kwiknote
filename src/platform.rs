//! Intégration au système : raccourci global, zone de notification, instance
//! unique, lancement au démarrage. Hors Windows, tout est neutre : cela permet
//! de développer et de tester l'interface ailleurs.

use std::sync::atomic::{AtomicBool, Ordering::SeqCst};

/// Demandes venues de l'extérieur de la fenêtre, lues par l'application.
#[derive(Default)]
pub struct Signals {
    toggle_quick: AtomicBool,
    capture: AtomicBool,
    show_full: AtomicBool,
    quit: AtomicBool,
}

impl Signals {
    pub fn take_toggle_quick(&self) -> bool {
        self.toggle_quick.swap(false, SeqCst)
    }
    pub fn take_capture(&self) -> bool {
        self.capture.swap(false, SeqCst)
    }
    pub fn take_show_full(&self) -> bool {
        self.show_full.swap(false, SeqCst)
    }
    pub fn take_quit(&self) -> bool {
        self.quit.swap(false, SeqCst)
    }
}

pub use imp::*;

/// Raccourcis globaux, dans l'ordre de `Platform::current`.
#[derive(Clone, Copy)]
pub enum Shortcut {
    Quick,
    Capture,
}

/// Ce que l'on demande à choisir dans la fenêtre de Windows.
#[derive(Clone, Copy, PartialEq)]
pub enum Pick {
    BackupFolder,
    FilesToImport,
}

pub enum Clip {
    Text(String),
    /// Largeur, hauteur et pixels RVBA.
    Image(u32, u32, Vec<u8>),
    Empty,
}

pub fn clipboard() -> Clip {
    let Ok(mut clipboard) = arboard::Clipboard::new() else { return Clip::Empty };
    if let Some(text) = clipboard.get_text().ok().filter(|t| !t.trim().is_empty()) {
        return Clip::Text(text);
    }
    match clipboard.get_image() {
        Ok(image) => Clip::Image(image.width as u32, image.height as u32, image.bytes.into_owned()),
        Err(_) => Clip::Empty,
    }
}

#[cfg(windows)]
mod imp {
    use super::{Pick, Shortcut, Signals};
    use crate::lang::{tr, trf};
    use eframe::egui;
    use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState, hotkey::HotKey};
    use std::path::PathBuf;
    use std::sync::{Arc, atomic::{AtomicU32, Ordering::SeqCst}};
    use tray_icon::menu::{Menu, MenuEvent, MenuItem};
    use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
    use windows_sys::Win32::Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, ERROR_INSUFFICIENT_BUFFER, GetLastError, HANDLE, POINT};
    use windows_sys::Win32::System::Threading::{
        CreateEventW, INFINITE, OpenEventW, SYNCHRONIZATION_SYNCHRONIZE, SetEvent, WaitForSingleObject,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetCursorPos, MB_ICONERROR, MessageBoxW,
    };
    use windows::ApplicationModel::{Activation::ActivationKind, AppInstance, StartupTask, StartupTaskState};
    use windows::core::h;
    use windows_sys::Win32::Storage::Packaging::Appx::GetCurrentPackageFullName;
    use winreg::{RegKey, enums::{HKEY_CURRENT_USER, KEY_READ, KEY_WRITE}};

    const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain([0]).collect()
    }

    /// Événement nommé partagé entre les lancements successifs.
    pub struct Instance(HANDLE);

    /// `None` si l'application tourne déjà : elle est alors ramenée à l'écran.
    pub fn single_instance() -> Option<Instance> {
        let name = wide("Local\\KwikNote.Show");
        // SAFETY: `name` est terminé par un zéro et vit pendant l'appel.
        unsafe {
            let event = CreateEventW(std::ptr::null(), 0, 0, name.as_ptr());
            if !event.is_null() && GetLastError() == ERROR_ALREADY_EXISTS {
                SetEvent(event);
                return None;
            }
            Some(Instance(event))
        }
    }

    pub fn fatal(message: &str) {
        let (text, title) = (wide(message), wide("KwikNote"));
        // SAFETY: chaînes terminées par un zéro, valides pendant l'appel.
        unsafe { MessageBoxW(std::ptr::null_mut(), text.as_ptr(), title.as_ptr(), MB_ICONERROR) };
    }

    pub fn data_dir() -> Option<PathBuf> {
        std::env::var_os("APPDATA").map(PathBuf::from)
    }

    /// Vrai pour la version du Microsoft Store, isolée par Windows ; faux pour l'exe portable.
    fn from_store() -> bool {
        let mut length = 0;
        // SAFETY: une longueur nulle autorise un tampon nul ; seul le code de retour compte.
        unsafe { GetCurrentPackageFullName(&mut length, std::ptr::null_mut()) == ERROR_INSUFFICIENT_BUFFER }
    }

    /// Dossier réservé à la version du Store. Windows redirigerait en cachette
    /// ce qu'elle écrirait dans `%APPDATA%`.
    pub fn store_dir() -> Result<Option<PathBuf>, String> {
        if !from_store() {
            return Ok(None);
        }
        let path = windows::Storage::ApplicationData::Current().and_then(|d| d.LocalFolder()).and_then(|f| f.Path());
        path.map(|p| Some(PathBuf::from(p.to_os_string()))).map_err(|e| trf!("App folder: {e}", "Dossier de l'application : {e}"))
    }

    /// Vrai si la version du Store est lancée par l'ouverture de session.
    /// Langue d'affichage de Windows.
    pub fn in_french() -> bool {
        const FRENCH: u16 = 0x0c;
        let language = unsafe { windows_sys::Win32::Globalization::GetUserDefaultUILanguage() };
        language & 0x3ff == FRENCH
    }

    pub fn started_with_windows() -> bool {
        let kind = || AppInstance::GetActivatedEventArgs()?.Kind();
        from_store() && kind().is_ok_and(|k| k == ActivationKind::StartupTask)
    }

    /// Tâche de démarrage déclarée dans le paquet du Store. Sur un fil à part :
    /// celui de l'interface ne doit pas attendre Windows en bloquant ses messages.
    fn startup_task(change: Option<bool>) -> windows::core::Result<StartupTaskState> {
        let task = move || {
            let task = StartupTask::GetAsync(h!("KwikNote"))?.join()?;
            match change {
                Some(true) => task.RequestEnableAsync()?.join(),
                Some(false) => task.Disable().and_then(|()| task.State()),
                None => task.State(),
            }
        };
        std::thread::spawn(task).join().unwrap_or_else(|_| Ok(StartupTaskState::Disabled))
    }

    fn is_on(state: StartupTaskState) -> bool {
        state == StartupTaskState::Enabled || state == StartupTaskState::EnabledByPolicy
    }

    pub fn system_font() -> Option<Vec<u8>> {
        let windows = std::env::var_os("WINDIR")?;
        std::fs::read(PathBuf::from(windows).join(r"Fonts\segoeui.ttf")).ok()
    }

    /// Ouvre la fenêtre de choix de Windows, sans bloquer l'app. `done` reçoit les chemins choisis.
    pub fn pick(window: &winit::window::Window, what: Pick, done: impl FnOnce(Vec<PathBuf>) + Send + 'static) {
        let dialog = rfd::FileDialog::new().set_parent(window);
        std::thread::spawn(move || {
            let chosen = match what {
                Pick::BackupFolder => {
                    dialog.set_title(tr("Backup folder", "Dossier de sauvegarde")).pick_folder().map(|p| vec![p])
                }
                Pick::FilesToImport => dialog
                    .set_title(tr("Import notes", "Importer des fiches"))
                    .add_filter(tr("Backups and text files", "Sauvegardes et textes"), &["db", "md", "txt"])
                    .pick_files(),
            };
            done(chosen.unwrap_or_default());
        });
    }

    /// Coins arrondis de Windows 11 ; sans effet sous Windows 10.
    pub fn round_corners(window: &winit::window::Window) {
        use winit::platform::windows::{CornerPreference, WindowExtWindows};
        window.set_corner_preference(CornerPreference::Round);
    }

    pub fn cursor_position() -> Option<(i32, i32)> {
        let mut p = POINT { x: 0, y: 0 };
        // SAFETY: `p` est un POINT valide.
        (unsafe { GetCursorPos(&mut p) } != 0).then_some((p.x, p.y))
    }

    pub fn open_folder(path: &std::path::Path) -> std::io::Result<()> {
        std::process::Command::new("explorer").arg(path).spawn().map(drop)
    }

    fn autostart_command() -> std::io::Result<String> {
        Ok(format!("\"{}\" --masque", std::env::current_exe()?.display()))
    }

    pub fn autostart() -> bool {
        if from_store() {
            return startup_task(None).is_ok_and(is_on);
        }
        RegKey::predef(HKEY_CURRENT_USER)
            .open_subkey(RUN_KEY)
            .and_then(|k| k.get_value::<String, _>("KwikNote"))
            .is_ok()
    }

    /// Reprend le lancement automatique réglé quand l'app s'appelait Mémo.
    pub fn migrate_autostart() {
        if from_store() {
            return;
        }
        let key = RegKey::predef(HKEY_CURRENT_USER).open_subkey_with_flags(RUN_KEY, KEY_READ | KEY_WRITE);
        if let Ok(key) = key {
            if key.get_value::<String, _>("Memo").is_ok() && set_autostart(true).is_ok() {
                let _ = key.delete_value("Memo");
            }
        }
    }

    /// Vrai si l'ancienne version, nommée Mémo, est ouverte.
    pub fn old_version_running() -> bool {
        let name = wide("Local\\MemoKnowledgeBase.Show");
        // SAFETY: `name` est terminé par un zéro et vit pendant l'appel.
        unsafe {
            let event = OpenEventW(SYNCHRONIZATION_SYNCHRONIZE, 0, name.as_ptr());
            if event.is_null() {
                return false;
            }
            CloseHandle(event);
            true
        }
    }

    pub fn set_autostart(on: bool) -> std::io::Result<()> {
        if from_store() {
            let state = startup_task(Some(on)).map_err(std::io::Error::other)?;
            // Windows garde la main quand on l'a désactivé dans ses propres réglages.
            let refused = tr("change it in Windows Settings > Apps > Startup", "à changer dans Paramètres Windows > Applications > Démarrage");
            return if is_on(state) == on { Ok(()) } else { Err(std::io::Error::other(refused)) };
        }
        let (key, _) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(RUN_KEY)?;
        if on { key.set_value("KwikNote", &autostart_command()?) } else { key.delete_value("KwikNote") }
    }

    pub struct Platform {
        hotkeys: Option<GlobalHotKeyManager>,
        current: [Option<HotKey>; 2],
        /// Identifiant du raccourci de capture, pour le reconnaître quand il arrive.
        capture: Arc<AtomicU32>,
        tray: Option<TrayIcon>,
    }

    impl Platform {
        /// À appeler sur le fil de l'interface.
        pub fn new(ctx: &egui::Context, instance: Instance, signals: &Arc<Signals>) -> Self {
            let capture = Arc::new(AtomicU32::new(0));
            let (c, s, capture_id) = (ctx.clone(), signals.clone(), capture.clone());
            GlobalHotKeyEvent::set_event_handler(Some(move |e: GlobalHotKeyEvent| {
                if e.state() == HotKeyState::Pressed {
                    let signal = if e.id() == capture_id.load(SeqCst) { &s.capture } else { &s.toggle_quick };
                    signal.store(true, SeqCst);
                    c.request_repaint();
                }
            }));

            let (c, s) = (ctx.clone(), signals.clone());
            TrayIconEvent::set_event_handler(Some(move |e| {
                if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = e {
                    s.show_full.store(true, SeqCst);
                    c.request_repaint();
                }
            }));

            let menu = Menu::new();
            let open = MenuItem::new(tr("Open KwikNote", "Ouvrir KwikNote"), true, None);
            let quit = MenuItem::new(tr("Quit", "Quitter"), true, None);
            let built = menu.append(&open).and_then(|()| menu.append(&quit)).is_ok();
            let (c, s, quit_id) = (ctx.clone(), signals.clone(), quit.id().clone());
            MenuEvent::set_event_handler(Some(Arc::new(move |e: MenuEvent| {
                let signal = if e.id == quit_id { &s.quit } else { &s.show_full };
                signal.store(true, SeqCst);
                c.request_repaint();
            })));
            let tray = Icon::from_rgba(crate::ICON.to_vec(), 64, 64).ok().filter(|_| built).and_then(|icon| {
                TrayIconBuilder::new()
                    .with_menu(Box::new(menu))
                    .with_menu_on_left_click(false)
                    .with_tooltip("KwikNote")
                    .with_icon(icon)
                    .build()
                    .ok()
            });

            if !instance.0.is_null() {
                let (c, s, event) = (ctx.clone(), signals.clone(), instance.0 as usize);
                std::thread::spawn(move || {
                    // SAFETY: l'événement n'est jamais fermé avant la fin du processus.
                    while unsafe { WaitForSingleObject(event as HANDLE, INFINITE) } == 0 {
                        s.show_full.store(true, SeqCst);
                        c.request_repaint();
                    }
                });
            }

            // Si l'exe a été déplacé, le lancement automatique doit suivre.
            if !from_store() && autostart() {
                let _ = set_autostart(true);
            }
            Self { hotkeys: GlobalHotKeyManager::new().ok(), current: [None; 2], capture, tray }
        }

        /// Remplace le raccourci global. En cas d'échec, l'ancien reste actif.
        pub fn set_hotkey(&mut self, shortcut: Shortcut, keys: &str) -> Result<(), String> {
            let manager = self.hotkeys.as_ref().ok_or(tr("global shortcuts are not available", "raccourcis globaux indisponibles"))?;
            let new: HotKey = keys.parse().map_err(|e| format!("{e}"))?;
            let current = &mut self.current[shortcut as usize];
            if *current == Some(new) {
                return Ok(());
            }
            manager.register(new).map_err(|_| tr("already used by another app", "déjà utilisé par une autre application").to_owned())?;
            if let Shortcut::Capture = shortcut {
                self.capture.store(new.id(), SeqCst);
            }
            if let Some(old) = current.replace(new) {
                let _ = manager.unregister(old);
            }
            Ok(())
        }

        /// Vrai s'il existe un moyen de rappeler la fenêtre une fois masquée.
        pub fn can_hide(&self) -> bool {
            self.tray.is_some() || self.current[Shortcut::Quick as usize].is_some()
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use super::{Pick, Shortcut, Signals};
    use crate::lang::tr;
    use eframe::egui;
    use std::path::{Path, PathBuf};
    use std::sync::Arc;

    pub struct Instance;
    pub fn single_instance() -> Option<Instance> {
        Some(Instance)
    }
    pub fn fatal(message: &str) {
        eprintln!("{message}");
    }
    pub fn data_dir() -> Option<PathBuf> {
        Some(PathBuf::from(std::env::var_os("HOME")?).join(".local/share"))
    }
    pub fn store_dir() -> Result<Option<PathBuf>, String> {
        Ok(None)
    }
    pub fn in_french() -> bool {
        std::env::var("LANG").is_ok_and(|l| l.starts_with("fr"))
    }
    pub fn started_with_windows() -> bool {
        false
    }
    pub fn system_font() -> Option<Vec<u8>> {
        None
    }
    pub fn pick(_: &winit::window::Window, _: Pick, done: impl FnOnce(Vec<PathBuf>) + Send + 'static) {
        done(Vec::new());
    }
    pub fn round_corners(_: &winit::window::Window) {}
    pub fn cursor_position() -> Option<(i32, i32)> {
        None
    }
    pub fn open_folder(path: &Path) -> std::io::Result<()> {
        std::process::Command::new("xdg-open").arg(path).spawn().map(drop)
    }
    pub fn autostart() -> bool {
        false
    }
    pub fn migrate_autostart() {}
    pub fn old_version_running() -> bool {
        false
    }
    pub fn set_autostart(_on: bool) -> std::io::Result<()> {
        Err(std::io::Error::other(tr("only available on Windows", "disponible seulement sous Windows")))
    }

    pub struct Platform;
    impl Platform {
        pub fn new(_: &egui::Context, _: Instance, _: &Arc<Signals>) -> Self {
            Self
        }
        pub fn set_hotkey(&mut self, _: Shortcut, _: &str) -> Result<(), String> {
            Ok(())
        }
        pub fn can_hide(&self) -> bool {
            false
        }
    }
}
