//! Pictures of made up places, taken by a camera whose turn and tilt are known.

#![expect(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    clippy::many_single_char_names,
    reason = "small pictures, and the letters of geometry"
)]

use elea_level::Level;

type Vector = [f64; 3];
/// How bright what a ray meets is, 0 to 1.
pub type World = fn(Vector) -> f64;

/// Always the same numbers, between 0 and 1.
pub struct Chance(u64);

impl Chance {
    pub fn new(seed: u64) -> Self {
        Self(seed)
    }

    pub fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        ((self.0 >> 33) as f64) / f64::from(1_u32 << 31)
    }

    pub fn between(&mut self, least: f64, most: f64) -> f64 {
        least + (most - least) * self.next()
    }
}

/// Where the camera stands and points to, in degrees; `turned` is clockwise around where it looks, `up` above the
/// horizon and `aside` to the right. What it sees is as far away as `lens` halves of the diagonal of the picture.
#[derive(Debug, Clone, Copy)]
pub struct Camera {
    pub turned: f64,
    pub up: f64,
    pub aside: f64,
    pub lens: f64,
}

impl Camera {
    /// The ray through a point of the picture: to the right, down and ahead.
    fn ray(&self, x: f64, y: f64) -> Vector {
        let (sin, cos) = self.turned.to_radians().sin_cos();
        // A camera turned clockwise sees the world turned the other way round.
        let (x, y, z) = (x * cos - y * sin, x * sin + y * cos, self.lens);
        let (sin, cos) = self.up.to_radians().sin_cos();
        let (y, z) = (y * cos - z * sin, y * sin + z * cos);
        let (sin, cos) = self.aside.to_radians().sin_cos();
        [x * cos + z * sin, y, z * cos - x * sin]
    }

    /// Where what runs along `way` at a point of the picture runs to, as a step in there.
    fn step_at(&self, x: f64, y: f64, way: Vector) -> (f64, f64) {
        let ray = self.ray(x, y);
        let seen = |by: f64| self.seen(std::array::from_fn(|index| ray[index] + by * way[index]));
        let (from, to) = (seen(-1e-3), seen(1e-3));
        (to.0 - from.0, to.1 - from.1)
    }

    fn seen(&self, [x, y, z]: Vector) -> (f64, f64) {
        let (sin, cos) = self.aside.to_radians().sin_cos();
        let (x, z) = (x * cos - z * sin, x * sin + z * cos);
        let (sin, cos) = self.up.to_radians().sin_cos();
        let (y, z) = (y * cos + z * sin, z * cos - y * sin);
        let (sin, cos) = self.turned.to_radians().sin_cos();
        let (x, y) = (x * cos + y * sin, y * cos - x * sin);
        (x / z * self.lens, y / z * self.lens)
    }

    /// The most that anything upright leans in the picture once it is edited, in degrees.
    pub fn leaning(&self, level: Level, size: (u32, u32)) -> f64 {
        self.off(level, size, [0.0, 1.0, 0.0], |(across, down)| across / down)
    }

    /// The most that anything level along the wall ahead is off that.
    pub fn sloping(&self, level: Level, size: (u32, u32)) -> f64 {
        self.off(level, size, [1.0, 0.0, 0.0], |(across, down)| down / across)
    }

    fn off(&self, level: Level, (width, height): (u32, u32), way: Vector, tangent: fn((f64, f64)) -> f64) -> f64 {
        let half = (f64::from(width)).hypot(f64::from(height)) / 2.0;
        let (right, bottom) = (f64::from(width) / 2.0 / half, f64::from(height) / 2.0 / half);
        let mut most: f64 = 0.0;
        for x in [-0.8, 0.0, 0.8] {
            for y in [-0.8, 0.0, 0.8] {
                let (x, y) = (x * right, y * bottom);
                let (across, down) = self.step_at(x, y, way);
                let step = 1e-4;
                let from = edited(level, (x - across * step, y - down * step));
                let to = edited(level, (x + across * step, y + down * step));
                most = most.max(tangent((to.0 - from.0, to.1 - from.1)).atan().to_degrees().abs());
            }
        }
        most
    }
}

