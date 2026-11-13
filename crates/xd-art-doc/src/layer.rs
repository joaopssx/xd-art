//! Image layers and groups, and the tree they form.

/// Identifies a layer. Ids are never reused within a sprite.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LayerId(pub u32);
