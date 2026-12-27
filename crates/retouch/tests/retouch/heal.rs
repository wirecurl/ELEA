use elea_retouch::{Area, Photo, Picture, Piece, Rgb, Spot, heal};

use crate::made::{draw, far, healed, noise, picture, skin, spot, tone, whole};

const SIZE: (u32, u32) = (1000, 700);
const AT: [f64; 2] = [0.4, 0.3];
const RADIUS: f64 = 0.02;

/// Skin with a pimple as large as most of a spot.
fn pimple() -> Picture {
    let clean = picture(SIZE, skin);
    picture(SIZE, |column, row| {
        let far = far(&clean, (row * SIZE.0 + column) as usize, AT, RADIUS);
        let [red, green, blue] = skin(column, row);
        if far < 0.65 { [red, green * 0.5, blue * 0.5] } else { [red, green, blue] }
    })
}

#[test]
fn a_pimple_goes_and_nothing_else_changes() {
    let (clean, photo) = (whole(&picture(SIZE, skin)), pimple());
    // The light falls off to the right, so the patch is darker by 0.02 than what it covers.
    let healed = healed(&photo, &[spot(AT, RADIUS, [0.12, 0.05])]);
    for (from, to) in [(0.0, 0.3), (0.3, 0.6), (0.6, 0.8), (0.8, 1.0)] {
        let (is, was) = (tone(&photo, &healed, AT, RADIUS, [from, to]), tone(&photo, &clean, AT, RADIUS, [from, to]));
        assert!((is.0 - was.0).abs() < 0.004, "{from}: {} instead of {}", is.0, was.0);
        assert!((0.85..1.15).contains(&(is.1 / was.1)), "its grain at {from}: {} instead of {}", is.1, was.1);
    }
    let before = whole(&photo);
    for (index, (is, was)) in healed.iter().zip(&before).enumerate() {
        assert!(is == was || far(&photo, index, AT, RADIUS) < 1.0, "{index}");
    }
}

#[test]
fn any_part_is_drawn_as_in_the_whole() {
    let photo = pimple();
    let stroke = Spot {
        radius: 0.03,
        copies: false,
        pieces: vec![
            Piece { points: vec![[0.1, 0.5], [0.35, 0.62]], from: [0.02, -0.1] },
            Piece { points: vec![[0.35, 0.62], [0.6, 0.45], [0.7, 0.6]], from: [0.1, -0.2] },
        ],
    };
    let spots = [spot(AT, RADIUS, [0.12, 0.05]), stroke, spot([0.42, 0.32], 0.01, [-0.1, 0.0])];
    let whole_photo = healed(&photo, &spots);
    for threads in [2, 7] {
        let mut pixels = whole(&photo);
        draw(&photo, &spots, Area::whole(SIZE), threads, &mut pixels);
        assert_eq!(pixels, whole_photo, "{threads} at a time");
    }
    let mut pixels = whole(&photo);
    let columns = [0, 1, 97, 390, 401, 640, SIZE.0];
    let rows = [0, 210, 299, 300, 431, SIZE.1];
    for (top, bottom) in rows.iter().zip(&rows[1..]) {
        for (left, right) in columns.iter().zip(&columns[1..]) {
            let part = Area { left: *left, top: *top, right: *right, bottom: *bottom };
            draw(&photo, &spots, part, 3, &mut pixels);
        }
    }
    assert_eq!(pixels, whole_photo);
}

#[test]
fn a_part_without_spots_is_not_drawn() {
    let photo = pimple();
    let mut pixels = whole(&photo);
    let spots = [spot(AT, RADIUS, [0.12, 0.05])];
    for part in [
        Area { left: 600, top: 0, right: 1000, bottom: 700 },
        Area { left: 400, top: 300, right: 400, bottom: 400 },
        Area { left: 2000, top: 0, right: 3000, bottom: 700 },
    ] {
        let Ok(()) = heal(&photo, &spots, part, 1, |area, _| panic!("{area:?}"));
        draw(&photo, &[], part, 1, &mut pixels);
    }
    assert_eq!(pixels, whole(&photo));
}

#[test]
fn a_copy_shows_the_pixels_of_its_patch() {
    let photo = pimple();
    let before = whole(&photo);
    let copy = Spot { copies: true, ..spot(AT, RADIUS, [0.1201, -0.0499]) };
    let pixels = healed(&photo, &[copy]);
    for (index, pixel) in pixels.iter().enumerate().filter(|(index, _)| far(&photo, *index, AT, RADIUS) < 0.69) {
        assert_eq!(*pixel, before[index + 120 - 50 * SIZE.0 as usize]);
    }
}

