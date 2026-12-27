//! What is found in made up places whose camera is known, and in what tells nothing.

#![expect(clippy::unwrap_used, reason = "what is not found fails the test")]

mod scenes;

use elea_level::{Level, level};
use scenes::{Camera, Chance, Kind, Photo, UNTOLD, World, building, drawn, room, sea, taken};

const SIZES: [(u32, u32); 4] = [(640, 480), (480, 640), (640, 360), (1200, 800)];
const PLACES: [(&str, World); 3] = [("building", building), ("room", room), ("sea", sea)];

fn of(photo: &Photo) -> Option<Level> {
    level(&photo.pixels, (photo.width, photo.height), false, 0)
}

/// What became of photos of one place.
#[derive(Debug, Default)]
struct Outcome {
    nothing: usize,
    /// How far each is off that something was found in, in degrees, and whether it was less so before.
    off: Vec<f64>,
    worse: usize,
}

impl Outcome {
    fn at(&self, part: usize) -> f64 {
        self.off.get((self.off.len() - 1) * part / 100).copied().unwrap_or_default()
    }
}

fn photographed(name: &str, world: World, count: usize) -> Outcome {
    let mut chance = Chance::new(1);
    let mut outcome = Outcome::default();
    for index in 0..count {
        let size = SIZES[index % SIZES.len()];
        let camera = Camera {
            turned: chance.between(-6.0, 6.0),
            up: chance.between(-9.0, 12.0),
            aside: chance.between(-35.0, 35.0),
            lens: chance.between(0.9, 2.2),
        };
        // A horizon only tells how the camera was turned.
        let off = |level: Level| {
            if name == "sea" { (level.straighten - camera.turned).abs() } else { camera.leaning(level, size) }
        };
        match of(&taken(size, camera, chance.between(0.0, 0.08), world)) {
            None => outcome.nothing += 1,
            Some(level) => {
                outcome.off.push(off(level));
                outcome.worse += usize::from(off(level) > off(Level::default()) + 0.15);
            }
        }
    }
    outcome.off.sort_by(f64::total_cmp);
    outcome
}

/// How many of a kind that tells nothing are changed all the same.
fn changed(kind: Kind, count: usize) -> usize {
    let mut chance = Chance::new(3);
    let photos = (0..count).map(|index| {
        let drawing = kind(&mut chance);
        drawn(SIZES[index % SIZES.len()], chance.between(0.0, 0.06), drawing)
    });
    photos.filter(|photo| of(photo).unwrap_or_default() != Level::default()).count()
}

#[test]
fn what_leans_stands_upright_afterwards() {
    for (name, world) in PLACES {
        let outcome = photographed(name, world, 12);
        assert!(outcome.nothing <= 1, "{name}: {outcome:?}");
        assert_eq!(outcome.worse, 0, "{name}: {outcome:?}");
        assert!(outcome.at(50) < 0.15 && outcome.at(100) < 0.6, "{name}: {outcome:?}");
    }
}

#[test]
fn where_nothing_tells_nothing_changes() {
    for (name, kind) in UNTOLD {
        // Now and then some of the trunks happen to agree.
        let by_chance = usize::from(name == "trees");
        assert!(changed(kind, 8) <= by_chance, "{name}");
    }
}

#[test]
#[ignore = "measures it with many more, which takes minutes"]
fn measured() {
    let count = 300;
    std::thread::scope(|scope| {
        for (name, world) in PLACES {
            scope.spawn(move || {
                let outcome = photographed(name, world, count);
                let [half, most, all] = [50, 90, 100].map(|part| outcome.at(part));
                println!(
                    "{name}: off by {half:.2}, 90 % below {most:.2}, all below {all:.2} degrees; nothing in {} of {count}, \
                     worse {}",
                    outcome.nothing, outcome.worse
                );
            });
        }
        for (name, kind) in UNTOLD {
            scope.spawn(move || println!("{name}: changed {} of {count}", changed(kind, count)));
        }
    });
}

#[test]
fn a_wall_that_nearly_faced_the_camera_does() {
    for aside in [-5.0, 4.0] {
        let camera = Camera { turned: 1.5, up: 4.0, aside, lens: 1.3 };
        let size = SIZES[0];
        let found = of(&taken(size, camera, 0.02, building)).unwrap();
        assert!(found.horizontal.abs() > 8.0, "{found:?}");
        assert!(camera.sloping(found, size) < 0.3 && camera.leaning(found, size) < 0.3, "{found:?}");
        assert!(camera.sloping(Level::default(), size) > 2.0);
    }
}

