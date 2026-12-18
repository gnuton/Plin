//! Semantic-to-INI generation for VPX 10.9.
//!
//! Raw key names, enum indices, and section ordering live in [`crate::keys`]
//! and in the small helpers in this module. Callers only pass resolved
//! `plin-config` types (`EffectiveConfig` and `TableOverrides`).
//!
//! Generated key semantics are pinned to the VPX 10.9 line and require VG-1
//! verification on the actual built binary before a release claim.

use plin_config::{DisplayConfig, EffectiveConfig, TableOverrides};
use plin_core::DisplayRole;

use crate::capabilities::VpxAdapter;
use crate::error::VpxError;
use crate::geometry::output_local_rect;
use crate::keys::{
    backglass_sound_mode, fullscreen_mode, haptic_sound_mode, output_mode, playfield_sound_mode,
    rotation_index, PLUGIN_SPECS,
};

struct IniSection {
    name: &'static str,
    entries: Vec<(String, String)>,
}

struct IniDoc {
    comments: Vec<String>,
    sections: Vec<IniSection>,
}

impl IniDoc {
    fn new(comments: Vec<String>) -> Self {
        Self {
            comments,
            sections: Vec::new(),
        }
    }

    fn push_section(&mut self, name: &'static str, entries: Vec<(String, String)>) {
        if !entries.is_empty() {
            self.sections.push(IniSection { name, entries });
        }
    }

    fn finish(self) -> String {
        let mut output = String::new();
        for comment in self.comments {
            output.push_str("; ");
            output.push_str(&comment);
            output.push('\n');
        }
        for section in self.sections {
            output.push('\n');
            output.push('[');
            output.push_str(section.name);
            output.push_str("]\n");
            for (key, value) in section.entries {
                output.push_str(&key);
                if value.is_empty() {
                    output.push_str(" =\n");
                } else {
                    output.push_str(" = ");
                    output.push_str(&value);
                    output.push('\n');
                }
            }
        }
        output
    }
}

fn checked_value(field: impl Into<String>, value: &str) -> Result<String, VpxError> {
    if value
        .chars()
        .any(|character| character.is_control() || character == '\u{7f}')
    {
        return Err(VpxError::InvalidIniValue {
            field: field.into(),
            reason: "must not contain control characters or newlines".to_string(),
        });
    }
    Ok(value.to_string())
}

fn find_role(
    displays: &[DisplayConfig],
    role: DisplayRole,
) -> Result<Option<&DisplayConfig>, VpxError> {
    let mut found = None;
    for display in displays {
        if display.role == role {
            if found.is_some() {
                return Err(VpxError::DuplicateRole { role });
            }
            found = Some(display);
        }
    }
    Ok(found)
}

fn display_identifier(display: &DisplayConfig, field: &str) -> Result<String, VpxError> {
    let raw = display
        .connector_hint
        .as_deref()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or(&display.id);
    checked_value(field, raw)
}

fn push_kv(entries: &mut Vec<(String, String)>, key: &str, value: &str) {
    entries.push((key.to_string(), value.to_string()));
}

fn append_window_geometry(
    entries: &mut Vec<(String, String)>,
    prefix: &str,
    display: &DisplayConfig,
    field_prefix: &str,
    include_rotation: bool,
) -> Result<(), VpxError> {
    let rect = output_local_rect(display);
    push_kv(
        entries,
        &format!("{prefix}Display"),
        &display_identifier(display, &format!("{field_prefix}.display"))?,
    );
    push_kv(
        entries,
        &format!("{prefix}FullScreen"),
        &fullscreen_mode(&display.fullscreen)?.to_string(),
    );
    push_kv(entries, &format!("{prefix}WndX"), &rect.x.to_string());
    push_kv(entries, &format!("{prefix}WndY"), &rect.y.to_string());
    push_kv(entries, &format!("{prefix}Width"), &rect.width.to_string());
    push_kv(
        entries,
        &format!("{prefix}Height"),
        &rect.height.to_string(),
    );
    push_kv(
        entries,
        &format!("{prefix}FSWidth"),
        &display.mode.width.to_string(),
    );
    push_kv(
        entries,
        &format!("{prefix}FSHeight"),
        &display.mode.height.to_string(),
    );
    push_kv(
        entries,
        &format!("{prefix}RefreshRate"),
        &display.mode.refresh.to_string(),
    );
    push_kv(
        entries,
        &format!("{prefix}ColorDepth"),
        &display.mode.depth.to_string(),
    );
    if include_rotation {
        push_kv(
            entries,
            &format!("{prefix}Rotation"),
            &rotation_index(display.render_rotation)?.to_string(),
        );
    }
    Ok(())
}

