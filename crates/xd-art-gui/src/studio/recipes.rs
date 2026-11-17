//! Recipes in the Generate panel: save the patterns generator and the conversion
//! settings as a recipe file, and load one back. Recipes live in a `recipes` folder
//! next to the config file, read only when the list is opened. The first nine load
//! with Alt+1 to Alt+9.

use std::path::{Path, PathBuf};

use gpui::{AnyElement, Context, div, prelude::*, px};
use xd_art_gen::recipe::{GenPart, Recipe, from_json, to_json};
use xd_art_text::{fill, tr};
use xd_art_ui::theme::{self, Palette};

use super::Studio;
use super::field::Target;
use super::procpanel::own_params;

/// The recipe folder.
#[must_use]
pub fn dir() -> Option<PathBuf> {
    crate::config::path().and_then(|p| p.parent().map(|d| d.join("recipes")))
}

/// The `.json` files in `dir`, sorted by name.
#[must_use]
pub fn list(dir: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir)
        .map(|r| {
            r.filter_map(Result::ok)
                .map(|e| e.path())
                .filter(|p| p.extension().is_some_and(|e| e == "json"))
                .collect()
        })
        .unwrap_or_default();
    v.sort();
    v
}

/// A file name for a recipe called `name`: letters, digits, spaces and dashes kept.
#[must_use]
pub fn file_name(name: &str) -> String {
    let clean: String = name
        .chars()
        .filter(|c| c.is_alphanumeric() || *c == ' ' || *c == '-' || *c == '_')
        .collect();
    let clean = clean.trim();
    format!("{}.json", if clean.is_empty() { "recipe" } else { clean })
}

/// The generator part's values in the order the generator lists its parameters,
/// defaults for the ones the recipe leaves out.
#[must_use]
pub fn ordered(g: &GenPart) -> Vec<f64> {
    own_params(&g.name)
        .iter()
        .map(|p| {
            g.values
                .iter()
                .find(|(k, _)| *k == p.name)
                .map_or(p.default, |(_, v)| v.clamp(p.min, p.max))
        })
        .collect()
}

impl Studio {
    /// Opens or closes the recipe list, reading the folder when it opens.
    pub(crate) fn toggle_recipes(&mut self, cx: &mut Context<Self>) {
        self.recipes = match self.recipes {
            Some(_) => None,
            None => Some(dir().map(|d| list(&d)).unwrap_or_default()),
        };
        cx.notify();
    }

    /// The recipe of what Studio stands at: the patterns generator and the conversion
    /// settings of the generate dialog (or Convert's, once they came).
    fn current_recipe(&self) -> Recipe {
        let g = &self.procgen;
        let settings = self
            .gen_dlg
            .as_ref()
            .and_then(|d| d.convert.clone())
            .or_else(|| self.recipe_settings.clone())
            .unwrap_or_default();
        Recipe {
            settings,
            generator: Some(GenPart {
                name: g.name.clone(),
                seed: g.seed,
                values: own_params(&g.name)
                    .iter()
                    .map(|p| p.name.clone())
                    .zip(g.values.iter().copied())
                    .collect(),
            }),
        }
    }

    /// Saves the current recipe as `name`.
    pub(crate) fn save_recipe(&mut self, name: &str, cx: &mut Context<Self>) {
        let Some(d) = dir() else { return };
        let path = d.join(file_name(name));
        let done = std::fs::create_dir_all(&d).and_then(|()| {
            xd_art_fmt::file::write(&path, to_json(&self.current_recipe()).as_bytes())
        });
        self.notice = Some(match done {
            Ok(()) => fill(tr("saved {0}"), &[&path.display()]).into(),
            Err(e) => fill(tr("could not save {0}: {1}"), &[&path.display(), &e]).into(),
        });
        self.recipes = Some(list(&d));
        cx.notify();
    }

    /// Loads recipe file `path`.
    pub(crate) fn load_recipe(&mut self, path: &Path, cx: &mut Context<Self>) {
        let read = std::fs::read_to_string(path)
            .map_err(|e| e.to_string())
            .and_then(|t| from_json(&t).map_err(|e| e.to_string()));
        match read {
            Ok(r) => {
                if let Some(g) = &r.generator
                    && xd_art_gen::procedural::registry().get(&g.name).is_some()
                {
                    self.procgen.values = ordered(g);
                    self.procgen.name.clone_from(&g.name);
                    self.procgen.seed = g.seed;
                    self.procgen_run(cx);
                }
                if let Some(d) = self.gen_dlg.as_mut() {
                    d.convert = Some(r.settings.clone());
                    d.from = super::gendlg::Source::Convert;
                    self.gen_changed(cx);
                }
                self.recipe_settings = Some(r.settings);
                self.notice = Some(fill(tr("recipe {0}"), &[&path.display()]).into());
            }
            Err(e) => {
                self.notice =
                    Some(fill(tr("could not open {0}: {1}"), &[&path.display(), &e]).into())
            }
        }
        cx.notify();
    }

