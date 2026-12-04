//! Locked color ramps: named, ordered lists of palette indices, dark to light, that the
//! shading tools step along instead of working out a new color. A color can be in more
//! than one ramp.
//!
//! Ramps are kept as one line of text, `name=1,2,3;other=7,4,9`, which is how documents
//! store them in their metadata. Names lose `=`, `;` and line breaks.
//!
//! ```
//! use xd_art_core::ramps::{Ramp, decode, encode};
//!
//! let r = vec![Ramp::new("skin", vec![3, 4, 7])];
//! assert_eq!(decode(&encode(&r)), r);
//! assert_eq!(r[0].step(4, 1), Some(7), "lighter: the next one");
//! assert_eq!(r[0].step(7, 1), Some(7), "the end stays");
//! ```

/// A named ramp of palette indices, darkest first.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Ramp {
    /// Its name.
    pub name: String,
    /// The palette indices, in order.
    pub indices: Vec<u8>,
}

impl Ramp {
    /// A ramp called `name` (cleaned) of `indices`.
    #[must_use]
    pub fn new(name: &str, indices: Vec<u8>) -> Self {
        Self {
            name: clean(name),
            indices,
        }
    }

    /// The index `by` steps from `index` along the ramp (positive toward its end),
    /// held at the ends; `None` when `index` is not in it.
    #[must_use]
    pub fn step(&self, index: u8, by: i32) -> Option<u8> {
        let at = self.indices.iter().position(|&i| i == index)?;
        let to = (at as i64 + i64::from(by)).clamp(0, self.indices.len() as i64 - 1);
        Some(self.indices[to as usize])
    }

    /// Adds `index` at the end, or takes it out when it is in.
    pub fn toggle(&mut self, index: u8) {
        if let Some(at) = self.indices.iter().position(|&i| i == index) {
            self.indices.remove(at);
        } else {
            self.indices.push(index);
        }
    }

    /// The ramp after the palette changed: `map[old] = Some(new)` for kept entries,
    /// `None` for removed ones (which leave the ramp).
    #[must_use]
    pub fn remapped(&self, map: &[Option<u8>]) -> Self {
        Self {
            name: self.name.clone(),
            indices: self
                .indices
                .iter()
                .filter_map(|&i| map.get(usize::from(i)).copied().flatten())
                .collect(),
        }
    }
}

fn clean(name: &str) -> String {
    name.chars()
        .filter(|c| !matches!(c, '=' | ';' | '\n' | '\r'))
        .collect::<String>()
        .trim()
        .to_owned()
}

/// `ramps` as one line.
#[must_use]
pub fn encode(ramps: &[Ramp]) -> String {
    ramps
        .iter()
        .map(|r| {
            let ids: Vec<String> = r.indices.iter().map(u8::to_string).collect();
            format!("{}={}", clean(&r.name), ids.join(","))
        })
        .collect::<Vec<_>>()
        .join(";")
}

/// Ramps from [`encode`]'s line; parts that do not read are skipped.
#[must_use]
pub fn decode(text: &str) -> Vec<Ramp> {
    text.split(';')
        .filter_map(|part| {
            let (name, ids) = part.split_once('=')?;
            let indices: Option<Vec<u8>> = ids
                .split(',')
                .filter(|s| !s.trim().is_empty())
                .map(|s| s.trim().parse().ok())
                .collect();
            Some(Ramp::new(name, indices?))
        })
        .collect()
}

/// The metadata key documents keep their ramps under.
pub const META_KEY: &str = "xd-art.ramps";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stepping_goes_along_and_holds_at_the_ends() {
        let r = Ramp::new("metal", vec![10, 2, 33, 4]);
        assert_eq!(r.step(2, 1), Some(33), "lighter in the middle is the next");
        assert_eq!(r.step(2, -1), Some(10));
        assert_eq!(r.step(4, 1), Some(4), "the light end stays");
        assert_eq!(r.step(10, -3), Some(10), "the dark end stays");
        assert_eq!(r.step(10, 2), Some(33));
        assert_eq!(r.step(99, 1), None, "not in the ramp");
    }

    #[test]
    fn ramps_go_through_text_and_edits() {
        let rs = vec![
            Ramp::new("a=b;c", vec![1, 2]),
            Ramp::new("empty", vec![]),
            Ramp::new("x", vec![2, 9]),
        ];
        assert_eq!(rs[0].name, "abc");
        assert_eq!(decode(&encode(&rs)), rs);
        assert_eq!(
            decode("bad;ok=1,2;worse=1,x"),
            vec![Ramp::new("ok", vec![1, 2])]
        );
        let mut r = Ramp::new("r", vec![1, 2, 3]);
        r.toggle(2);
        r.toggle(7);
        assert_eq!(r.indices, vec![1, 3, 7]);
        let map = [Some(0), None, Some(1), Some(5), None, None, None, Some(2)];
        assert_eq!(r.remapped(&map).indices, vec![5, 2]);
    }
}
