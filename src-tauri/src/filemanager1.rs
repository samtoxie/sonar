//! `org.freedesktop.FileManager1` (Linux): how apps ask the file manager to
//! show files, e.g. Firefox's "Show in Folder" or a terminal's "Open Folder"
//! (issue #3). Without it they fall back to opening the parent folder, with
//! nothing selected.
//!
//! - `ShowItems`: each item selected in its folder (like macOS's reveal),
//! - `ShowFolders`: the folders themselves,
//! - `ShowItemProperties`: treated as `ShowItems`.
//!
//! The main instance claims the name while it runs (unless another file
//! manager has it). Starting Sonar on demand needs a D-Bus service file, which
//! users add themselves (see README) so it doesn't fight Dolphin's.

use std::path::PathBuf;

use tauri::{AppHandle, Manager};

pub const BUS_NAME: &str = "org.freedesktop.FileManager1";
pub const OBJECT_PATH: &str = "/org/freedesktop/FileManager1";

/// Local paths from the `file://` URIs apps send (others are skipped).
fn paths(uris: &[String]) -> Vec<PathBuf> {
    uris.iter().filter_map(|u| sonar_core::clipboard::uri_to_path(u)).collect()
}

struct FileManager(AppHandle);

#[zbus::interface(name = "org.freedesktop.FileManager1")]
impl FileManager {
    fn show_folders(&self, uris: Vec<String>, _startup_id: String) {
        crate::show_main_window(&self.0);
        crate::open::handle(&self.0, paths(&uris));
    }

    fn show_items(&self, uris: Vec<String>, _startup_id: String) {
        crate::show_main_window(&self.0);
        crate::open::handle_reveal(&self.0, paths(&uris));
    }

    fn show_item_properties(&self, uris: Vec<String>, startup_id: String) {
        self.show_items(uris, startup_id);
    }
}

/// Keeps the bus connection (and so the name) for the life of the app.
struct Connection(#[allow(dead_code)] zbus::Connection);

pub fn start(app: &AppHandle) {
    let handle = app.clone();
    tauri::async_runtime::spawn(async move {
        let conn = async {
            zbus::connection::Builder::session()?
                .name(BUS_NAME)?
                .serve_at(OBJECT_PATH, FileManager(handle.clone()))?
                .build()
                .await
        };
        match conn.await {
            Ok(conn) => {
                handle.manage(Connection(conn));
            }
            // Usually another file manager (Dolphin, Nautilus) runs and has it.
            Err(e) => eprintln!("Sonar: not serving {BUS_NAME}: {e}"),
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uris_to_paths() {
        let got = paths(&[
            "file:///home/me/Downloads/report%20final.pdf".into(),
            "sftp://host/x".into(),
            "file:///tmp/".into(),
        ]);
        assert_eq!(got, [PathBuf::from("/home/me/Downloads/report final.pdf"), PathBuf::from("/tmp/")]);
    }
}
