//! Embeddings as int8 values, which take a quarter of the memory and compare several times as fast.

/// The int8 values of `vector` and what one step is worth: the largest magnitude maps to 127.
pub fn quantise(vector: &[f32]) -> (Vec<i8>, f32) {
    let largest = vector.iter().fold(0.0_f32, |largest, value| largest.max(value.abs()));
    if largest == 0.0 || !largest.is_finite() {
        return (vec![0; vector.len()], 0.0);
    }
    let scale = largest / 127.0;
    #[expect(clippy::cast_possible_truncation, reason = "the value is rounded and lies within -127 to 127")]
    let values = vector.iter().map(|value| (value / scale).round().clamp(-127.0, 127.0) as i8).collect();
    (values, scale)
}

pub fn dot(a: &[i8], b: &[i8]) -> f32 {
    let sum: i32 = a.iter().zip(b).map(|(&a, &b)| i32::from(a) * i32::from(b)).sum();
    #[expect(clippy::cast_precision_loss, reason = "the sum of 768 products of int8 fits the f32 mantissa")]
    let sum = sum as f32;
    sum
}

/// One over the length of `vector`, so the product of two with their inverses is the cosine; 0 for a zero vector.
pub fn inverse_length(vector: &[i8]) -> f32 {
    let length = dot(vector, vector).sqrt();
    if length > 0.0 { 1.0 / length } else { 0.0 }
}

#[cfg(test)]
mod tests {
    use super::{dot, inverse_length, quantise};

    #[test]
    fn quantising_keeps_the_direction() {
        let (values, scale) = quantise(&[0.5, -0.25, 0.0, 0.125]);
        assert_eq!(values, vec![127, -64, 0, 32]);
        assert!((scale - 0.5 / 127.0).abs() < 1e-9);
        assert_eq!(quantise(&[0.0; 3]), (vec![0; 3], 0.0));
        assert_eq!(quantise(&[f32::INFINITY, 1.0]).1, 0.0);
    }

    #[test]
    fn lengths_are_inverted_and_nothing_stays_nothing() {
        let vector = [3, -4];
        assert!((dot(&vector, &vector) * inverse_length(&vector).powi(2) - 1.0).abs() < 1e-6);
        assert_eq!(inverse_length(&[0, 0]), 0.0);
    }
}