impl VpxAdapter {
    /// Generates the complete per-runtime `VPinballX.ini` string for a
    /// resolved profile/table configuration.
    ///
    /// The output is deterministic (stable section and key order) and uses
    /// output-local window coordinates for the 10.9 INI keys. The resolved
    /// effective playfield render rotation (`effective.view.render_rotation`)
    /// maps to `[TableOverride] ViewCabRotation` (degrees) and selects cabinet
    /// view (`BGSet = 1`) when non-zero.
    pub fn generate_runtime_ini(&self, effective: &EffectiveConfig) -> Result<String, VpxError> {
        let playfield = find_role(&effective.displays, DisplayRole::Playfield)?.ok_or(
            VpxError::MissingRole {
                role: DisplayRole::Playfield,
            },
        )?;
        let backglass = find_role(&effective.displays, DisplayRole::Backglass)?;
        let dmd = find_role(&effective.displays, DisplayRole::Dmd)?;
        let topper = find_role(&effective.displays, DisplayRole::Topper)?;

        // The resolved view rotation is canonical (defaults -> profile ->
        // table override -> launch override). Validate it before emitting the
        // raw degree value.
        let effective_rotation = effective.view.render_rotation;
        rotation_index(effective_rotation)?;

        let mut doc = IniDoc::new(vec![
            "Generated by Plin vpx109 adapter - do not edit; regenerated per launch.".to_string(),
            "INI key semantics are pinned to the VPX 10.9 build and require VG-1 verification."
                .to_string(),
        ]);

        let mut player = Vec::new();
        push_kv(
            &mut player,
            "BGSet",
            if effective_rotation != 0 { "1" } else { "0" },
        );
        append_window_geometry(
            &mut player,
            "Playfield",
            playfield,
            "displays.playfield",
            false,
        )?;

        let playfield_sink =
            checked_value("audio.playfield_sink", &effective.audio.playfield_sink)?;
        let backglass_sink =
            checked_value("audio.backglass_sink", &effective.audio.backglass_sink)?;
        let haptic_sink = checked_value("audio.haptic_sink", &effective.audio.haptic_sink)?;
        push_kv(&mut player, "SoundDevice", &playfield_sink);
        push_kv(&mut player, "SoundDeviceBG", &backglass_sink);
        push_kv(&mut player, "SoundDeviceHaptic", &haptic_sink);
        push_kv(
            &mut player,
            "Sound3D",
            &playfield_sound_mode(&effective.audio.playfield_mode)?.to_string(),
        );
        push_kv(
            &mut player,
            "Sound3DBackglass",
            &backglass_sound_mode().to_string(),
        );
        push_kv(
            &mut player,
            "Sound3DHaptic",
            &haptic_sound_mode().to_string(),
        );
        push_kv(
            &mut player,
            "MusicVolume",
            &effective.audio.volume.backglass.to_string(),
        );
        push_kv(
            &mut player,
            "SoundVolume",
            &effective.audio.volume.playfield.to_string(),
        );
        push_kv(
            &mut player,
            "HapticVolume",
            &effective.audio.volume.haptic.to_string(),
        );
        doc.push_section("Player", player);

        let mut backglass_entries = Vec::new();
        match backglass {
            Some(display) => {
                push_kv(
                    &mut backglass_entries,
                    "BackglassOutput",
                    &output_mode("backglass", display.output_mode.as_deref())?.to_string(),
                );
                append_window_geometry(
                    &mut backglass_entries,
                    "Backglass",
                    display,
                    "displays.backglass",
                    true,
                )?;
            }
            None => push_kv(&mut backglass_entries, "BackglassOutput", "0"),
        }
        doc.push_section("Backglass", backglass_entries);

        let mut scoreview_entries = Vec::new();
        match dmd {
            Some(display) => {
                push_kv(
                    &mut scoreview_entries,
                    "ScoreViewOutput",
                    &output_mode("dmd", display.output_mode.as_deref())?.to_string(),
                );
                append_window_geometry(
                    &mut scoreview_entries,
                    "ScoreView",
                    display,
                    "displays.dmd",
                    true,
                )?;
            }
            None => push_kv(&mut scoreview_entries, "ScoreViewOutput", "0"),
        }
        doc.push_section("ScoreView", scoreview_entries);

        if let Some(display) = topper {
            let mut topper_entries = Vec::new();
            push_kv(
                &mut topper_entries,
                "TopperOutput",
                &output_mode("topper", display.output_mode.as_deref())?.to_string(),
            );
            append_window_geometry(
                &mut topper_entries,
                "Topper",
                display,
                "displays.topper",
                true,
            )?;
            doc.push_section("Topper", topper_entries);
        }

        let mut table_override = Vec::new();
        push_kv(
            &mut table_override,
            "ViewCabRotation",
            &effective_rotation.to_string(),
        );
        doc.push_section("TableOverride", table_override);

        for plugin in PLUGIN_SPECS {
            let enabled = plugin.enabled(
                self.capabilities(),
                &effective.compatibility,
                effective.dof.enabled,
            );
            let entries = vec![("Enable".to_string(), u8::from(enabled).to_string())];
            doc.push_section(plugin.section, entries);
        }

        Ok(doc.finish())
    }

