#![allow(dead_code)]

use plin_config::{resolve_table, Config, EffectiveConfig, LaunchOverrides};
use plin_core::TableId;

pub const PF: &str = "edid:sha256:1111111111111111111111111111111111111111111111111111111111111111";
pub const BG: &str = "edid:sha256:2222222222222222222222222222222222222222222222222222222222222222";
pub const DMD: &str =
    "edid:sha256:3333333333333333333333333333333333333333333333333333333333333333";
pub const TOPPER: &str =
    "edid:sha256:4444444444444444444444444444444444444444444444444444444444444444";
pub const DECK: &str =
    "edid:sha256:5555555555555555555555555555555555555555555555555555555555555555";

pub fn deck_config() -> Config {
    let toml = format!(
        r#"
schema = 1

[runtime]
id = "vpx-10.9.0-7328-plin.1"
adapter = "vpx109"

[preferences]
default_profile = "deck"
require_scale_1 = true

[profiles.deck]
match_displays = ["{DECK}"]

[[profiles.deck.displays]]
id = "{DECK}"
connector_hint = "eDP-1"
role = "playfield"
mode = {{ width = 1280, height = 800, refresh = 60, depth = 32 }}
fullscreen = "borderless"
scale = 1.0
os_rotation = "normal"
render_rotation = 0
"#
    );
    Config::from_toml_str(&toml).unwrap()
}

pub fn cabinet_config(with_topper: bool) -> Config {
    let mut displays = format!(
        r#"
[[profiles.cabinet.displays]]
id = "{PF}"
connector_hint = "DP-1"
role = "playfield"
mode = {{ width = 1080, height = 1920, refresh = 120, depth = 32 }}
fullscreen = "borderless"
scale = 1.0
os_rotation = "normal"
render_rotation = 90

[[profiles.cabinet.displays]]
id = "{BG}"
connector_hint = "HDMI-A-1"
role = "backglass"
mode = {{ width = 1920, height = 1080, refresh = 60, depth = 32 }}
fullscreen = "borderless"
output_mode = "floating"
scale = 1.0

[[profiles.cabinet.displays]]
id = "{DMD}"
connector_hint = "DP-2"
role = "dmd"
mode = {{ width = 1024, height = 768, refresh = 60, depth = 32 }}
fullscreen = "windowed"
output_mode = "floating"
rect = {{ x = 148, y = 64, width = 728, height = 640 }}
scale = 1.0
"#
    );
    let mut match_displays = vec![
        format!("\"{PF}\""),
        format!("\"{BG}\""),
        format!("\"{DMD}\""),
    ];
    if with_topper {
        match_displays.push(format!("\"{TOPPER}\""));
        displays.push_str(&format!(
            r#"
[[profiles.cabinet.displays]]
id = "{TOPPER}"
connector_hint = "DP-3"
role = "topper"
mode = {{ width = 800, height = 480, refresh = 60, depth = 32 }}
fullscreen = "borderless"
output_mode = "floating"
scale = 1.0
"#
        ));
    }

    let toml = format!(
        r#"
schema = 1

[runtime]
id = "vpx-10.9.0-7328-plin.1"
adapter = "vpx109"

[preferences]
default_profile = "cabinet"
require_scale_1 = true

[profiles.cabinet]
match_displays = [{}]
{displays}

[profiles.cabinet.audio]
playfield_sink = "alsa_output.usb-xxx.analog-surround-71"
backglass_sink = "alsa_output.usb-xxx.analog-surround-71"
haptic_sink = ""
playfield_mode = "ssf"
volume = {{ playfield = 100, backglass = 85, haptic = 60 }}

[profiles.cabinet.dof]
enabled = false
config_dir = "$XDG_DATA_HOME/VPinballX/10.9/directoutputconfig"
safety_all_off_on_exit = true

[profiles.cabinet.tables."vps:1234"]
dmd = {{ rect = {{ x = 200, y = 100, width = 624, height = 480 }}, rotation = 180 }}
audio = {{ backglass_volume = 70, playfield_volume = 90 }}
pup = {{ option_dir = "PuP-Pack_Options/Option 2 - FullDMD on Backglass" }}
view = {{ render_rotation = 270 }}
compatibility = {{ disable_b2s = true, disable_pup = true }}
"#,
        match_displays.join(", ")
    );
    Config::from_toml_str(&toml).unwrap()
}

pub fn resolve(config: &Config, profile: &str, table: &str) -> EffectiveConfig {
    let table_id = TableId::parse(table).unwrap();
    resolve_table(config, profile, &table_id, &LaunchOverrides::default()).unwrap()
}
