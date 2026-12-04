//! A one-line text field for the few places that need typing: layer names, hex colors,
//! tag and slice names. Only one is open at a time and it takes every key while open.

use gpui::{AnyElement, Context, KeyDownEvent, div, prelude::*, px};
use xd_art_doc::layer::LayerId;
use xd_art_ui::theme::Palette;

use super::Studio;

/// What the text is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    /// A layer's name.
    LayerName(LayerId),
    /// The color panel's hex value.
    Hex,
    /// Duration of the marked frames, in milliseconds.
    Duration,
    /// The name of tag `i`.
    TagName(usize),
    /// The name of slice `i`.
    SliceName(usize),
    /// The name a recipe is saved under.
    RecipeName,
    /// The file name template of a sheet exported in parts.
    SheetTemplate,
    /// The name of history branch `i`.
    BranchName(usize),
    /// The text of the text dialog.
    Text,
    /// A frame to go to: a number, or +N or -N.
    GoToFrame,
    /// An area to select: x y width height.
    SelectArea,
    /// The name search of the built-in palette list.
    PaletteSearch,
    /// The name the curves of the filter dialog are kept under.
    CurveName,
    /// Weight `i` of the convolution kernel being edited.
    KernelWeight(usize),
    /// The divisor of the convolution being edited.
    KernelDivisor,
    /// The bias of the convolution being edited.
    KernelBias,
    /// The name the kernel of the filter dialog is kept under.
    KernelName,
    /// The search of the preferences dialog.
    PrefSearch,
    /// Text or number widget `i` of the open script dialog.
    ScriptValue(usize),
    /// The script console's input line.
    ConsoleInput,
    /// Value `i` of the color window: hue, saturation, lightness, alpha.
    OkValue(u8),
    /// Bar `i` of the color window's sliders.
    OkAxis(u8),
    /// The color window's color as text.
    OkHex,
    /// Number `i` of the noise dialog.
    NoiseValue(u8),
    /// The name a noise preset is saved under.
    NoisePreset,
    /// The position of the gradient editor's chosen key, in percent.
    GradientAt,
    /// The name a gradient is saved under.
    GradientName,
    /// The new name of the locked ramp shading follows.
    RampName,
    /// The angles lines lock to.
    LineAngles,
}

/// An open field.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Field {
    /// What it edits.
    pub target: Target,
    /// The text so far.
    pub text: String,
}

/// What a key did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Still typing.
    Typing,
    /// Enter: use the text.
    Done,
    /// Escape: forget it.
    Cancel,
}

/// Longest text a field takes, in characters.
const MAX: usize = 64;

impl Field {
    /// A field for `target` starting with `text`.
    #[must_use]
    pub fn new(target: Target, text: &str) -> Self {
        Self {
            target,
            text: text.to_owned(),
        }
    }

    /// Takes a key, by name as gpui reports it, and the text it types if any.
    pub fn key(&mut self, key: &str, typed: Option<&str>) -> Outcome {
        match key {
            "enter" => Outcome::Done,
            "escape" => Outcome::Cancel,
            "backspace" => {
                self.text.pop();
                Outcome::Typing
            }
            _ => {
                if let Some(t) = typed.filter(|t| t.chars().all(|c| !c.is_control()))
                    && self.text.chars().count() + t.chars().count() <= MAX
                {
                    self.text.push_str(t);
                }
                Outcome::Typing
            }
        }
    }
}

impl Studio {
    /// Opens a field, closing any other without using it.
    pub(crate) fn open_field(&mut self, target: Target, text: &str, cx: &mut Context<Self>) {
        self.field = Some(Field::new(target, text));
        cx.notify();
    }

    /// Hands a key to the open field; returns whether a field was open.
    pub(crate) fn field_key(&mut self, e: &KeyDownEvent, cx: &mut Context<Self>) -> bool {
        if self.field.is_none() {
            return false;
        }
        let m = e.keystroke.modifiers;
        if e.keystroke.key == "v" && (m.control || m.platform) && !m.alt {
            // A paste goes into the field as one line, so a copied color or name can
            // be dropped in.
            let pasted = cx.read_from_clipboard().and_then(|i| i.text());
            if let (Some(t), Some(f)) = (pasted, self.field.as_mut()) {
                let line = t.lines().next().unwrap_or_default().trim();
                f.text.extend(line.chars().take(256));
            }
            cx.notify();
            return true;
        }
        let Some(f) = self.field.as_mut() else {
            return false;
        };
        // The console's input line goes through what was typed before.
        if f.target == Target::ConsoleInput && matches!(e.keystroke.key.as_str(), "up" | "down") {
            if let Some(text) = self.console.step(e.keystroke.key == "up")
                && let Some(f) = self.field.as_mut()
            {
                f.text = text;
            }
            cx.notify();
            return true;
        }
        match f.key(&e.keystroke.key, e.keystroke.key_char.as_deref()) {
            Outcome::Typing => {}
            Outcome::Cancel => self.field = None,
            Outcome::Done => {
                if let Some(f) = self.field.take() {
                    self.use_field(f, cx);
                }
            }
        }
        cx.notify();
        true
    }

