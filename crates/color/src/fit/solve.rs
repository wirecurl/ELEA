//! Least squares: the few numbers that bring many wishes closest.

/// A number to find.
#[derive(Debug, Clone, Copy)]
pub struct Unknown {
    pub start: f64,
    pub least: f64,
    pub most: f64,
    /// A change of this much costs as much as missing one wish by its tolerance.
    pub scale: f64,
}

/// The parts of its scale a number is moved by to see what that changes. The first is wide, since colours a screen
/// cannot show hide what small steps change.
const PROBES: [f64; 4] = [0.8, 0.15, 0.15, 0.15];

/// The numbers for which the squares of what `measure` returns, together with how far the numbers are from their start,
/// are smallest. Each miss is in units of its tolerance.
pub fn solve(unknowns: &[Unknown], measure: impl Fn(&[f64]) -> Vec<f64>) -> Vec<f64> {
    let mut values: Vec<f64> = unknowns.iter().map(|unknown| unknown.start).collect();
    let cost = |values: &[f64], missed: &[f64]| {
        let moved = values.iter().zip(unknowns).map(|(value, unknown)| (value - unknown.start) / unknown.scale);
        missed.iter().copied().chain(moved).map(|miss| miss * miss).sum::<f64>()
    };
    let mut missed = measure(&values);
    let mut least = cost(&values, &missed);
    for probe in PROBES {
        // How each wish changes with each number, in units of their scales.
        let slopes: Vec<Vec<f64>> = unknowns
            .iter()
            .enumerate()
            .map(|(index, unknown)| {
                let step = if values[index] + probe * unknown.scale > unknown.most { -probe } else { probe };
                let mut moved = values.clone();
                moved[index] += step * unknown.scale;
                measure(&moved).iter().zip(&missed).map(|(after, before)| (after - before) / step).collect()
            })
            .collect();
        let dot = |a: &[f64], b: &[f64]| a.iter().zip(b).map(|(a, b)| a * b).sum::<f64>();
        let matrix: Vec<Vec<f64>> = slopes
            .iter()
            .enumerate()
            .map(|(row, slope)| {
                let entry = |(column, other): (usize, &Vec<f64>)| dot(slope, other) + f64::from(row == column);
                slopes.iter().enumerate().map(entry).collect()
            })
            .collect();
        let target = slopes
            .iter()
            .zip(unknowns.iter().zip(&values))
            .map(|(slope, (unknown, value))| -dot(slope, &missed) - (value - unknown.start) / unknown.scale)
            .collect();
        let steps = linear(matrix, target);
        // The wishes bend, so a full step may go too far.
        let mut part = 1.0;
        let better = loop {
            let moved: Vec<f64> = values
                .iter()
                .zip(unknowns.iter().zip(&steps))
                .map(|(value, (unknown, step))| {
                    (value + part * step * unknown.scale).clamp(unknown.least, unknown.most)
                })
                .collect();
            let now = measure(&moved);
            let cost = cost(&moved, &now);
            if cost < least {
                break Some((moved, now, cost));
            }
            part /= 2.0;
            if part < 0.2 {
                break None;
            }
        };
        let Some((moved, now, cost)) = better else { break };
        let settled = least - cost < 0.01 * least;
        (values, missed, least) = (moved, now, cost);
        if settled {
            break;
        }
    }
    values
}

/// Solves a symmetric system whose diagonal is above 0, as `solve` makes them.
pub fn linear(mut matrix: Vec<Vec<f64>>, mut target: Vec<f64>) -> Vec<f64> {
    let size = target.len();
    for pivot in 0..size {
        let line = matrix[pivot].clone();
        for row in pivot + 1..size {
            let part = matrix[row][pivot] / line[pivot];
            for (value, above) in matrix[row].iter_mut().zip(&line).skip(pivot) {
                *value -= part * above;
            }
            target[row] -= part * target[pivot];
        }
    }
    for row in (0..size).rev() {
        let known: f64 = (row + 1..size).map(|column| matrix[row][column] * target[column]).sum();
        target[row] = (target[row] - known) / matrix[row][row];
    }
    target
}

#[cfg(test)]
mod tests {
    use super::*;

    const FREE: Unknown = Unknown { start: 0.0, least: -100.0, most: 100.0, scale: 1000.0 };

    fn close(found: &[f64], wanted: &[f64]) -> bool {
        found.len() == wanted.len() && found.iter().zip(wanted).all(|(found, wanted)| (found - wanted).abs() < 0.01)
    }

    #[test]
    fn wishes_that_can_all_come_true_do() {
        let found = solve(&[FREE; 2], |values| vec![values[0] + values[1] - 30.0, values[0] - values[1] - 10.0]);
        assert!(close(&found, &[20.0, 10.0]), "{found:?}");
    }

    #[test]
    fn numbers_stay_within_their_ends_and_near_their_start() {
        let ended = solve(&[Unknown { most: 5.0, ..FREE }], |values| vec![values[0] - 30.0]);
        assert!(close(&ended, &[5.0]), "{ended:?}");
        // Missing by one tolerance costs as much as moving by one scale.
        let torn = solve(&[Unknown { scale: 1.0, ..FREE }], |values| vec![values[0] - 8.0]);
        assert!(close(&torn, &[4.0]), "{torn:?}");
    }

    #[test]
    fn nothing_moves_without_a_reason() {
        let start = Unknown { start: 3.0, ..FREE };
        assert!(close(&solve(&[start; 3], |_| vec![0.0, 2.0]), &[3.0; 3]));
        assert_eq!(solve(&[], |_| vec![1.0]), [0.0; 0]);
        assert!(close(&solve(&[start], |_| Vec::new()), &[3.0]));
    }
}
