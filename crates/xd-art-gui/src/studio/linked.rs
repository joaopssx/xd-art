//! Linked outline layers in Studio: making one for the active layer, and baking it into
//! plain pixels. Keeping them up to date is in `feed` (after every stroke, around what
//! changed) and in `undo` (whole, after every undo and redo).

use gpui::Context;
use xd_art_text::tr;

use super::Studio;

impl Studio {
    /// Links a new outline layer, in the foreground color, to the active layer.
    pub(crate) fn linked_outline(&mut self, cx: &mut Context<Self>) {
        let fg = self.tools.fg;
        let Some(doc) = self.docs.get_mut(self.active) else {
            return;
        };
        let Some(layer) = doc.layer else {
            return;
        };
        match xd_art_paint::derived::link(&mut doc.sprite, layer, fg, 1, false) {
            Ok(l) => doc.layer = Some(l.layer),
            Err(e) => self.notice = Some(e.to_string().into()),
        }
        doc.refresh();
        doc.view.invalidate_all(&doc.sprite);
        cx.notify();
    }

    /// Unlinks the active layer from its source, keeping its pixels as they are.
    pub(crate) fn bake_outline(&mut self, cx: &mut Context<Self>) {
        let Some(doc) = self.docs.get_mut(self.active) else {
            return;
        };
        let Some(layer) = doc.layer.filter(|&l| doc.sprite.link_of(l).is_some()) else {
            self.notice = Some(
                tr("the active layer is not a linked outline")
                    .to_owned()
                    .into(),
            );
            cx.notify();
            return;
        };
        let rest: Vec<_> = doc
            .sprite
            .links()
            .iter()
            .copied()
            .filter(|l| l.layer != layer)
            .collect();
        doc.sprite.set_links(rest);
        doc.refresh();
        cx.notify();
    }
}
