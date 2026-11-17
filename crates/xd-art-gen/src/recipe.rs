//! Generation recipes: Convert's recipe files with one more key.
//!
//! A recipe is the JSON Convert reads and writes (see `xd_art_core::recipe`), so any
//! Convert recipe works here. Studio adds a `"generator"` key for its procedural
//! generators:
//!
//! ```json
//! {
//!   "xd-art": 1,
//!   "dither": { "mode": "bayer4x4" },
//!   "generator": { "name": "noise", "seed": 7, "values": { "cell": 12, "levels": 3 } }
//! }
//! ```
//!
//! Convert ignores keys it does not know, so a Studio recipe still loads there, with the
//! conversion settings only.

use serde_json::{Map, Value};
use xd_art_core::settings::Settings;

use crate::{Error, Result};

/// A procedural generator with its values, by parameter name.
#[derive(Clone, Debug, PartialEq)]
pub struct GenPart {
    /// The generator's name.
    pub name: String,
    /// The seed.
    pub seed: u64,
    /// Values by parameter name; parameters left out take their defaults.
    pub values: Vec<(String, f64)>,
}

/// A recipe: conversion settings and, optionally, a generator.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Recipe {
    /// Conversion settings, as in Convert.
    pub settings: Settings,
    /// A procedural generator, if the recipe has one.
    pub generator: Option<GenPart>,
}

/// The recipe as JSON text.
#[must_use]
pub fn to_json(r: &Recipe) -> String {
    let base = xd_art_core::recipe::to_json(&r.settings);
    let mut v: Value = serde_json::from_str(&base).unwrap_or_else(|_| Value::Object(Map::new()));
    if let (Some(g), Some(obj)) = (&r.generator, v.as_object_mut()) {
        let values: Map<String, Value> = g
            .values
            .iter()
            .map(|(k, x)| (k.clone(), serde_json::json!(x)))
            .collect();
        obj.insert(
            "generator".into(),
            serde_json::json!({ "name": g.name, "seed": g.seed, "values": values }),
        );
    }
    serde_json::to_string_pretty(&v).unwrap_or(base)
}

/// A recipe from JSON text.
///
/// # Errors
///
/// The text is not a recipe Convert accepts, or its `"generator"` key is malformed.
pub fn from_json(text: &str) -> Result<Recipe> {
    let settings = xd_art_core::recipe::from_json(text)?;
    let v: Value = serde_json::from_str(text).map_err(|_| Error::Invalid("recipe json"))?;
    let generator = match v.get("generator") {
        None => None,
        Some(g) => {
            let name = g
                .get("name")
                .and_then(Value::as_str)
                .ok_or(Error::Invalid("generator name"))?;
            let seed = g.get("seed").and_then(Value::as_u64).unwrap_or(0);
            let values = g
                .get("values")
                .and_then(Value::as_object)
                .map(|m| {
                    m.iter()
                        .filter_map(|(k, x)| Some((k.clone(), x.as_f64()?)))
                        .collect()
                })
                .unwrap_or_default();
            Some(GenPart {
                name: name.to_owned(),
                seed,
                values,
            })
        }
    };
    Ok(Recipe {
        settings,
        generator,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use xd_art_core::settings::DitherMode;

    #[test]
    fn recipes_round_trip_with_a_generator() {
        let mut settings = Settings::default();
        settings.dither.mode = DitherMode::Bayer4;
        let r = Recipe {
            settings,
            generator: Some(GenPart {
                name: "noise".into(),
                seed: 7,
                values: vec![("cell".into(), 12.0), ("levels".into(), 3.0)],
            }),
        };
        let text = to_json(&r);
        let back = from_json(&text).unwrap();
        assert_eq!(back.settings, r.settings);
        let g = back.generator.unwrap();
        assert_eq!((g.name.as_str(), g.seed), ("noise", 7));
        assert!(g.values.contains(&("cell".into(), 12.0)));
        // Convert reads the same text and keeps the conversion part.
        assert_eq!(xd_art_core::recipe::from_json(&text).unwrap(), r.settings);
    }

    #[test]
    fn convert_recipes_load_without_a_generator() {
        let text = xd_art_core::recipe::to_json(&Settings::default());
        assert_eq!(from_json(&text).unwrap().generator, None);
        assert!(from_json(r#"{"xd-art": 1, "generator": {"seed": 1}}"#).is_err());
        assert!(from_json("not json").is_err());
    }
}