    /// Loads the `n`th recipe (from 1) of the list, reading the folder if needed.
    pub(crate) fn load_recipe_number(&mut self, n: usize, cx: &mut Context<Self>) {
        let list = match &self.recipes {
            Some(l) => l.clone(),
            None => dir().map(|d| list(&d)).unwrap_or_default(),
        };
        if let Some(p) = list.get(n.wrapping_sub(1)) {
            self.load_recipe(p, cx);
        }
    }

    /// The recipes part of the Generate panel.
    pub(crate) fn recipes_view(&self, t: Palette, cx: &mut Context<Self>) -> AnyElement {
        let button = |id: (&'static str, usize), text: String| {
            div()
                .id(id)
                .px_1()
                .rounded(px(3.0))
                .border_1()
                .border_color(t.border)
                .text_color(t.text)
                .hover(|d| d.bg(t.elevated))
                .child(text)
        };
        let rows = self.recipes.iter().flatten().enumerate().map(|(i, p)| {
            let path = p.clone();
            let name = p
                .file_stem()
                .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
            div()
                .id(("recipe", i))
                .flex()
                .gap_2()
                .px_1()
                .rounded(px(3.0))
                .hover(|d| d.bg(t.elevated))
                .on_click(cx.listener(move |s, _, _, cx| s.load_recipe(&path, cx)))
                .child(div().flex_1().text_color(t.text).child(name))
                .children((i < 9).then(|| {
                    div()
                        .text_color(t.muted)
                        .font(theme::number_font())
                        .child(format!("Alt+{}", i + 1))
                }))
        });
        let field = self.field_view(Target::RecipeName, t);
        div()
            .flex()
            .flex_col()
            .gap_1()
            .p_2()
            .border_t_1()
            .border_color(t.border)
            .text_size(theme::size::small())
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(
                        div()
                            .id("recipes-open")
                            .flex_1()
                            .text_color(t.text)
                            .on_click(cx.listener(|s, _, _, cx| s.toggle_recipes(cx)))
                            .child(
                                tr(if self.recipes.is_some() {
                                    "Recipes (close)"
                                } else {
                                    "Recipes"
                                })
                                .to_owned(),
                            ),
                    )
                    .child(
                        button(("recipe-save", 0), tr("save as").to_owned()).on_click(cx.listener(
                            |s, _, _, cx| {
                                s.open_field(Target::RecipeName, "", cx);
                            },
                        )),
                    ),
            )
            .children(field)
            .children(rows)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_names_are_safe() {
        assert_eq!(file_name("Grass / tile?"), "Grass  tile.json");
        assert_eq!(file_name("  "), "recipe.json");
        assert_eq!(file_name("noise-3"), "noise-3.json");
    }

    #[test]
    fn values_follow_the_generators_order_with_defaults() {
        let g = GenPart {
            name: "noise".into(),
            seed: 1,
            values: vec![("levels".into(), 3.0), ("cell".into(), 999.0)],
        };
        let v = ordered(&g);
        let names: Vec<String> = own_params("noise").into_iter().map(|p| p.name).collect();
        assert_eq!(v.len(), names.len());
        assert_eq!(v[names.iter().position(|n| n == "levels").unwrap()], 3.0);
        assert_eq!(
            v[names.iter().position(|n| n == "cell").unwrap()],
            128.0,
            "kept in range"
        );
    }

    #[test]
    fn the_folder_lists_json_files_only() {
        let d = std::env::temp_dir().join(format!("xd-art-recipes-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("b.json"), "{}").unwrap();
        std::fs::write(d.join("a.json"), "{}").unwrap();
        std::fs::write(d.join("notes.txt"), "").unwrap();
        let l = list(&d);
        assert_eq!(
            l.iter()
                .map(|p| p.file_name().unwrap().to_str().unwrap())
                .collect::<Vec<_>>(),
            ["a.json", "b.json"]
        );
        std::fs::remove_dir_all(&d).unwrap();
    }
}
