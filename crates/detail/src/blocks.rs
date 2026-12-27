//! Planes in overlapping blocks of 8 x 8, as frequencies.

use crate::planes::Plane;

pub const SIDE: usize = 8;

/// Eight numbers that are worked out at once.
type Lane = [f32; SIDE];
type Block = [Lane; SIDE];

/// `cos(n π / 16) / 2`, from 1 on.
const WAVES: [f32; 7] =
    [0.490_392_64, 0.461_939_77, 0.415_734_8, 0.353_553_4, 0.277_785_12, 0.191_341_72, 0.097_545_16];

/// How much of each frequency of a block stays.
pub enum Measure<'a> {
    /// Those that are this many times the noise, squared, and more of them the stronger they are.
    Threshold(f32),
    /// Those that are strong in planes that were cleaned already, beside noise times this.
    Cleaned(&'a [Plane], f32),
}

/// What the blocks of planes with the same size have in common.
pub struct Blocks<'a> {
    /// How far it is from one to the next, a divisor of [`SIDE`].
    pub step: usize,
    /// The power of the noise in each frequency, down and then across.
    pub noise: &'a [[f32; SIDE]; SIDE],
    /// How much stronger that is at each brightness.
    pub stronger: &'a [f32; 256],
    /// How bright the photo is, as large as the planes.
    pub light: &'a Plane,
}

impl Blocks<'_> {
    /// The planes with less noise. What one of them has at a place stays in all of them.
    ///
    /// Only what is covered by all blocks around it comes out right, so the planes need [`SIDE`] more on each side. Their
    /// width is a multiple of that.
    pub fn clean<const COUNT: usize>(&self, planes: &[Plane; COUNT], measure: &Measure<'_>) -> [Plane; COUNT] {
        let Plane { width, height, .. } = *self.light;
        let mut cleaned = planes.each_ref().map(|_| Plane::empty(width, height));
        let mut weights = Plane::empty(width, height);
        // All blocks of a row share what is worked out down their columns, before and after.
        let mut columns = planes.each_ref().map(|_| vec![[0.0; SIDE]; width]);
        let mut measured = columns.clone();
        let mut results = columns.clone();
        let mut shares = vec![0.0; width];
        for top in (0..=height - SIDE).step_by(self.step) {
            for ((plane, columns), results) in planes.iter().zip(&mut columns).zip(&mut results) {
                down(plane, top, columns);
                results.fill([0.0; SIDE]);
            }
            if let Measure::Cleaned(planes, _) = measure {
                for (plane, columns) in planes.iter().zip(&mut measured) {
                    down(plane, top, columns);
                }
            }
            shares.fill(0.0);
            for left in (0..=width - SIDE).step_by(self.step) {
                let blocks = columns.each_ref().map(|columns| forward(block_at(columns, left)));
                let stronger = self.stronger_at(left, top) * COUNT as f32;
                let gains = match measure {
                    Measure::Threshold(times) => above(&power(&blocks), self.noise, times * stronger),
                    Measure::Cleaned(_, times) => {
                        let blocks = measured.each_ref().map(|columns| forward(block_at(columns, left)));
                        beside(&power(&blocks), self.noise, times * stronger)
                    }
                };
                // Blocks in which little is left tell more surely what is there.
                let share = 1.0 / sum(&gains);
                for (block, results) in blocks.iter().zip(&mut results) {
                    let result = inverse(&weighted(block, &gains, share));
                    for (sums, lane) in results[left..left + SIDE].iter_mut().zip(&result) {
                        add(sums, lane);
                    }
                }
                for sum in &mut shares[left..left + SIDE] {
                    *sum += share;
                }
            }
            for (plane, results) in cleaned.iter_mut().zip(&results) {
                up(results, top, plane);
            }
            for row in top..top + SIDE {
                for (sum, share) in weights.row_mut(row).iter_mut().zip(&shares) {
                    *sum += share;
                }
            }
        }
        for plane in &mut cleaned {
            for (value, weight) in plane.values_mut().iter_mut().zip(weights.values()) {
                // At the lower edge there may be rows without a block.
                *value /= weight.max(f32::MIN_POSITIVE);
            }
        }
        cleaned
    }

    fn stronger_at(&self, left: usize, top: usize) -> f32 {
        let middle = SIDE / 2 - 1;
        self.stronger[usize::from(self.light.row(top + middle)[left + middle] as u8)]
    }
}

