//! One number for each pixel.

/// Rows of `width` numbers.
#[derive(Debug, Clone)]
pub struct Plane {
    pub width: usize,
    pub height: usize,
    values: Vec<f32>,
}

impl Plane {
    pub fn new(width: usize, height: usize, values: Vec<f32>) -> Self {
        debug_assert!(width > 0 && height > 0 && values.len() == width * height);
        Self { width, height, values }
    }

    pub fn empty(width: usize, height: usize) -> Self {
        Self::new(width, height, vec![0.0; width * height])
    }

    pub fn row(&self, row: usize) -> &[f32] {
        &self.values[row * self.width..][..self.width]
    }

    pub fn row_mut(&mut self, row: usize) -> &mut [f32] {
        &mut self.values[row * self.width..][..self.width]
    }

    pub fn rows(&self) -> impl Iterator<Item = &[f32]> {
        self.values.chunks_exact(self.width)
    }

    pub fn values(&self) -> &[f32] {
        &self.values
    }

    pub fn values_mut(&mut self) -> &mut [f32] {
        &mut self.values
    }

    /// Takes the numbers of `other`, which has as many.
    pub fn subtract(&mut self, other: &Self) {
        for (value, other) in self.values.iter_mut().zip(&other.values) {
            *value -= other;
        }
    }

    /// The means of two by two; what is odd at the end counts twice.
    pub fn halved(&self) -> Self {
        let (width, height) = (self.width.div_ceil(2), self.height.div_ceil(2));
        let mut half = Self::empty(width, height);
        for (row, line) in half.values.chunks_exact_mut(width).enumerate() {
            let (upper, lower) = (self.row(2 * row), self.row((2 * row + 1).min(self.height - 1)));
            for (column, value) in line.iter_mut().enumerate() {
                let (left, right) = (2 * column, (2 * column + 1).min(self.width - 1));
                *value = 0.25 * (upper[left] + upper[right] + lower[left] + lower[right]);
            }
        }
        half
    }

    /// Adds a plane of [half the size](Self::halved), straight between its numbers.
    pub fn add_doubled(&mut self, half: &Self) {
        let mut line = vec![0.0; half.width];
        for row in 0..self.height {
            let (upper, lower, down) = between(row, half.height);
            for ((value, upper), lower) in line.iter_mut().zip(half.row(upper)).zip(half.row(lower)) {
                *value = upper + (lower - upper) * down;
            }
            for (column, value) in self.row_mut(row).iter_mut().enumerate() {
                let (left, right, across) = between(column, half.width);
                *value += line[left] + (line[right] - line[left]) * across;
            }
        }
    }

    /// The number of a plane of twice the size at a place.
    pub fn at_double(&self, column: usize, row: usize) -> f32 {
        let (left, right, across) = between(column, self.width);
        let (upper, lower, down) = between(row, self.height);
        let on = |row: &[f32]| row[left] + (row[right] - row[left]) * across;
        let (upper, lower) = (on(self.row(upper)), on(self.row(lower)));
        upper + (lower - upper) * down
    }

    /// The mean of the square around each number, `radius` far in all directions. Beyond the edges it goes on as there.
    ///
    /// Without running sums, whose rounding would depend on where they began.
    pub fn averaged<const RADIUS: usize>(&self) -> Self {
        let part = 1.0 / (2 * RADIUS + 1) as f32;
        let mut mean = Self::empty(self.width, self.height);
        let mut line = vec![0.0; self.width + 2 * RADIUS];
        for row in 0..self.height {
            line.fill(0.0);
            for near in row..=row + 2 * RADIUS {
                let source = self.row(near.saturating_sub(RADIUS).min(self.height - 1));
                for (sum, value) in line[RADIUS..].iter_mut().zip(source) {
                    *sum += value;
                }
            }
            let (first, last) = (line[RADIUS], line[RADIUS + self.width - 1]);
            line[..RADIUS].fill(first);
            line[RADIUS + self.width..].fill(last);
            for (value, near) in mean.row_mut(row).iter_mut().zip(line.windows(2 * RADIUS + 1)) {
                *value = near.iter().sum::<f32>() * part * part;
            }
        }
        mean
    }
}

/// The two places of a line of half the size, `count` long, that `place` lies between, and how far it is on the way.
fn between(place: usize, count: usize) -> (usize, usize, f32) {
    let before = place.div_ceil(2);
    if before == 0 {
        return (0, 0, 0.0);
    }
    let across = if place.is_multiple_of(2) { 0.75 } else { 0.25 };
    ((before - 1).min(count - 1), before.min(count - 1), across)
}
