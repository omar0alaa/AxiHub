//! Files: native pickers, "show in folder", and the default receive folder. Dropping files on the
//! window is Tauri's own window event (`DragDrop`), which carries real paths; the UI listens to it
//! and `lib.rs` records the last drop for the developer panel.

use std::path::{Path, PathBuf};

use tauri::{AppHandle, Manager, Runtime};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_opener::OpenerExt;

/// The folder received files go to unless the user picks another: `Downloads/AxiHub`
/// (contract default), or `~/AxiHub` when the system has no downloads folder.
pub fn receive_dir_from(downloads: Option<PathBuf>, home: Option<PathBuf>) -> PathBuf {
    match (downloads, home) {
        (Some(d), _) => d.join("AxiHub"),
        (None, Some(h)) => h.join("AxiHub"),
        (None, None) => PathBuf::from("AxiHub"),
    }
}

pub fn default_receive_dir<R: Runtime>(app: &AppHandle<R>) -> PathBuf {
    receive_dir_from(app.path().download_dir().ok(), app.path().home_dir().ok())
}

/// The system's file picker, several files at once. Empty when cancelled. Blocks: call it from a
/// worker thread or an async command, never from the main thread.
pub fn pick_files<R: Runtime>(app: &AppHandle<R>, title: &str) -> Vec<PathBuf> {
    app.dialog()
        .file()
        .set_title(title)
        .blocking_pick_files()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|f| f.into_path().ok())
        .collect()
}

/// The system's folder picker. None when cancelled. Blocks, like [`pick_files`].
pub fn pick_folder<R: Runtime>(app: &AppHandle<R>, title: &str, start: Option<&Path>) -> Option<PathBuf> {
    let mut dialog = app.dialog().file().set_title(title);
    if let Some(dir) = start.filter(|d| d.is_dir()) {
        dialog = dialog.set_directory(dir);
    }
    dialog.blocking_pick_folder().and_then(|f| f.into_path().ok())
}

/// Opens the file manager with the item selected; a folder that does not exist yet is created
/// first when it is the receive folder's job to exist.
pub fn reveal<R: Runtime>(app: &AppHandle<R>, path: &Path) -> Result<(), String> {
    if !path.exists() {
        return Err(format!("{} no longer exists", path.display()));
    }
    app.opener().reveal_item_in_dir(path).map_err(|e| format!("could not show it in the file manager: {e}"))
}

/// Opens a folder itself (not its parent with it selected), creating it when missing.
pub fn open_folder<R: Runtime>(app: &AppHandle<R>, path: &Path) -> Result<(), String> {
    std::fs::create_dir_all(path).map_err(|e| format!("could not create {}: {e}", path.display()))?;
    app.opener()
        .open_path(path.to_string_lossy(), None::<&str>)
        .map_err(|e| format!("could not open the folder: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn receives_into_downloads_then_home() {
        assert_eq!(receive_dir_from(Some("D".into()), Some("H".into())), PathBuf::from("D").join("AxiHub"));
        assert_eq!(receive_dir_from(None, Some("H".into())), PathBuf::from("H").join("AxiHub"));
        assert_eq!(receive_dir_from(None, None), PathBuf::from("AxiHub"));
    }
}