#[test]
fn a_horizon_is_found_behind_somebody() {
    let camera = Camera { turned: -3.0, up: 0.0, aside: 0.0, lens: 1.2 };
    let person = |[x, y, z]: [f64; 3]| (x / z / 0.2).hypot((y / z - 0.2) / 0.45) < 1.0;
    let photo = taken(SIZES[0], camera, 0.02, |ray| if person(ray) { 0.6 } else { sea(ray) });
    let found = of(&photo).unwrap();
    assert!((found.straighten + 3.0).abs() < 0.2, "{found:?}");
}

#[test]
fn a_wall_seen_from_the_side_stays_so() {
    let camera = Camera { turned: 0.0, up: 5.0, aside: 25.0, lens: 1.2 };
    let found = of(&taken(SIZES[0], camera, 0.02, building)).unwrap();
    assert_eq!((found.straighten, found.horizontal), (0.0, 0.0), "{found:?}");
    assert!(found.vertical > 10.0, "{found:?}");
}

#[test]
fn what_is_straight_stays_as_it_is() {
    let camera = Camera { turned: 0.0, up: 0.0, aside: 0.0, lens: 1.2 };
    for (name, world) in PLACES {
        assert_eq!(of(&taken(SIZES[0], camera, 0.03, world)), Some(Level::default()), "{name}");
    }
}

#[test]
fn what_was_meant_to_lean_stays_so() {
    let level = Camera { turned: 0.0, up: 0.0, aside: 5.0, lens: 1.2 };
    for camera in [
        Camera { up: 24.0, ..level },
        Camera { up: 35.0, turned: 4.0, ..level },
        Camera { up: 50.0, ..level },
        Camera { turned: 15.0, ..level },
        Camera { turned: -28.0, up: 5.0, ..level },
        Camera { turned: 45.0, ..level },
    ] {
        for (name, world) in [PLACES[0], PLACES[1]] {
            assert_eq!(of(&taken(SIZES[0], camera, 0.02, world)), None, "{name}: {camera:?}");
        }
    }
    let camera = Camera { turned: 12.0, ..level };
    assert_eq!(of(&taken(SIZES[0], camera, 0.02, sea)), None);
}

#[test]
fn it_counts_as_the_photo_lies() {
    let camera = Camera { turned: 2.0, up: 5.0, aside: 4.0, lens: 1.3 };
    let photo = taken(SIZES[0], camera, 0.0, building);
    let upright = of(&photo).unwrap();
    let pixel = |x: u32, y: u32| &photo.pixels[(y * photo.width + x) as usize * 4..][..4];
    let (width, height) = (photo.width, photo.height);
    // As a camera held on its side writes it, to be turned once clockwise.
    let on_side: Vec<u8> = (0..width).rev().flat_map(|x| (0..height).flat_map(move |y| pixel(x, y))).copied().collect();
    let found = level(&on_side, (height, width), false, 1).unwrap();
    assert_close(found, upright);
    let mirrored: Vec<u8> =
        (0..height).flat_map(|y| (0..width).rev().flat_map(move |x| pixel(x, y))).copied().collect();
    assert_close(level(&mirrored, (width, height), true, 0).unwrap(), upright);
    let other_way = Level { straighten: -upright.straighten, horizontal: -upright.horizontal, ..upright };
    assert_close(level(&mirrored, (width, height), false, 0).unwrap(), other_way);
}

fn assert_close(found: Level, wanted: Level) {
    let near = |one: f64, other: f64, most: f64| (one - other).abs() <= most;
    assert!(
        near(found.straighten, wanted.straighten, 0.11)
            && near(found.vertical, wanted.vertical, 1.0)
            && near(found.horizontal, wanted.horizontal, 1.0),
        "{found:?} instead of {wanted:?}"
    );
}

#[test]
fn long_and_large_photos_work_and_tiny_ones_tell_nothing() {
    let camera = Camera { turned: 2.0, up: 4.0, aside: 0.0, lens: 1.2 };
    for size in [(1200, 260), (300, 1200), (2400, 1600), (240, 180)] {
        let found = of(&taken(size, camera, 0.02, building)).unwrap_or_else(|| panic!("nothing in {size:?}"));
        assert!(camera.leaning(found, size) < 0.4, "{size:?}: {found:?}");
    }
    for size in [(1, 1), (40, 30), (2000, 63), (63, 2000), (3000, 100)] {
        assert_eq!(of(&taken(size, camera, 0.0, building)), None, "{size:?}");
    }
    assert_eq!(level(&[], (0, 0), false, 0), None);
    assert_eq!(level(&[0; 16], (400, 400), false, 0), None);
    assert_eq!(level(&[0; 16], (u32::MAX, u32::MAX), false, 0), None);
}