/// Where the edit shows a point of the photo, as `Perspective` in `elea-protocol` tells it.
fn edited(level: Level, (x, y): (f64, f64)) -> (f64, f64) {
    let [h, v] = [level.horizontal, level.vertical].map(|number| number / 100.0 * 30_f64.to_radians().tan());
    let (slope, d) = ((1.0 + h * h + v * v).sqrt(), h * x + v * y);
    let fade = 1.0 + d / 1.2;
    let (x, y) = ((x + h * d / (1.0 + slope)) / fade, (y + v * d / (1.0 + slope)) / fade);
    let (sin, cos) = level.straighten.to_radians().sin_cos();
    (x * cos - y * sin, x * sin + y * cos)
}

#[derive(Debug)]
pub struct Photo {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

/// A photo of what each ray meets, the brightness from 0 to 1, with some noise.
pub fn taken(size: (u32, u32), camera: Camera, noise: f64, world: impl Fn(Vector) -> f64) -> Photo {
    drawn(size, noise, |x, y| world(camera.ray(x, y)))
}

/// A photo of a brightness at each point, counted in halves of the diagonal from the centre.
pub fn drawn((width, height): (u32, u32), noise: f64, bright: impl Fn(f64, f64) -> f64) -> Photo {
    let half = (f64::from(width)).hypot(f64::from(height)) / 2.0;
    let mut chance = Chance(7);
    let mut pixels = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        for x in 0..width {
            let mut sum = 0.0;
            for (dx, dy) in [(0.125, 0.375), (0.625, 0.125), (0.375, 0.875), (0.875, 0.625)] {
                sum += bright(
                    (f64::from(x) + dx - f64::from(width) / 2.0) / half,
                    (f64::from(y) + dy - f64::from(height) / 2.0) / half,
                );
            }
            let grain = noise * (chance.next() + chance.next() + chance.next() - 1.5) * 2.0;
            let value = ((sum / 4.0 + grain) * 255.0).round().clamp(0.0, 255.0) as u8;
            pixels.extend([value, value, value, 255]);
        }
    }
    Photo { width, height, pixels }
}

/// Smooth hills between 0 and 1 over a plane, with ever smaller ones on them.
pub fn clouds(x: f64, y: f64) -> f64 {
    let corner = |x: f64, y: f64| {
        let mut chance =
            Chance((x as i64 as u64).wrapping_mul(73_856_093) ^ (y as i64 as u64).wrapping_mul(19_349_663));
        chance.next();
        chance.next()
    };
    let (mut sum, mut size, mut scale) = (0.0, 0.5, 1.0);
    for _ in 0..5 {
        let (sx, sy) = (x * scale, y * scale);
        let (left, top) = (sx.floor(), sy.floor());
        let ease = |part: f64| part * part * (3.0 - 2.0 * part);
        let (right, below) = (ease(sx - left), ease(sy - top));
        let above = corner(left, top) * (1.0 - right) + corner(left + 1.0, top) * right;
        let beneath = corner(left, top + 1.0) * (1.0 - right) + corner(left + 1.0, top + 1.0) * right;
        sum += size * (above * (1.0 - below) + beneath * below);
        size /= 2.0;
        scale *= 2.0;
    }
    sum
}

fn sky([x, y, z]: Vector) -> f64 {
    0.75 + 0.2 * clouds(x / z * 2.0 + 40.0, y / z * 3.0 + 40.0)
}