#[test]
fn a_later_spot_lies_over_an_earlier_one_and_shows_the_file() {
    let photo = picture(SIZE, |column, _| if column < 300 { [0.2; 3] } else { [0.7; 3] });
    let copy = |at, from| Spot { copies: true, ..spot(at, RADIUS, from) };
    let dark = copy([0.5, 0.3], [-0.3, 0.0]);
    // It takes its patch from where the other one is.
    let light = copy([0.1, 0.3], [0.4, 0.0]);
    let pixel = |pixels: &[Rgb], column: usize| pixels[300 * SIZE.0 as usize + column][0] / 257;
    let pixels = healed(&photo, &[dark.clone(), light.clone()]);
    assert_eq!((pixel(&pixels, 500), pixel(&pixels, 100)), (51, 178));
    assert_eq!(healed(&photo, &[light, dark.clone()]), pixels, "they do not touch");

    let same = copy([0.505, 0.3], [0.1, 0.0]);
    assert_eq!(pixel(&healed(&photo, &[dark.clone(), same.clone()]), 500), 178);
    assert_eq!(pixel(&healed(&photo, &[same, dark]), 500), 51);
}

#[test]
fn what_another_spot_hides_is_not_part_of_the_surroundings() {
    let at = [0.445, 0.3];
    let pair = |column: u32, row: u32| {
        let clean = skin(column, row);
        let place = [(f64::from(column) + 0.5) / 1000.0, (f64::from(row) + 0.5) / 1000.0];
        let is_spot = [AT, at].iter().any(|[x, y]| (place[0] - x).hypot(place[1] - y) < 0.6 * RADIUS * 1.6);
        if is_spot { [0.1, 0.1, 0.1] } else { clean }
    };
    let (clean, photo) = (whole(&picture(SIZE, skin)), picture(SIZE, pair));
    let radius = RADIUS * 1.3;
    let both = [spot(AT, radius, [0.0, 0.1]), spot(at, radius, [0.0, 0.1])];
    let pixels = healed(&photo, &both);
    for at in [AT, at] {
        let (is, was) = (tone(&photo, &pixels, at, radius, [0.0, 1.0]), tone(&photo, &clean, at, radius, [0.0, 1.0]));
        assert!((is.0 - was.0).abs() < 0.004, "{} instead of {}", is.0, was.0);
    }
}

/// An eye right beside a spot must not run into it.
#[test]
fn something_else_beside_a_spot_does_not_darken_it() {
    let eye = [AT[0] + 1.6 * RADIUS, AT[1]];
    let clean = picture(SIZE, skin);
    let photo = picture(SIZE, |column, row| {
        let far = far(&clean, (row * SIZE.0 + column) as usize, eye, RADIUS);
        if far < 0.55 { [0.05; 3] } else { skin(column, row) }
    });
    let pixels = healed(&photo, &[spot(AT, RADIUS, [0.0, 0.1])]);
    let (is, was) =
        (tone(&photo, &pixels, AT, RADIUS, [0.0, 1.0]), tone(&photo, &whole(&clean), AT, RADIUS, [0.0, 1.0]));
    assert!((is.0 - was.0).abs() < 0.01, "{} instead of {}", is.0, was.0);
}

#[test]
fn a_patch_never_gets_brighter_or_darker_than_what_is_around() {
    // White at the outline of the patch only, black inside.
    let photo = picture(SIZE, |column, row| {
        let off = (f64::from(column) - 700.0).hypot(f64::from(row) - 300.0);
        if (20.0..40.0).contains(&off) { [0.9; 3] } else { [0.5; 3] }
    });
    let pixels = healed(&photo, &[spot(AT, RADIUS, [0.3, 0.0])]);
    let darkest = pixels.iter().map(|pixel| pixel[0]).min().expect("pixels");
    assert!(f64::from(darkest) / 65535.0 > 0.42, "{darkest}");
}

#[test]
fn pieces_of_a_stroke_pass_into_one_another() {
    let photo = picture(SIZE, |_, row| {
        let line = (f64::from(row) - 300.0).abs() < 8.0;
        if line { [0.0; 3] } else { [0.5; 3] }
    });
    let piece = |from: f64, to: f64, down: f64| Piece { points: vec![[from, 0.3], [to, 0.3]], from: [0.0, down] };
    let stroke = |second: f64| Spot {
        radius: RADIUS,
        copies: false,
        pieces: vec![piece(0.2, 0.5, 0.1), piece(0.5, 0.8, second)],
    };
    let first = healed(&photo, &[stroke(-0.1)]);
    let row = |pixels: &[Rgb]| pixels[300_200..300_800].iter().map(|pixel| pixel[0]).collect::<Vec<_>>();
    let gray = (0.5 * 65535.0) as i32;
    assert!(row(&first).iter().all(|value| (i32::from(*value) - gray).abs() < 300), "no gap where they meet");

    let other = healed(&photo, &[stroke(0.2)]);
    let changed = |index: usize| first[index] != other[index];
    let left = (0..first.len()).filter(|index| changed(*index)).map(|index| index as u32 % SIZE.0).min();
    assert!(left.is_none_or(|left| left >= 480), "another patch for one piece leaves the rest of the other: {left:?}");
}