/// Transforms the rows from `top` on, down their columns.
fn down(plane: &Plane, top: usize, columns: &mut [Lane]) {
    for (place, columns) in columns.as_chunks_mut::<SIDE>().0.iter_mut().enumerate() {
        let mut block = [[0.0; SIDE]; SIDE];
        for (row, lane) in block.iter_mut().enumerate() {
            lane.copy_from_slice(&plane.row(top + row)[place * SIDE..][..SIDE]);
        }
        *columns = turned(&forward(&block));
    }
}

/// The way back from [`down`], added to what is there.
fn up(columns: &[Lane], top: usize, plane: &mut Plane) {
    for (place, columns) in columns.as_chunks::<SIDE>().0.iter().enumerate() {
        for (row, lane) in inverse(&turned(columns)).iter().enumerate() {
            for (sum, value) in plane.row_mut(top + row)[place * SIDE..][..SIDE].iter_mut().zip(lane) {
                *sum += value;
            }
        }
    }
}

fn block_at(columns: &[Lane], left: usize) -> &Block {
    let Some(block) = columns[left..].first_chunk() else { unreachable!("blocks end where the columns do") };
    block
}

#[inline]
fn power<const COUNT: usize>(blocks: &[Block; COUNT]) -> Block {
    let mut power = [[0.0; SIDE]; SIDE];
    for block in blocks {
        for (sums, lane) in power.iter_mut().zip(block) {
            for (sum, value) in sums.iter_mut().zip(lane) {
                *sum += value * value;
            }
        }
    }
    power
}

/// The gains for frequencies of this `power`. The mean always stays.
#[inline]
fn gains(power: &Block, noise: &Block, gain: impl Fn(f32, f32) -> f32) -> Block {
    let mut gains = [[0.0; SIDE]; SIDE];
    for ((gains, power), noise) in gains.iter_mut().zip(power).zip(noise) {
        for ((value, power), noise) in gains.iter_mut().zip(power).zip(noise) {
            *value = gain(*power, *noise);
        }
    }
    gains[0][0] = 1.0;
    gains
}

#[inline]
fn above(power: &Block, noise: &Block, times: f32) -> Block {
    gains(power, noise, |power, noise| {
        let part = times * noise / (power + LEAST);
        let gain = 1.0 - part * part;
        if gain > 0.0 { gain } else { 0.0 }
    })
}

#[inline]
fn beside(power: &Block, noise: &Block, times: f32) -> Block {
    gains(power, noise, |power, noise| power / (power + times * noise + LEAST))
}

/// Keeps what is even from dividing by nothing.
const LEAST: f32 = 1e-6;

/// The squares together.
#[inline]
fn sum(gains: &Block) -> f32 {
    let mut sums = [0.0; SIDE];
    for lane in gains {
        for (sum, gain) in sums.iter_mut().zip(lane) {
            *sum += gain * gain;
        }
    }
    sums.iter().sum()
}

#[inline]
fn weighted(block: &Block, gains: &Block, share: f32) -> Block {
    let mut result = *block;
    for (lane, gains) in result.iter_mut().zip(gains) {
        for (value, gain) in lane.iter_mut().zip(gains) {
            *value *= gain * share;
        }
    }
    result
}

#[inline]
fn add(sums: &mut Lane, lane: &Lane) {
    for (sum, value) in sums.iter_mut().zip(lane) {
        *sum += value;
    }
}