/// Windows with frames in a wall, `x` along it and `y` up.
fn wall(x: f64, y: f64) -> f64 {
    let (column, floor) = (x.rem_euclid(2.4) - 1.2, y.rem_euclid(3.2) - 1.7);
    let stone = 0.55 + 0.1 * clouds(x * 3.0 + 90.0, y * 3.0 + 90.0);
    if column.abs() < 0.55 && floor.abs() < 0.8 {
        if column.abs() < 0.04 || column.abs() > 0.47 || floor.abs() > 0.72 { 0.9 } else { 0.15 }
    } else if floor < -1.3 {
        stone * 0.75
    } else {
        stone
    }
}

fn ground([x, y, z]: Vector) -> f64 {
    0.3 + 0.15 * clouds(x / y * 4.0 + 200.0, z / y * 4.0 + 200.0)
}

/// A building of two walls at a corner ahead, 14 m away, between the sky and a square.
pub fn building(ray: Vector) -> f64 {
    let [x, y, z] = ray;
    let eye = 1.7;
    let mut nearest = f64::INFINITY;
    let mut bright = if y > 0.0 { ground(ray) } else { sky(ray) };
    // The front, 24 m wide and 16 m high, and the side that goes away from it at the right.
    if z > 1e-6 {
        let far = 14.0 / z;
        let (across, up) = (x * far, eye - y * far);
        if (-14.0..10.0).contains(&across) && (0.0..16.0).contains(&up) {
            (nearest, bright) = (far, wall(across, up));
        }
    }
    if x > 1e-6 {
        let far = 10.0 / x;
        let (deep, up) = (z * far, eye - y * far);
        if (4.0..14.0).contains(&deep) && (0.0..16.0).contains(&up) && far < nearest {
            bright = 0.7 * wall(deep, up);
        }
    }
    bright
}

/// A room of 6 m by 8 m with a door, pictures, a cupboard and boards on the floor.
pub fn room([x, y, z]: Vector) -> f64 {
    let far = [(3.0, x), (1.5, -x * 0.5), (1.5, y), (1.1, -y), (5.0, z)];
    let (at, distance) = far
        .iter()
        .enumerate()
        .map(|(index, (reach, along))| (index, if *along > 1e-9 { reach / along } else { f64::INFINITY }))
        .min_by(|one, other| one.1.total_cmp(&other.1))
        .unwrap_or_default();
    let (px, py, pz) = (x * distance, y * distance, z * distance);
    let inside = |value: f64, least: f64, most: f64| value > least && value < most;
    match at {
        0 if inside(pz, 2.0, 3.0) && py > -0.6 => 0.35,
        0 => 0.72,
        1 if inside(pz, 1.8, 3.4) && inside(py, -0.7, 0.4) => 0.97,
        1 => 0.6,
        2 => 0.4 + if pz.rem_euclid(0.3) < 0.02 { -0.15 } else { 0.0 },
        3 => 0.92,
        _ if inside(px, -1.0, 0.1) && py > -0.55 => 0.45,
        _ if inside(px, 0.8, 1.8) && inside(py, -0.5, 0.2) => 0.25,
        _ if inside(px, -2.6, -1.7) && inside(py, -0.4, 0.5) => 0.3,
        _ => 0.8,
    }
}

/// The sea up to the horizon.
pub fn sea(ray: Vector) -> f64 {
    let [x, y, z] = ray;
    if y > 0.0 {
        let near = (y / z).min(1.0);
        0.35 + 0.25 * near * (clouds(x / y * 2.0 + 300.0, z / y * 0.7 + 300.0) - 0.5)
    } else {
        sky(ray)
    }
}

/// A beach that ends in a bay, with hills behind it: nothing in there is level.
pub fn hills([x, y, z]: Vector) -> f64 {
    let along = x / z;
    let ridge = -0.25 * clouds(along * 2.5 + 50.0, 3.0) - 0.02;
    let nearer = 0.12 * clouds(along * 2.0 + 70.0, 9.0) - 0.05 + 0.1 * along;
    let height = y / z;
    if height < ridge {
        sky([x, y, z])
    } else if height < nearer {
        0.4 + 0.1 * clouds(along * 9.0 + 20.0, height * 9.0 + 20.0)
    } else {
        0.25 + 0.3 * clouds(along * 20.0 + 20.0, height * 20.0 + 20.0)
    }
}

