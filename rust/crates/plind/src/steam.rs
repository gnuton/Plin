//! Non-destructive Steam non-Steam shortcut helper.

use std::path::{Path, PathBuf};

use plin_core::XdgPaths;
use serde::Serialize;

use crate::error::DaemonError;
use crate::util::{ensure_output_dir, ensure_private_dir, write_file_atomic};

pub const STEAM_SHORTCUT_SCHEMA: u32 = 1;

#[derive(Debug, Clone, Serialize)]
pub struct SteamShortcutReport {
    pub schema: u32,
    pub output_dir: PathBuf,
    pub desktop_file: PathBuf,
    pub readme_file: PathBuf,
    pub steam_vdf_modified: bool,
    pub root_required: bool,
    pub files: Vec<String>,
    pub instructions: Vec<String>,
}

pub fn desktop_entry_contents() -> String {
    "[Desktop Entry]\n\
     Type=Application\n\
     Name=Plin\n\
     Comment=Plin virtual pinball bundle launcher\n\
     Exec=plin\n\
     Terminal=false\n\
     Categories=Game;\n"
        .to_string()
}

pub fn readme_contents(desktop_file: &str) -> String {
    format!(
        "Plin + Steam Gaming Mode shortcut (manual, non-destructive)\n\
         ===============================================================\n\n\
         Plin never edits Steam's binary shortcuts.vdf or any Steam files. Use\n\
         Steam's own \"Add a Non-Steam Game\" dialog:\n\n\
         1. Open Steam in Desktop Mode (or on the desktop).\n\
         2. Choose Games > Add a Non-Steam Game...\n\
         3. Click Browse and select:\n\
            {desktop_file}\n\
         4. Add the shortcut and rename it to Plin if desired.\n\
         5. Open the shortcut properties, enable Steam Input, and choose the\n\
            recommended gamepad template.\n\
         6. Switch to Gaming Mode and launch Plin from the Steam library.\n\n\
         Notes:\n\
         - No root access is required.\n\
         - A .desktop file is also usable by desktop menus/autostart.\n\
         - This helper does not modify Steam, Sync, or SteamOS system files.\n"
    )
}

/// Writes a `.desktop` launcher and manual Steam instructions into
/// `output_dir` (or `$XDG_DATA_HOME/plin/steam-shortcut`). Never touches
/// Steam's binary VDF or requires root.
pub fn create_steam_shortcut(
    output_dir: Option<&Path>,
) -> Result<SteamShortcutReport, DaemonError> {
    let output_dir = match output_dir {
        Some(path) => crate::util::absolutize_clean(path)?,
        None => {
            let data_dir = XdgPaths::from_env()?.data_dir();
            ensure_private_dir(&data_dir)?;
            data_dir.join("steam-shortcut")
        }
    };
    ensure_output_dir(&output_dir)?;
    let desktop_file = output_dir.join("plin.desktop");
    let readme_file = output_dir.join("README.md");
    let desktop = desktop_entry_contents();
    write_file_atomic(&desktop_file, desktop.as_bytes(), 0o644)?;
    let readme = readme_contents(&desktop_file.to_string_lossy());
    write_file_atomic(&readme_file, readme.as_bytes(), 0o644)?;
    let instructions = vec![
        "Open Steam > Games > Add a Non-Steam Game...".to_string(),
        format!("Browse and select {}", desktop_file.display()),
        "Enable Steam Input / the recommended gamepad template in shortcut properties.".to_string(),
        "Launch the shortcut from Gaming Mode; Plin does not edit Steam shortcuts.vdf.".to_string(),
    ];
    Ok(SteamShortcutReport {
        schema: STEAM_SHORTCUT_SCHEMA,
        output_dir: output_dir.clone(),
        desktop_file: desktop_file.clone(),
        readme_file: readme_file.clone(),
        steam_vdf_modified: false,
        root_required: false,
        files: vec![
            desktop_file.to_string_lossy().to_string(),
            readme_file.to_string_lossy().to_string(),
        ],
        instructions,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_launcher_and_instructions_without_touching_steam() {
        use std::fs;
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("shortcut");
        fs::create_dir(&out).unwrap();
        fs::set_permissions(&out, fs::Permissions::from_mode(0o700)).unwrap();
        let report = create_steam_shortcut(Some(&out)).unwrap();
        assert_eq!(
            fs::metadata(&out).unwrap().permissions().mode() & 0o777,
            0o700,
            "steam-shortcut must not widen an existing 0700 output directory"
        );
        assert!(!report.steam_vdf_modified);
        assert!(!report.root_required);
        assert!(report.desktop_file.is_file());
        assert!(report.readme_file.is_file());
        let desktop = std::fs::read_to_string(&report.desktop_file).unwrap();
        assert!(desktop.contains("[Desktop Entry]"));
        assert!(desktop.contains("Exec=plin"));
        let readme = std::fs::read_to_string(&report.readme_file).unwrap();
        assert!(readme.contains("Add a Non-Steam Game"));
        assert!(!dir.path().join("shortcuts.vdf").exists());
    }
}
