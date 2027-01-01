#![windows_subsystem = "windows"]

mod app;
mod exchange;
mod glass;
mod images;
mod lang;
mod markdown;
mod platform;
mod search;
mod store;
mod theme;

use lang::{tr, trf};
use eframe::egui;
use std::path::{Path, PathBuf};

/// Icône 64 × 64, RGBA.
pub const ICON: &[u8] = include_bytes!("../assets/icon-64.rgba");

/// Une base posée à côté de l'exe est prioritaire (usage portable, clé USB).
fn database_path() -> Result<PathBuf, String> {
    let exe = std::env::current_exe().ok();
    let beside = exe.as_deref().and_then(Path::parent);
    if let Some(path) = beside.into_iter().flat_map(|d| [d.join("kwiknote.db"), d.join("memo.db")]).find(|p| p.exists())
    {
        return Ok(path);
    }
    let base = platform::data_dir().ok_or(tr("data folder not found", "dossier de données introuvable"))?;
    let (own, memo) = (base.join("KwikNote"), base.join("Memo/memo.db"));
    match platform::store_dir()? {
        Some(dir) => prepare_database(&dir, &[own.join("kwiknote.db"), memo]),
        None => prepare_database(&own, &[memo]),
    }
}

/// Crée le dossier de données et y copie, la première fois, les fiches d'une version
/// précédente : exe portable, ou Mémo, l'ancien nom de l'app. L'original reste intact.
fn prepare_database(dir: &Path, previous: &[PathBuf]) -> Result<PathBuf, String> {
    std::fs::create_dir_all(dir).map_err(|e| trf!("{}: {e}", "{} : {e}", dir.display()))?;
    let path = dir.join("kwiknote.db");
    if let (false, Some(old)) = (path.exists(), previous.iter().find(|p| p.exists())) {
        store::copy(old, &path)
            .map_err(|e| trf!("Could not copy the notes from {}: {e}", "Impossible de reprendre les fiches de {} : {e}", old.display()))?;
    }
    Ok(path)
}

/// DirectX 12 d'abord : c'est lui qui s'entend le mieux avec l'affichage de Windows.
/// S'il manque, tout autre système graphique convient.
fn graphics() -> eframe::egui_wgpu::WgpuConfiguration {
    use eframe::egui_wgpu::{WgpuConfiguration, WgpuSetup, WgpuSetupCreateNew};
    use eframe::wgpu::{Adapter, Backend, DeviceType};
    let mut setup = WgpuSetupCreateNew::without_display_handle();
    setup.native_adapter_selector = Some(std::sync::Arc::new(|adapters, surface| {
        let usable = |a: &&Adapter| surface.is_none_or(|s| a.is_surface_supported(s));
        let rank = |a: &&Adapter| {
            let info = a.get_info();
            let kind = match info.device_type {
                DeviceType::DiscreteGpu => 0,
                DeviceType::IntegratedGpu => 1,
                _ => 2,
            };
            (info.device_type == DeviceType::Cpu, info.backend != Backend::Dx12, kind)
        };
        let best = adapters.iter().filter(usable).min_by_key(rank);
        best.cloned().ok_or_else(|| tr("no usable graphics card", "aucune carte graphique utilisable").to_owned())
    }));
    WgpuConfiguration { wgpu_setup: WgpuSetup::CreateNew(setup), ..Default::default() }
}

fn run() -> Result<(), String> {
    let Some(instance) = platform::single_instance() else { return Ok(()) };
    if platform::old_version_running() {
        return Err(tr("The old version, Mémo, is still open. Quit it, then start KwikNote again.", "L'ancienne version, Mémo, est encore ouverte. Quitte-la, puis relance KwikNote.").into());
    }
    let path = database_path()?;
    platform::migrate_autostart();
    let open = || -> rusqlite::Result<_> {
        let store = store::Store::open(&path)?;
        let notes = store.load()?;
        Ok((store, notes))
    };
    let (store, notes) = open().map_err(|e| trf!("Could not open {}: {e}", "Impossible d'ouvrir {} : {e}", path.display()))?;
    let hidden = std::env::args().any(|a| a == "--masque") || platform::started_with_windows();

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("KwikNote")
            .with_inner_size([1100.0, 680.0])
            // Les boutons de fenêtre sont dessinés par l'app.
            .with_decorations(false)
            .with_min_inner_size([840.0, 480.0])
            .with_icon(egui::IconData { rgba: ICON.to_vec(), width: 64, height: 64 }),
        centered: true,
        wgpu_options: graphics(),
        ..Default::default()
    };
    eframe::run_native(
        "KwikNote",
        options,
        Box::new(move |cc| Ok(Box::new(app::App::new(&cc.egui_ctx, instance, store, notes, hidden)))),
    )
    .map_err(|e| trf!("Could not show the window: {e}", "Affichage impossible : {e}"))
}

fn main() {
    if let Err(message) = run() {
        platform::fatal(&message);
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use store::{Note, Store};

    #[test]
    fn previous_notes_are_copied_once() {
        let base = std::env::temp_dir().join(format!("kwiknote-test-migration-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("Memo")).unwrap();
        let old = Store::open(&base.join("Memo/memo.db")).unwrap();
        let note = |t: &str| Note { title: t.into(), ..Default::default() };
        old.save(&mut note("a")).unwrap();

        // Une base d'avant les images, à ne surtout pas modifier.
        let file = base.join("Memo/memo.db");
        rusqlite::Connection::open(&file).unwrap().execute_batch("DROP TABLE images").unwrap();
        let before = std::fs::read(&file).unwrap();

        let (dir, previous) = (base.join("KwikNote"), [base.join("absente.db"), base.join("Memo/memo.db")]);
        let prepare = || prepare_database(&dir, &previous).unwrap();
        assert_eq!(Store::open(&prepare()).unwrap().load().unwrap().len(), 1);
        assert_eq!(std::fs::read(&file).unwrap(), before);
        // Les lancements suivants gardent la nouvelle base.
        old.save(&mut note("b")).unwrap();
        Store::open(&prepare()).unwrap().delete(1).unwrap();
        assert!(Store::open(&prepare()).unwrap().load().unwrap().is_empty());
        assert_eq!(old.load().unwrap().len(), 2);
    }
}