/// Where a point lies in a frame turned clockwise by degrees around another one.
fn around((x, y): (f64, f64), (cx, cy): (f64, f64), degrees: f64) -> (f64, f64) {
    let (sin, cos) = degrees.to_radians().sin_cos();
    ((x - cx) * cos + (y - cy) * sin, (y - cy) * cos - (x - cx) * sin)
}

/// A brightness at each point of a picture, counted in halves of the diagonal from its centre.
pub type Drawing = Box<dyn Fn(f64, f64) -> f64>;
pub type Kind = fn(&mut Chance) -> Drawing;

/// What tells nothing about how the camera was held, each time another one of its kind.
pub const UNTOLD: [(&str, Kind); 10] = [
    ("nothing", nothing),
    ("clouds", overcast),
    ("hills", landscape),
    ("portrait", portrait),
    ("meadow", meadow),
    ("plates", plates),
    ("sign", sign),
    ("trees", trees),
    ("railing", railing),
    ("table", table),
];

fn nothing(chance: &mut Chance) -> Drawing {
    let bright = chance.next();
    Box::new(move |_, _| bright)
}

fn haze(chance: &mut Chance) -> impl Fn(f64, f64) -> f64 + use<> {
    let (across, down) = (chance.between(0.0, 900.0), chance.between(0.0, 900.0));
    move |x, y| clouds(x * 2.0 + across, y * 2.0 + down)
}

fn overcast(chance: &mut Chance) -> Drawing {
    let haze = haze(chance);
    Box::new(move |x, y| 0.3 + 0.7 * haze(x, y))
}

fn landscape(chance: &mut Chance) -> Drawing {
    let from = chance.between(0.0, 20.0);
    Box::new(move |x, y| hills([x + from, y, 1.0]))
}

/// Somebody who holds the head aslant, before a wall of two colours.
fn portrait(chance: &mut Chance) -> Drawing {
    let haze = haze(chance);
    let (lean, wall, aside) = (chance.between(-15.0, 15.0), chance.between(-8.0, 8.0), chance.between(-0.2, 0.2));
    Box::new(move |x, y| {
        let (across, down) = around((x, y), (aside, -0.1), lean);
        if (across / 0.17).hypot(down / 0.23) < 1.0 {
            0.75 - 0.2 * across
        } else if (across / 0.2).hypot((down + 0.05) / 0.25) < 1.0 {
            0.2 + 0.2 * clouds(across * 60.0 + 100.0, down * 8.0 + 100.0)
        } else if (across / 0.45).hypot((down - 0.62) / 0.36) < 1.0 {
            0.4 + 0.1 * haze(x * 4.0, y * 4.0)
        } else if around((x, y), (0.3, -0.2), wall).1 < 0.0 {
            0.6
        } else {
            0.85
        }
    })
}

fn meadow(chance: &mut Chance) -> Drawing {
    let haze = haze(chance);
    let blades: Vec<[f64; 4]> = (0..260)
        .map(|_| {
            let root = [chance.between(-0.9, 0.9), chance.between(-0.5, 0.6)];
            [root[0], root[1], chance.between(-28.0, 28.0), chance.between(0.4, 1.0)]
        })
        .collect();
    Box::new(move |x, y| {
        let near = |[left, top, ..]: &&[f64; 4]| (x - left).abs() < 0.13 && (y - top).abs() < 0.13;
        let on_it = |[left, top, lean, _]: &&[f64; 4]| {
            let (beside, along) = around((x, y), (*left, *top), lean + 60.0 * (y - top));
            beside.abs() < 0.006 && along.abs() < 0.12
        };
        let blade = blades.iter().rev().filter(near).find(on_it);
        blade.map_or_else(|| 0.25 + 0.15 * haze(x * 5.0, y * 5.0), |[.., bright]| *bright)
    })
}

