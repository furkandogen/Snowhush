//! Each mode's own wallpaper: `~/.config/snowhush/mode-wallpapers.json` names a picture per mode, such as
//! `{"Autumn": "/home/me/Pictures/autumn.jpg"}`. Picking that mode sets the desktop's wallpaper to it; a mode without
//! an entry leaves the wallpaper alone. Nothing changes until the file exists.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use snowhush_core::simulation::Mode;

use crate::log;
use crate::prefs;

/// The pictures by mode name, as the file writes them. Anything it can't read is no picture.
pub fn parse(text: &str) -> HashMap<String, PathBuf> {
    serde_json::from_str::<HashMap<String, String>>(text)
        .map(|names| names.into_iter().filter(|(_, path)| !path.is_empty()).map(|(mode, path)| (mode, PathBuf::from(path))).collect())
        .unwrap_or_default()
}

/// The picture a mode is given, if any.
pub fn for_mode(pictures: &HashMap<String, PathBuf>, mode: Mode) -> Option<PathBuf> {
    pictures.get(&format!("{mode:?}")).cloned()
}

/// The script Plasma runs to set every desktop's picture. The path is written as a JavaScript string.
pub fn plasma_script(path: &Path) -> String {
    let uri = serde_json::to_string(&format!("file://{}", path.display())).unwrap_or_else(|_| "\"\"".into());
    format!(
        r#"for (const d of desktops()) {{
    d.wallpaperPlugin = "org.kde.image";
    d.currentConfigGroup = ["Wallpaper", "org.kde.image", "General"];
    d.writeConfig("Image", {uri});
    d.reloadConfig();
}}"#
    )
}

/// The arguments that make hyprpaper show a picture on every output: it has to be loaded first.
pub fn hyprpaper_args(path: &Path) -> [Vec<String>; 2] {
    let path = path.display().to_string();
    [vec!["hyprpaper".into(), "preload".into(), path.clone()], vec!["hyprpaper".into(), "wallpaper".into(), format!(",{path}")]]
}

/// Sets the wallpaper for `mode` if a picture is given to it. Runs apart from the snow, so a slow desktop can't stall it.
pub fn apply(mode: Mode) {
    let Some(config) = prefs::config_home().map(|home| home.join("snowhush").join("mode-wallpapers.json")) else { return };
    let Ok(text) = std::fs::read_to_string(&config) else { return };
    let Some(path) = for_mode(&parse(&text), mode) else { return };
    if !path.is_file() {
        log!("mode wallpaper: {} is not a file", path.display());
        return;
    }
    std::thread::spawn(move || {
        if crate::chores::plasma() {
            set_plasma(&path);
            return;
        }
        let picture = path.to_string_lossy().into_owned();
        if crate::wallpaper::run("swww", &["img", &picture]).is_some() {
            return;
        }
        for args in hyprpaper_args(&path) {
            let arguments: Vec<&str> = args.iter().map(String::as_str).collect();
            if crate::wallpaper::run("hyprctl", &arguments).is_none() {
                log!("mode wallpaper: no wallpaper daemon took {}", path.display());
                return;
            }
        }
    });
}

fn set_plasma(path: &Path) {
    let Ok(connection) = zbus::blocking::Connection::session() else { return };
    let script = plasma_script(path);
    if connection.call_method(Some("org.kde.plasmashell"), "/PlasmaShell", Some("org.kde.PlasmaShell"), "evaluateScript", &(script,)).is_err() {
        log!("mode wallpaper: Plasma didn't take {}", path.display());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modes_map_to_pictures() {
        let pictures = parse(r#"{"Autumn": "/a/autumn.jpg", "Snow": "", "Rain": "/a/rain.png"}"#);
        assert_eq!(for_mode(&pictures, Mode::Autumn), Some(PathBuf::from("/a/autumn.jpg")));
        assert_eq!(for_mode(&pictures, Mode::Rain), Some(PathBuf::from("/a/rain.png")));
        assert_eq!(for_mode(&pictures, Mode::Snow), None);
        assert_eq!(for_mode(&pictures, Mode::Blossom), None);
    }

    #[test]
    fn broken_file_gives_no_pictures() {
        assert!(parse("not json").is_empty());
        assert!(parse(r#"["list"]"#).is_empty());
    }

    #[test]
    fn plasma_script_quotes_the_path() {
        let script = plasma_script(Path::new("/home/me/my \"best\" pic.jpg"));
        assert!(script.contains(r#"d.writeConfig("Image", "file:///home/me/my \"best\" pic.jpg");"#), "{script}");
        assert!(script.contains(r#"d.wallpaperPlugin = "org.kde.image";"#));
    }

    #[test]
    fn hyprpaper_loads_then_sets_every_output() {
        let [load, set] = hyprpaper_args(Path::new("/p/a.jpg"));
        assert_eq!(load, ["hyprpaper", "preload", "/p/a.jpg"]);
        assert_eq!(set, ["hyprpaper", "wallpaper", ",/p/a.jpg"]);
    }
}
