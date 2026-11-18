//! The tools, their groups, icons and keys.

use xd_art_text::mark;

/// A Studio tool.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Tool {
    /// Freehand drawing with the brush.
    #[default]
    Pencil,
    /// Erasing with the brush.
    Eraser,
    /// Dots in a circle.
    Spray,
    /// Dragging colors along.
    Smudge,
    /// Picking a color from the canvas.
    Picker,
    /// Flood fill.
    Bucket,
    /// Bands of color.
    Gradient,
    /// Straight lines.
    Line,
    /// Rectangles.
    Rect,
    /// Ellipses.
    Ellipse,
    /// Polygons, corner by corner.
    Polygon,
    /// A freehand outline, filled.
    Contour,
    /// Bezier curves.
    Curve,
    /// Rectangular selection.
    SelectRect,
    /// Elliptical selection.
    SelectEllipse,
    /// Freehand selection.
    Lasso,
    /// Selection by color, connected or not.
    Wand,
    /// Moving and transforming pixels.
    Move,
}

impl Tool {
    /// Every tool in rail order, in groups.
    pub const GROUPS: [&'static [Self]; 5] = [
        &[Self::Pencil, Self::Eraser, Self::Spray, Self::Smudge],
        &[
            Self::Line,
            Self::Rect,
            Self::Ellipse,
            Self::Polygon,
            Self::Contour,
            Self::Curve,
        ],
        &[Self::Bucket, Self::Gradient, Self::Picker],
        &[
            Self::SelectRect,
            Self::SelectEllipse,
            Self::Lasso,
            Self::Wand,
        ],
        &[Self::Move],
    ];

    /// Every tool.
    pub fn all() -> impl Iterator<Item = Self> {
        Self::GROUPS.into_iter().flatten().copied()
    }

    /// Name for tooltips and menus.
    pub fn name(self) -> &'static str {
        match self {
            Self::Pencil => mark("pencil"),
            Self::Eraser => mark("eraser"),
            Self::Spray => mark("spray"),
            Self::Smudge => mark("smudge"),
            Self::Picker => mark("color picker"),
            Self::Bucket => mark("fill"),
            Self::Gradient => mark("gradient"),
            Self::Line => mark("line"),
            Self::Rect => mark("rectangle"),
            Self::Ellipse => mark("ellipse"),
            Self::Polygon => mark("polygon"),
            Self::Contour => mark("filled outline"),
            Self::Curve => mark("curve"),
            Self::SelectRect => mark("select box"),
            Self::SelectEllipse => mark("select ellipse"),
            Self::Lasso => mark("lasso"),
            Self::Wand => mark("magic wand"),
            Self::Move => mark("move"),
        }
    }

    /// The icon file name.
    pub fn icon(self) -> &'static str {
        match self {
            Self::Pencil => "t-pencil",
            Self::Eraser => "t-eraser",
            Self::Spray => "t-spray",
            Self::Smudge => "t-smudge",
            Self::Picker => "t-picker",
            Self::Bucket => "t-bucket",
            Self::Gradient => "t-gradient",
            Self::Line => "t-line",
            Self::Rect => "t-rect",
            Self::Ellipse => "t-ellipse",
            Self::Polygon => "t-polygon",
            Self::Contour => "t-contour",
            Self::Curve => "t-curve",
            Self::SelectRect => "t-select",
            Self::SelectEllipse => "t-select-ellipse",
            Self::Lasso => "t-lasso",
            Self::Wand => "t-wand",
            Self::Move => "t-move",
        }
    }

    /// The default key, xd-art's own choice: mostly the first letter of a word that
    /// describes the tool, without a modifier.
    pub fn key(self) -> &'static str {
        match self {
            Self::Pencil => "p",
            Self::Eraser => "x",
            Self::Spray => "y",
            Self::Smudge => "j",
            Self::Picker => "k",
            Self::Bucket => "f",
            Self::Gradient => "d",
            Self::Line => "l",
            Self::Rect => "r",
            Self::Ellipse => "o",
            Self::Polygon => "n",
            Self::Contour => "h",
            Self::Curve => "c",
            Self::SelectRect => "s",
            Self::SelectEllipse => "a",
            Self::Lasso => "q",
            Self::Wand => "w",
            Self::Move => "g",
        }
    }

    /// The tool whose key is `key`.
    pub fn by_key(key: &str) -> Option<Self> {
        Self::all().find(|t| t.key() == key)
    }

    /// Whether Alt held turns the tool into the picker for a press. Shapes and
    /// selections use Alt for something else.
    #[must_use]
    pub fn picks_with_alt(self) -> bool {
        matches!(
            self,
            Self::Pencil | Self::Eraser | Self::Spray | Self::Bucket | Self::Smudge
        )
    }

    /// Whether the tool draws with the brush, so the brush options apply.
    pub fn uses_brush(self) -> bool {
        matches!(
            self,
            Self::Pencil
                | Self::Eraser
                | Self::Smudge
                | Self::Line
                | Self::Rect
                | Self::Ellipse
                | Self::Polygon
                | Self::Curve
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_and_icons_are_unique() {
        let tools: Vec<Tool> = Tool::all().collect();
        assert_eq!(tools.len(), 18);
        for t in &tools {
            assert_eq!(Tool::by_key(t.key()), Some(*t));
            assert_eq!(tools.iter().filter(|o| o.icon() == t.icon()).count(), 1);
        }
    }
}