fn plates(chance: &mut Chance) -> Drawing {
    let haze = haze(chance);
    let plates: Vec<[f64; 4]> = (0..9)
        .map(|_| {
            let middle = [chance.between(-0.8, 0.8), chance.between(-0.5, 0.5)];
            [middle[0], middle[1], chance.between(0.05, 0.5), chance.between(0.2, 1.0)]
        })
        .collect();
    Box::new(move |x, y| {
        let from = |[left, top, size, _]: &[f64; 4]| (x - left).hypot(y - top) / size;
        let plate = plates.iter().rev().find(|plate| from(plate) < 1.0);
        plate.map_or_else(|| 0.5 + 0.1 * haze(x, y), |plate| if from(plate) > 0.8 { plate[3] * 0.7 } else { plate[3] })
    })
}

/// A small one with letters that hangs askew.
fn sign(chance: &mut Chance) -> Drawing {
    let haze = haze(chance);
    let lean = chance.between(6.0, 30.0) * if chance.next() > 0.5 { 1.0 } else { -1.0 };
    let middle = (chance.between(-0.3, 0.3), chance.between(-0.2, 0.2));
    Box::new(move |x, y| {
        let (across, down) = around((x, y), middle, lean);
        if across.abs() > 0.22 || down.abs() > 0.13 {
            return 0.3 + 0.4 * haze(x * 3.0, y * 3.0);
        }
        let is_letter = (across * 40.0).rem_euclid(1.0) < 0.4 && (down * 16.0).rem_euclid(1.0) < 0.6;
        if across.abs() > 0.2 || down.abs() > 0.11 || is_letter { 0.1 } else { 0.95 }
    })
}

/// Trunks, each of which leans its own way.
fn trees(chance: &mut Chance) -> Drawing {
    let haze = haze(chance);
    let trunks: Vec<[f64; 3]> =
        (0..14).map(|_| [chance.between(-0.8, 0.8), chance.between(-9.0, 9.0), chance.between(0.01, 0.04)]).collect();
    Box::new(move |x, y| {
        let mut places = trunks.iter().rev().filter_map(|[left, lean, thick]| {
            let (beside, along) = around((x, y), (*left, 0.0), *lean);
            let bend = 0.012 * clouds(left * 90.0 + 90.0, along * 5.0 + 50.0);
            ((beside + bend).abs() < *thick).then_some((beside, along))
        });
        places.next().map_or_else(
            || 0.5 + 0.4 * haze(x * 3.0, y * 3.0),
            |(beside, along)| 0.15 + 0.2 * clouds(beside * 60.0 + 100.0, along * 14.0 + 100.0),
        )
    })
}

fn railing(chance: &mut Chance) -> Drawing {
    let haze = haze(chance);
    let lean = chance.between(20.0, 45.0) * if chance.next() > 0.5 { 1.0 } else { -1.0 };
    Box::new(move |x, y| {
        let (_, across) = around((x, y), (0.0, 0.0), lean);
        if (across * 6.0).rem_euclid(1.0) < 0.2 && across.abs() < 0.4 { 0.9 } else { 0.35 + 0.2 * haze(x, y) }
    })
}

/// A sheet of paper on a table before a wall.
fn table(chance: &mut Chance) -> Drawing {
    let haze = haze(chance);
    let edge = chance.between(4.0, 24.0) * if chance.next() > 0.5 { 1.0 } else { -1.0 };
    let paper = chance.between(-25.0, 25.0);
    Box::new(move |x, y| {
        let (across, down) = around((x, y), (0.1, 0.25), paper);
        if around((x, y), (0.0, 0.1), edge).1 < 0.0 {
            0.75 + 0.1 * haze(x, y)
        } else if across.abs() < 0.2 && down.abs() < 0.15 {
            0.95
        } else {
            0.35 + 0.1 * clouds(x * 40.0 + 90.0, y * 4.0 + 90.0)
        }
    })
}