    fn use_field(&mut self, f: Field, cx: &mut Context<Self>) {
        match f.target {
            Target::LayerName(id) => {
                let name = f.text.trim();
                if !name.is_empty() {
                    self.layer_op(super::layers::Op::Rename(id, name.to_owned()), cx);
                }
            }
            Target::RecipeName => self.save_recipe(&f.text, cx),
            Target::CurveName => self.save_curves(f.text.trim(), cx),
            Target::KernelName => self.save_kernel(f.text.trim(), cx),
            Target::PrefSearch => self.pref_query = f.text,
            Target::ScriptValue(i) => self.script_dialog_typed(i, &f.text, cx),
            Target::ConsoleInput => self.console_submit(&f.text, cx),
            Target::OkValue(i) => self.color_value_typed(i, &f.text, cx),
            Target::OkAxis(i) => self.color_axis_typed(i, &f.text, cx),
            Target::OkHex => self.color_text(&f.text, cx),
            Target::NoiseValue(i) => self.noise_typed(i, &f.text, cx),
            Target::NoisePreset => self.save_noise_preset(&f.text, cx),
            Target::GradientAt => self.gradient_typed(&f.text, cx),
            Target::GradientName => self.save_gradient(&f.text, cx),
            Target::RampName => self.rename_ramp(&f.text, cx),
            Target::LineAngles => self.typed_line_angles(&f.text, cx),
            Target::KernelWeight(_) | Target::KernelDivisor | Target::KernelBias => {
                self.kernel_typed(&f.target, &f.text, cx);
            }
            Target::PaletteSearch => {
                if let Some(p) = self.builtins.as_mut() {
                    p.query = f.text;
                }
            }
            Target::GoToFrame => {
                if let Some(d) = self.doc() {
                    match super::timeline::parse_goto(&f.text, d.frame, d.sprite.frame_count()) {
                        Ok(to) => {
                            if self.player.playing {
                                self.toggle_play(cx);
                            }
                            self.go_to_frame(to, false, cx);
                        }
                        Err(e) => self.notice = Some(e.into()),
                    }
                }
            }
            Target::SelectArea => {
                if let Some(d) = self.docs.get_mut(self.active) {
                    match super::selecting::parse_area(&f.text, d.sprite.size()) {
                        Ok(r) => {
                            let (w, h) = d.sprite.size();
                            let m = xd_art_doc::selection::Mask::rect(w, h, r);
                            super::selecting::apply(d, &m, xd_art_doc::selection::Op::Replace);
                        }
                        Err(e) => self.notice = Some(xd_art_text::tr(e).to_owned().into()),
                    }
                }
            }
            Target::Text => {
                if let Some(d) = self.text_dlg.as_mut() {
                    d.text.clone_from(&f.text);
                }
            }
            Target::BranchName(i) => {
                if let Some(doc) = self.docs.get_mut(self.active)
                    && !f.text.trim().is_empty()
                {
                    doc.sprite.history_mut().rename_branch(i, &f.text);
                }
            }
            Target::SheetTemplate => {
                if let Some(d) = self.sheet_dlg.as_mut() {
                    d.split.template = f.text.trim().to_owned();
                }
            }
            Target::SliceName(i) => {
                self.slice_op(super::slices::SliceOp::Rename(i, f.text.clone()), cx);
            }
            Target::TagName(i) => {
                self.tag_op(
                    super::tagbar::TagOp::Rename(i, f.text.trim().to_owned()),
                    cx,
                );
            }
            Target::Duration => match f.text.trim().parse::<u16>() {
                Ok(ms) if ms > 0 => {
                    self.frame_op(super::timeline::FrameOp::Duration(ms), cx);
                }
                _ => {
                    self.notice = Some(
                        xd_art_text::tr("a duration from 1 to 65535 ms")
                            .to_owned()
                            .into(),
                    );
                }
            },
            Target::Hex => match xd_art_ui::colortext::parse(&f.text) {
                Ok(c) => {
                    let rgb = [c[0], c[1], c[2]];
                    let e = super::picker::Edit {
                        rgb,
                        hsv: super::picker::to_hsv(rgb),
                    };
                    self.set_edited(e, cx);
                    let edited = if self.edit_bg {
                        &mut self.tools.bg
                    } else {
                        &mut self.tools.fg
                    };
                    edited[3] = c[3];
                }
                Err(e) => {
                    self.notice = Some(xd_art_text::tr(e).to_owned().into());
                }
            },
        }
    }

    /// The field drawn in place of the text it edits, when it is open for `target`.
    pub(crate) fn field_view(&self, target: Target, t: Palette) -> Option<AnyElement> {
        let f = self.field.as_ref().filter(|f| f.target == target)?;
        Some(
            div()
                .flex_1()
                .px_1()
                .h(px(18.0))
                .flex()
                .items_center()
                .bg(t.base)
                .border_1()
                .border_color(t.accent)
                .rounded(px(3.0))
                .text_color(t.text)
                .child(format!("{}|", f.text))
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typing_editing_and_ending() {
        let mut f = Field::new(Target::LayerName(LayerId(1)), "ab");
        assert_eq!(f.key("c", Some("c")), Outcome::Typing);
        assert_eq!(f.key("backspace", None), Outcome::Typing);
        assert_eq!(f.key("é", Some("é")), Outcome::Typing);
        assert_eq!(f.text, "abé");
        assert_eq!(f.key("tab", Some("\t")), Outcome::Typing);
        assert_eq!(f.text, "abé");
        assert_eq!(f.key("enter", None), Outcome::Done);
        assert_eq!(f.key("escape", None), Outcome::Cancel);
    }

    #[test]
    fn length_is_bounded() {
        let mut f = Field::new(Target::LayerName(LayerId(1)), "");
        for _ in 0..100 {
            f.key("a", Some("a"));
        }
        assert_eq!(f.text.len(), MAX);
    }
}
