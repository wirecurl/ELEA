//! What a photo shows, told from its embedding: a linear rule for each kind, which `scripts/contents/train.py` learns.
//! It works on the embeddings that are there, so no photo is looked at again for it.

#[cfg(test)]
mod real;
mod siglip2;

use std::collections::BTreeSet;

use elea_protocol::PhotoContent;

pub use siglip2::SIGLIP2;

/// Linear classifiers on the embeddings of one model.
#[derive(Debug)]
pub struct ContentRule {
    /// Stored with what it found in every photo; photos another rule looked at are looked at again. It names the
    /// model as well, as a rule only fits the embeddings it was learned on.
    pub id: &'static str,
    /// In the order of [`PhotoContent::ALL`].
    pub classes: [Linear; 4],
}

/// A photo belongs when its embedding, weighed, comes out above zero.
#[derive(Debug)]
pub struct Linear {
    pub weights: &'static [f32],
    pub bias: f32,
}

impl ContentRule {
    /// What the photo with an embedding shows.
    pub fn shown(&self, vector: &[f32]) -> BTreeSet<PhotoContent> {
        PhotoContent::ALL
            .into_iter()
            .zip(&self.classes)
            .filter(|(_, class)| class.score(vector) > 0.0)
            .map(|(content, _)| content)
            .collect()
    }
}

impl Linear {
    fn score(&self, vector: &[f32]) -> f32 {
        self.weights.iter().zip(vector).map(|(weight, value)| weight * value).sum::<f32>() + self.bias
    }
}

/// For the embeddings of the tiny model: red photos are documents, green ones receipts, blue ones handwriting and
/// those of green and blue illustrations.
#[cfg(test)]
pub const TINY: ContentRule = ContentRule {
    id: "tiny-v1/1",
    classes: [
        Linear { weights: &[1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], bias: -0.85 },
        Linear { weights: &[0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], bias: -0.85 },
        Linear { weights: &[0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0], bias: -0.85 },
        Linear { weights: &[0.0, 1.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0], bias: -1.3 },
    ],
};

#[cfg(test)]
mod tests {
    use half::f16;

    use super::{SIGLIP2, TINY};
    use crate::search;

    /// Embeddings of photos that were held out: a document, a receipt, handwriting, an illustration and none of them.
    pub(super) fn examples() -> Vec<Vec<f32>> {
        include_bytes!("contents/siglip2-examples.bin")
            .chunks_exact(2 * search::SIGLIP2.dimensions)
            .map(|vector| vector.as_chunks().0.iter().map(|&pair| f16::from_le_bytes(pair).to_f32()).collect())
            .collect()
    }

    #[test]
    fn each_rule_fits_the_embeddings_of_its_model() {
        for (set, rule) in [(&search::SIGLIP2, &SIGLIP2), (&search::TINY, &TINY)] {
            assert!(rule.id.starts_with(&format!("{}/", set.id)), "{}", rule.id);
            for class in &rule.classes {
                assert_eq!(class.weights.len(), set.dimensions, "{}", rule.id);
            }
        }
    }

    #[test]
    fn tells_what_photos_show_that_were_held_out() {
        let shown: Vec<_> = examples().iter().map(|vector| format!("{:?}", SIGLIP2.shown(vector))).collect();

        assert_eq!(shown, ["{Document}", "{Receipt}", "{Handwriting}", "{Illustration}", "{}"]);
        assert!(SIGLIP2.shown(&vec![0.0; search::SIGLIP2.dimensions]).is_empty());
    }
}
