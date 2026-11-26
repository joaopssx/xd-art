//! Keymap files: Studio's shortcuts written out and read back, to keep them or move
//! them to another machine.
//!
//! A keymap is a small JSON object: `"xd-art keymap"` with the format's version, then
//! `"keys"` naming each action by its action name with its keys, an empty string for
//! none:
//!
//! ```json
//! { "xd-art keymap": 1, "keys": { "NewSprite": "ctrl-n", "DrawText": "" } }
//! ```
//!
//! Reading one, actions it does not name keep their default keys, names this version
//! does not know are skipped and counted, and keys that do not read as keys refuse the
//! whole file, so nothing half applies.

use super::keys::{Override, SHORTCUTS, command, effective, normal};

/// The format's version.
pub const VERSION: u64 = 1;

/// The action name of entry `i`, without its namespace.
fn name(i: usize) -> String {
    command(i).map_or_else(String::new, |a| {
        a.name().rsplit("::").next().unwrap_or_default().to_owned()
    })
}

/// The keymap of `over` (every action, with its keys) as JSON text.
#[must_use]
pub fn write(over: &[Override]) -> String {
    let keys = effective(over);
    let map: serde_json::Map<String, serde_json::Value> = (0..SHORTCUTS.len())
        .map(|i| (name(i), serde_json::Value::String(keys[i].clone())))
        .collect();
    let doc = serde_json::json!({ "xd-art keymap": VERSION, "keys": map });
    serde_json::to_string_pretty(&doc).unwrap_or_default()
}

/// The changes a keymap file makes to the defaults, and how many names it had that
/// this version does not know.
///
/// # Errors
///
/// The text is not a keymap of this version, or a value is not keys.
pub fn read(text: &str) -> Result<(Vec<Override>, usize), String> {
    let doc: serde_json::Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
    if doc.get("xd-art keymap").and_then(serde_json::Value::as_u64) != Some(VERSION) {
        return Err("not an xd-art keymap of this version".into());
    }
    let keys = doc
        .get("keys")
        .and_then(serde_json::Value::as_object)
        .ok_or("the keymap has no keys")?;
    let defaults = effective(&[]);
    let mut over = Vec::new();
    let mut unknown = 0;
    for (k, v) in keys {
        let Some(i) = (0..SHORTCUTS.len()).find(|&i| name(i) == *k) else {
            unknown += 1;
            continue;
        };
        let v = v
            .as_str()
            .ok_or_else(|| format!("{k}: keys must be text"))?;
        if !v.trim().is_empty() && normal(v).is_none() {
            return Err(format!("{k}: \"{v}\" are not keys"));
        }
        if normal(v) != normal(&defaults[i]) {
            over.push((i as u8, v.to_owned()));
        }
    }
    over.sort();
    Ok((over, unknown))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_keymap_round_trips_and_names_every_action() {
        let save = SHORTCUTS.iter().position(|s| s.2 == "save").unwrap();
        let over = vec![(save as u8, "ctrl-alt-q".to_owned()), (1, String::new())];
        let text = write(&over);
        assert!(text.contains("\"SaveSprite\": \"ctrl-alt-q\""), "{text}");
        let (back, unknown) = read(&text).unwrap();
        assert_eq!(unknown, 0);
        let mut want = over.clone();
        want.sort();
        assert_eq!(back, want);
        assert_eq!(
            read(&write(&[])).unwrap().0,
            Vec::new(),
            "the defaults change nothing"
        );
        let doc: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(doc["keys"].as_object().unwrap().len(), SHORTCUTS.len());
    }

    #[test]
    fn bad_keymaps_are_refused_whole_and_unknown_names_skipped() {
        assert!(read("not json").is_err());
        assert!(read(r#"{"xd-art keymap": 2, "keys": {}}"#).is_err());
        assert!(read(r#"{"xd-art keymap": 1}"#).is_err());
        assert!(read(r#"{"xd-art keymap": 1, "keys": {"NewSprite": 5}}"#).is_err());
        let (over, unknown) =
            read(r#"{"xd-art keymap": 1, "keys": {"FromTheFuture": "ctrl-q", "NewSprite": "ctrl-alt-n"}}"#)
                .unwrap();
        assert_eq!(unknown, 1);
        assert_eq!(over, vec![(0, "ctrl-alt-n".to_owned())]);
    }
}