/// What a preview shows is what the photo gets.
#[test]
fn a_small_copy_shows_what_the_photo_does() {
    let photo = picture((2400, 1600), |column, row| {
        let light = 0.6 + 0.15 * (f64::from(column) / 300.0).sin() * (f64::from(row) / 200.0).cos();
        let grain = 0.03 * noise(column, row);
        [light + grain, light * 0.8 + grain, light * 0.6]
    });
    let spots = [
        spot(AT, RADIUS, [0.12, 0.05]),
        spot([0.43, 0.31], 0.015, [-0.1, 0.0]),
        spot([0.0, 0.6], 0.05, [0.0, -0.2]),
        spot([0.7, 0.2], 0.004, [0.012, 0.0]),
    ];
    let large = Picture::new(photo.size(), healed(&photo, &spots)).expect("as many").reduced(600);
    let small = healed(&photo.reduced(600), &spots);
    for (index, (large, small)) in whole(&large).iter().zip(&small).enumerate() {
        let off = large.iter().zip(small).map(|(a, b)| (i32::from(*a) - i32::from(*b)).abs()).max().expect("three");
        assert!(off < 6 * 257, "{index}: {large:?} and {small:?}");
    }
}

#[test]
fn spots_at_the_edges_and_in_tiny_and_narrow_photos_are_drawn() {
    let photo = |size| picture(size, skin);
    let corners = [
        spot([0.0, 0.0], 0.05, [0.2, 0.0]),
        spot([1.0, 0.7], 0.05, [-0.2, -0.1]),
        spot([1.0, 0.0], 0.002, [0.0, 0.004]),
    ];
    assert_ne!(healed(&photo(SIZE), &corners), whole(&photo(SIZE)));
    for (size, spot) in [
        ((3, 2), spot([0.1, 0.1], 0.05, [0.5, 0.2])),
        ((40, 30), spot([0.5, 0.5], 0.002, [0.1, 0.0])),
        ((3000, 1), spot([0.5, 0.0], 0.05, [0.3, 0.0])),
        ((2, 3000), spot([0.0, 0.5], 0.01, [0.0, -0.02])),
        ((3000, 40), spot([0.5, 0.01], 0.05, [-0.3, 0.0])),
    ] {
        let photo = photo(size);
        let pixels = healed(&photo, std::slice::from_ref(&spot));
        assert_eq!(pixels.len(), whole(&photo).len());
        let bright = |pixels: &[Rgb]| pixels.iter().map(|pixel| f64::from(pixel[1])).sum::<f64>() / pixels.len() as f64;
        assert!((bright(&pixels) - bright(&whole(&photo))).abs() < 700.0, "{size:?}");
    }
}

#[test]
fn a_spot_with_nothing_known_around_it_shows_its_patch_as_it_is() {
    // Two larger ones hide all that is around the small one.
    let photo = picture(SIZE, |column, _| if column < 500 { [0.3; 3] } else { [0.6; 3] });
    let small = spot([0.2, 0.3], 0.01, [0.5, 0.0]);
    let spots = [spot([0.2, 0.3], 0.05, [0.0, 0.2]), small];
    let pixels = healed(&photo, &spots);
    assert_eq!(pixels[300 * SIZE.0 as usize + 200][0], (0.6 * 65535.0) as u16);
}

#[test]
fn what_cannot_be_read_or_written_ends_it() {
    struct Broken;

    impl Photo for Broken {
        type Error = &'static str;

        fn size(&self) -> (u32, u32) {
            SIZE
        }

        fn read(&self, area: Area) -> Result<Vec<Rgb>, Self::Error> {
            if area.right > 500 { Err("unreadable") } else { Ok(vec![[0; 3]; (area.width() * area.height()) as usize]) }
        }
    }

    let spots: Vec<_> = (0..20).map(|index| spot([0.02 + 0.02 * f64::from(index), 0.3], 0.005, [0.0, 0.1])).collect();
    for threads in [1, 4] {
        let whole = Area::whole(SIZE);
        assert_eq!(heal(&Broken, &spots, whole, threads, |_, _| Ok(())), Ok(()));
        assert_eq!(heal(&Broken, &spots, whole, threads, |_, _| Err("full")), Err("full"));
        let beyond = [spots.clone(), vec![spot([0.6, 0.3], 0.005, [0.0, 0.1])]].concat();
        assert_eq!(heal(&Broken, &beyond, whole, threads, |_, _| Ok(())), Err("unreadable"));
    }
}

#[test]
fn a_picture_has_as_many_pixels_as_it_says() {
    assert!(Picture::new((2, 2), vec![[0; 3]; 3]).is_none() && Picture::new((0, 5), Vec::new()).is_none());
    let picture = Picture::of_bytes((2, 1), 4, &[255, 0, 1, 9, 2, 3, 4, 9]).expect("two pixels");
    assert_eq!(whole(&picture), [[65535, 0, 257], [514, 771, 1028]]);
    assert!(Picture::of_bytes((2, 1), 3, &[1, 2, 3, 4, 5]).is_none());
    let long = self::picture((3000, 2), skin).reduced(1000);
    assert_eq!(long.size(), (1000, 1), "none gets lost");
}
