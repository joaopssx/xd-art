//! What the noise dialog keeps between sessions: the settings it was last closed with
//! and the presets the user saved, in `noise.json` next to the config file. It is read
//! when the dialog opens, never at startup.
//!
//! ```text
//! {"last": {settings}, "presets": [{"name": "...", "settings": {settings}}]}
//! ```

use serde_json::{Value, json};

use super::noisedlg::Settings;

/// The file's contents.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Store {
    /// The settings the dialog was last closed with.
    pub last: Option<Settings>,
    /// Presets the user saved, by name.
    pub presets: Vec<(String, Settings)>,
}

/// Where the file is.
#[must_use]
pub fn path() -> Option<std::path::PathBuf> {
    crate::config::path().map(|p| p.with_file_name("noise.json"))
}

/// The store from the file's text; anything unreadable is left out.
#[must_use]
pub fn read(text: &str) -> Store {
    let Ok(v) = serde_json::from_str::<Value>(text) else {
        return Store::default();
    };
    let last = v.get("last").map(Settings::from_json);
    let presets = v
        .get("presets")
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .filter_map(|p| {
                    let name = p.get("name")?.as_str()?.trim();
                    let settings = Settings::from_json(p.get("settings")?);
                    (!name.is_empty()).then(|| (name.to_owned(), settings))
                })
                .collect()
        })
        .unwrap_or_default();
    Store { last, presets }
}

/// The file's text for `s`.
#[must_use]
pub fn write(s: &Store) -> String {
    let presets: Vec<Value> = s
        .presets
        .iter()
        .map(|(name, p)| json!({ "name": name, "settings": p.to_json() }))
        .collect();
    let mut v = json!({ "presets": presets });
    if let Some(last) = &s.last {
        v["last"] = last.to_json();
    }
    serde_json::to_string_pretty(&v).unwrap_or_default()
}

/// The store on disk, or an empty one.
#[must_use]
pub fn load() -> Store {
    path()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .map(|t| read(&t))
        .unwrap_or_default()
}

/// Writes `s` to disk.
///
/// # Errors
///
/// There is no config folder, or the file could not be written.
pub fn save(s: &Store) -> Result<(), String> {
    let p = path().ok_or("no folder for the settings")?;
    std::fs::write(&p, write(s)).map_err(|e| format!("could not write {}: {e}", p.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_store_round_trips_and_skips_what_it_cannot_read() {
        let mut a = Settings::default();
        a.set(0, 99.0);
        let s = Store {
            last: Some(a),
            presets: vec![("calm".into(), Settings::default())],
        };
        assert_eq!(read(&write(&s)), s);
        let odd = read(r#"{"presets": [{"name": ""}, {"name": "x"}, 4], "last": {"seed": 5}}"#);
        assert!(odd.presets.is_empty());
        assert_eq!(odd.last.unwrap().field.seed, 5);
        assert_eq!(read("not json"), Store::default());
    }
}