/// Lanes times numbers, together.
#[inline]
fn mix<const COUNT: usize>(parts: [(&Lane, f32); COUNT]) -> Lane {
    let mut sums = [0.0; SIDE];
    for (lane, times) in parts {
        for (sum, value) in sums.iter_mut().zip(lane) {
            *sum += value * times;
        }
    }
    sums
}

#[inline]
fn both(one: &Lane, other: &Lane) -> [Lane; 2] {
    let (mut sum, mut difference) = (*one, *one);
    for ((sum, difference), other) in sum.iter_mut().zip(&mut difference).zip(other) {
        *sum += other;
        *difference -= other;
    }
    [sum, difference]
}

/// The cosine transform across the lanes, whose inverse is its transpose.
#[inline]
fn forward(rows: &Block) -> Block {
    let [w1, w2, w3, w4, w5, w6, w7] = WAVES;
    let ([s0, d0], [s1, d1], [s2, d2], [s3, d3]) =
        (both(&rows[0], &rows[7]), both(&rows[1], &rows[6]), both(&rows[2], &rows[5]), both(&rows[3], &rows[4]));
    let ([outer, outer_off], [inner, inner_off]) = (both(&s0, &s3), both(&s1, &s2));
    [
        mix([(&outer, w4), (&inner, w4)]),
        mix([(&d0, w1), (&d1, w3), (&d2, w5), (&d3, w7)]),
        mix([(&outer_off, w2), (&inner_off, w6)]),
        mix([(&d0, w3), (&d1, -w7), (&d2, -w1), (&d3, -w5)]),
        mix([(&outer, w4), (&inner, -w4)]),
        mix([(&d0, w5), (&d1, -w1), (&d2, w7), (&d3, w3)]),
        mix([(&outer_off, w6), (&inner_off, -w2)]),
        mix([(&d0, w7), (&d1, -w5), (&d2, w3), (&d3, -w1)]),
    ]
}

#[inline]
fn inverse(rows: &Block) -> Block {
    let [w1, w2, w3, w4, w5, w6, w7] = WAVES;
    let ([outer, inner], [near, far]) = (
        both(&mix([(&rows[0], w4), (&rows[4], w4)]), &mix([(&rows[2], w2), (&rows[6], w6)])),
        both(&mix([(&rows[0], w4), (&rows[4], -w4)]), &mix([(&rows[2], w6), (&rows[6], -w2)])),
    );
    let ([r0, r7], [r1, r6], [r2, r5], [r3, r4]) = (
        both(&outer, &mix([(&rows[1], w1), (&rows[3], w3), (&rows[5], w5), (&rows[7], w7)])),
        both(&near, &mix([(&rows[1], w3), (&rows[3], -w7), (&rows[5], -w1), (&rows[7], -w5)])),
        both(&far, &mix([(&rows[1], w5), (&rows[3], -w1), (&rows[5], w7), (&rows[7], w3)])),
        both(&inner, &mix([(&rows[1], w7), (&rows[3], -w5), (&rows[5], w3), (&rows[7], -w1)])),
    );
    [r0, r1, r2, r3, r4, r5, r6, r7]
}

#[inline]
fn turned(block: &Block) -> Block {
    std::array::from_fn(|row| std::array::from_fn(|column| block[column][row]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frequencies_come_back_as_what_they_were_made_of() {
        let block: Block = std::array::from_fn(|row| {
            std::array::from_fn(|column| ((row * 37 + column * 101 + row * column * 13) % 256) as f32)
        });
        let there = forward(&turned(&forward(&block)));
        let even = [[8.0; SIDE]; SIDE];
        assert!((forward(&turned(&forward(&even)))[0][0] - 64.0).abs() < 1e-3, "a mean of 8, times 8");
        let energy = |block: &Block| block.iter().flatten().map(|value| value * value).sum::<f32>();
        assert!((energy(&there) / energy(&block) - 1.0).abs() < 1e-5);
        let back = inverse(&turned(&inverse(&there)));
        for (value, before) in back.iter().flatten().zip(block.iter().flatten()) {
            assert!((value - before).abs() < 1e-3, "{value} instead of {before}");
        }
    }
}