    /// Generates a sparse per-table delta INI for `-TableIni`.
    ///
    /// Audio, DMD, PUP, and plugin sections are emitted only when the table
    /// override sets those fields; values come from the resolved `effective`
    /// configuration. `ViewCabRotation` is emitted whenever the resolved
    /// playfield render rotation differs from the profile baseline, so table
    /// view overrides and launch-time `render_rotation` overrides are both
    /// reflected (with launch winning), while unchanged profile defaults stay
    /// out of the delta. PUP option directories are not VPX INI settings, so
    /// they appear as metadata comments only (the launcher must copy option
    /// files manually and never execute `.bat` scripts).
    pub fn generate_table_delta_ini(
        &self,
        effective: &EffectiveConfig,
        table_overrides: &TableOverrides,
    ) -> Result<String, VpxError> {
        let mut comments = vec![
            format!(
                "Generated by Plin vpx109 adapter - sparse per-table overrides for {}.",
                effective.table_id
            ),
            "INI key semantics are pinned to the VPX 10.9 build and require VG-1 verification."
                .to_string(),
        ];
        if let Some(pup) = &table_overrides.pup {
            if let Some(option_dir) = &pup.option_dir {
                if option_dir.trim().is_empty() {
                    return Err(VpxError::InvalidIniValue {
                        field: "pup.option_dir".to_string(),
                        reason: "must not be empty".to_string(),
                    });
                }
                let option_dir = checked_value("pup.option_dir", option_dir)?;
                comments.push(format!(
                    "pup.option_dir (metadata only; copy selected option files manually, never run .bat): {option_dir}"
                ));
            }
        }
        let mut doc = IniDoc::new(comments);

        let mut player = Vec::new();
        if let Some(audio) = &table_overrides.audio {
            if audio.playfield_volume.is_some() {
                push_kv(
                    &mut player,
                    "SoundVolume",
                    &effective.audio.volume.playfield.to_string(),
                );
            }
            if audio.backglass_volume.is_some() {
                push_kv(
                    &mut player,
                    "MusicVolume",
                    &effective.audio.volume.backglass.to_string(),
                );
            }
            if audio.haptic_volume.is_some() {
                push_kv(
                    &mut player,
                    "HapticVolume",
                    &effective.audio.volume.haptic.to_string(),
                );
            }
        }
        doc.push_section("Player", player);

        let mut scoreview = Vec::new();
        if let Some(dmd_override) = &table_overrides.dmd {
            if dmd_override.rect.is_some() || dmd_override.rotation.is_some() {
                let dmd = find_role(&effective.displays, DisplayRole::Dmd)?.ok_or(
                    VpxError::MissingRole {
                        role: DisplayRole::Dmd,
                    },
                )?;
                if dmd_override.rect.is_some() {
                    let rect = output_local_rect(dmd);
                    push_kv(&mut scoreview, "ScoreViewWndX", &rect.x.to_string());
                    push_kv(&mut scoreview, "ScoreViewWndY", &rect.y.to_string());
                    push_kv(&mut scoreview, "ScoreViewWidth", &rect.width.to_string());
                    push_kv(&mut scoreview, "ScoreViewHeight", &rect.height.to_string());
                }
                if dmd_override.rotation.is_some() {
                    rotation_index(dmd.render_rotation)?;
                    push_kv(
                        &mut scoreview,
                        "ScoreViewRotation",
                        &rotation_index(dmd.render_rotation)?.to_string(),
                    );
                }
            }
        }
        doc.push_section("ScoreView", scoreview);

        let mut table_override = Vec::new();
        rotation_index(effective.view.render_rotation)?;
        if effective.view.render_rotation != effective.profile_view_render_rotation {
            push_kv(
                &mut table_override,
                "ViewCabRotation",
                &effective.view.render_rotation.to_string(),
            );
        }
        doc.push_section("TableOverride", table_override);

        if let Some(compat_override) = &table_overrides.compatibility {
            for plugin in PLUGIN_SPECS {
                if plugin.disable_flag(compat_override).is_some() {
                    let enabled = plugin.enabled(
                        self.capabilities(),
                        &effective.compatibility,
                        effective.dof.enabled,
                    );
                    let entries = vec![("Enable".to_string(), u8::from(enabled).to_string())];
                    doc.push_section(plugin.section, entries);
                }
            }
        }

        Ok(doc.finish())
    }
}
