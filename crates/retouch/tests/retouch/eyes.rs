//! Red eyes: which are found, what is never taken for one, and that nothing but the pupil changes.
//!
//! All faces are drawn, so this says how the search deals with sizes, tones, light, noise and what lies in front of an
//! eye, not how often it is right in photos.

use elea_retouch::{
    Area, EYE_RADII, Eye, EyeSearch, MAX_EYES, Parts, Photo, Picture, Place, Rgb, are_valid_eyes, darken, find_eye,
    searched,
};

use crate::face::{BROWN, DARK, IRISES, LIGHTS, Look, RED, TONES, Thing, eye};
use crate::made::whole;

const SIZE: (u32, u32) = (320, 240);
const MIDDLE: [f64; 2] = [160.3, 120.4];

/// What is found where somebody points so many pupils beside the middle.
fn found(photo: &Picture, at: [f64; 2], radius: f64, beside: [f64; 2]) -> Option<Eye> {
    let long = f64::from(photo.size().0.max(photo.size().1));
    let place = [0, 1].map(|axis| (at[axis] + beside[axis] * radius) / long);
    let Ok(found) = find_eye(photo, place, radius / long, EYE_RADII[1]);
    found
}

fn dark(photo: &Picture, eyes: &[Eye]) -> Vec<Rgb> {
    let mut pixels = whole(photo);
    darken(eyes, photo.size(), Area::whole(photo.size()), &mut pixels);
    pixels
}

fn redness([red, green, blue]: Rgb) -> f64 {
    (f64::from(red) + 1311.0) / (f64::from(green.max(blue)) + 1311.0)
}

/// Finds the eye of a drawn picture and checks what is made of it: it is where it is drawn, no skin changes, nothing
/// else than the pupil and what is right around it does, and hardly anything in it is red any more.
fn check(look: &Look, size: (u32, u32), at: [f64; 2], radius: f64, beside: [f64; 2]) {
    let drawn = look.drawn(size, at, radius);
    let long = f64::from(size.0.max(size.1));
    let eye = found(&drawn.picture, at, radius, beside).unwrap_or_else(|| panic!("no eye in {look:?}"));
    assert!(are_valid_eyes(&[eye], size), "{eye:?}");
    let before = whole(&drawn.picture);
    let after = dark(&drawn.picture, &[eye]);
    let Thing::Eye { pupil, .. } = look.thing else { panic!("no eye") };
    let is_red = 1.8_f64.min(f64::midpoint(eye.least, redness(pupil.map(|value| u16::from(value) * 257))));
    let (mut red, mut left) = (0, 0);
    for (index, (before, after)) in before.iter().zip(&after).enumerate() {
        let place = [index as u32 % size.0, index as u32 / size.0].map(|at| f64::from(at) + 0.5);
        let far = (place[0] - at[0]).hypot(place[1] - at[1]) / radius;
        assert!(before == after || !drawn.is_skin[index], "skin at {place:?} in {look:?}");
        assert!(before == after || far < 1.9 + 1.5 / radius, "{far} radii from the middle in {look:?}");
        if far < 0.9 && redness(*before) > is_red {
            red += 1;
            left += u32::from(redness(*after) > is_red);
        }
    }
    assert!(red > 0 && left * 20 <= red, "{left} of {red} pixels are still red with {eye:?} of {long} in {look:?}");
}

#[test]
fn a_red_pupil_is_found_and_no_skin_changes_in_any_tone_and_light() {
    for (index, skin) in TONES.into_iter().enumerate() {
        for (at, light) in LIGHTS.into_iter().enumerate() {
            let exposure = [-2.0, -1.0, 0.0, 0.5][(index + at) % 4];
            let pupil = RED[(index + at) % 2];
            let iris = IRISES[(index + 2 * at) % 5];
            let thing = Thing::Eye { pupil, iris, lid: -1.5, wide: 1.75 };
            let look = Look { skin, light, exposure, is_wide: index % 2 == 0, ..Look::of(thing) };
            check(&look, SIZE, MIDDLE, 7.0, [0.6, -0.3]);
        }
    }
}

#[test]
fn a_pupil_is_found_whatever_is_in_front_of_it_and_wherever_it_is() {
    let of = |lid: f64, wide: f64| Look::of(Thing::Eye { pupil: RED[0], iris: IRISES[2], lid, wide });
    check(&Look { has_glasses: true, ..of(-1.5, 1.75) }, SIZE, MIDDLE, 7.0, [-0.4, 0.3]);
    check(&of(-0.5, 1.75), SIZE, MIDDLE, 7.0, [0.1, 0.4]);
    check(&of(0.0, 1.75), SIZE, MIDDLE, 8.0, [0.1, 0.5]);
    // Those of children in the dark, with hardly any iris around them.
    check(&of(-1.5, 1.4), SIZE, MIDDLE, 7.0, [0.5, 0.0]);
    for noise in [0.0, 0.08] {
        check(&Look { noise, ..of(-1.5, 1.75) }, SIZE, MIDDLE, 7.0, [0.5, 0.0]);
    }
    check(&Look { has_glint: false, is_coarse: false, ..of(-1.5, 1.75) }, SIZE, MIDDLE, 7.0, [0.5, 0.0]);
    for at in [[3.0, 120.0], [317.0, 3.0], [160.0, 238.0]] {
        check(&of(-1.5, 1.75), SIZE, at, 7.0, [0.0, 0.0]);
    }
}

/// Most of those in photos are pale, hardly redder than skin.
#[test]
fn a_pale_pupil_is_found_and_none_that_hardly_shows() {
    let thing = Thing::Eye { pupil: [190, 106, 110], iris: IRISES[2], lid: -1.5, wide: 1.75 };
    for (index, skin) in TONES.into_iter().enumerate() {
        check(&Look { skin, exposure: [0.0, -1.0][index % 2], ..Look::of(thing) }, SIZE, MIDDLE, 7.0, [0.5, 0.0]);
    }
    let drawn = Look { exposure: -6.0, ..Look::of(eye(RED[0])) }.drawn(SIZE, MIDDLE, 7.0);
    assert_eq!(found(&drawn.picture, MIDDLE, 7.0, [0.0, 0.0]), None, "noise in the dark is as red");
}

#[test]
fn a_pupil_of_five_pixels_is_found_and_one_of_more_than_two_hundred() {
    let look = Look::of(Thing::Eye { pupil: RED[0], iris: IRISES[2], lid: -1.5, wide: 1.75 });
    check(&look, SIZE, MIDDLE, 2.5, [0.5, 0.0]);
    check(&look, (4000, 3000), [2000.0, 1500.0], 108.0, [0.5, 0.0]);
}

#[test]
fn nothing_is_found_on_skin_and_in_eyes_that_are_not_red() {
    let of_skin = |of_skin: [f64; 3], soft: f64| Thing::Mark { of_skin, soft };
    let of_eye = |iris: usize, lid: f64| Thing::Eye { pupil: DARK, iris: IRISES[iris], lid, wide: 1.75 };
    let things = [
        ("a pimple", of_skin([0.95, 0.6, 0.6], 0.4)),
        ("a sore", of_skin([0.9, 0.42, 0.42], 0.25)),
        ("a drop of blood", Thing::Dot([150, 30, 35])),
        ("a red dot", Thing::Dot([200, 20, 40])),
        ("a nostril", Thing::Dot([90, 40, 34])),
        ("a mole", Thing::Dot([80, 50, 40])),
        ("lips", Thing::Lips),
        ("a brown eye", eye(DARK)),
        ("a darker one", of_eye(1, -1.5)),
        ("a blue one", of_eye(2, -1.5)),
        ("a green one", of_eye(3, -1.5)),
        ("one half closed", of_eye(0, 0.3)),
    ];
    for (index, (name, thing)) in things.into_iter().enumerate() {
        for turn in 0..4 {
            let (skin, light) = (TONES[(3 * index + 3 * turn) % 10], LIGHTS[(index + turn) % 4]);
            let exposure = if turn % 2 == 0 { 0.0 } else { -2.0 };
            let look = Look { skin, light, exposure, ..Look::of(thing) };
            let drawn = look.drawn(SIZE, MIDDLE, 7.0);
            for beside in [[0.0, 0.0], [1.3, 0.0], [0.0, -2.0], [3.0, 0.5], [-4.0, 3.0]] {
                let eye = found(&drawn.picture, MIDDLE, 7.0, beside);
                assert_eq!(eye, None, "{name}, {beside:?} from its middle in {look:?}");
            }
        }
    }
}

#[test]
fn nothing_is_found_without_colour_and_beside_an_eye() {
    let look = Look::of(eye(RED[0]));
    let drawn = look.drawn(SIZE, MIDDLE, 7.0);
    let grey = whole(&drawn.picture).iter().map(|[red, green, blue]| [red / 3 + green / 2 + blue / 6; 3]).collect();
    let grey = Picture::new(SIZE, grey).expect("as many pixels");
    assert_eq!(found(&grey, MIDDLE, 7.0, [0.0, 0.0]), None);
    assert_eq!(found(&drawn.picture, MIDDLE, 7.0, [6.0, 0.0]), None, "too far away");
    let plain = Picture::new((2, 1), vec![[60000, 0, 0]; 2]).expect("two pixels");
    assert_eq!(found(&plain, [1.0, 0.5], 1.0, [0.0, 0.0]), None);
}

#[test]
fn a_smaller_copy_shows_the_same_eye() {
    let look = Look::of(Thing::Eye { pupil: RED[0], iris: BROWN, lid: -1.5, wide: 1.75 });
    let drawn = look.drawn((1280, 960), [641.0, 482.0], 28.0);
    let small = drawn.picture.reduced(320);
    let large = found(&drawn.picture, [641.0, 482.0], 28.0, [0.4, 0.0]).expect("an eye");
    let of_small = found(&small, [160.25, 120.5], 7.0, [0.4, 0.0]).expect("an eye");
    let apart = (large.at[0] - of_small.at[0]).hypot(large.at[1] - of_small.at[1]);
    assert!(apart < 0.3 * large.radius && (of_small.radius / large.radius - 1.0).abs() < 0.3);
    // What was found in the photo suits its copy.
    let middle = (120 * 320 + 161) as usize;
    let (before, after) = (whole(&small)[middle], dark(&small, &[large])[middle]);
    assert!(redness(before) > 3.0 && redness(after) < 1.4, "{before:?} became {after:?}");
}

#[test]
fn a_part_of_the_photo_is_enough_to_find_a_small_pupil() {
    let (size, look) = ((1600, 1200), Look::of(eye(RED[0])));
    let most = 12.0 / 1600.0;
    for at in [[800.3, 600.4], [6.0, 600.0], [1596.0, 1195.0]] {
        let photo = look.drawn(size, at, 5.0).picture;
        let place = at.map(|at| at / 1600.0);
        let area = searched(size, place, 0.005, most);
        assert!(area.width() < 400 && area.height() < 400, "{area:?}");
        let Ok(pixels) = photo.read(area);
        let mut part = Parts::new(size);
        assert!(part.add(area, pixels));
        let found = find_eye(&part, place, 0.005, most).expect("no more than that is read");
        let Ok(in_all) = find_eye(&photo, place, 0.005, EYE_RADII[1]);
        assert!(found.is_some() && found == in_all, "{found:?} and {in_all:?}");
        assert!(find_eye(&part, place, 0.005, EYE_RADII[1]).is_err(), "what is missing is not taken for the edge");
    }
    assert!(searched(size, [0.5, 0.5], 0.01, 0.001).is_empty(), "a radius of less than two pixels");
}

#[test]
fn a_preview_tells_only_large_pupils_for_sure_and_the_file_the_small_ones() {
    let look = Look::of(eye(RED[0]));
    let at = MIDDLE.map(|at| at / 320.0);
    let search = EyeSearch::new(at, 0.01);
    let Ok(large) = search.run(&look.drawn(SIZE, MIDDLE, 8.0).picture);
    assert!(large.eye.is_some() && large.is_sure);
    let Ok(small) = search.run(&look.drawn(SIZE, MIDDLE, 2.5).picture);
    assert!(small.eye.is_some() && !small.is_sure);
    let Ok(none) = search.run(&look.drawn(SIZE, [40.0, 40.0], 8.0).picture);
    assert_eq!((none.eye, none.is_sure), (None, false), "it may be too small to be seen there");

    let (size, scale) = ((1600, 1200), 5.0);
    let file = look.drawn(size, MIDDLE.map(|at| at * scale), 2.5 * scale).picture;
    let in_file = search.in_file(SIZE);
    assert!(in_file.area(size).width() < search.area(size).width());
    let Ok(found) = in_file.run(&file);
    let radius = found.eye.expect("an eye").radius * 1600.0;
    assert!(found.is_sure && (12.5..25.0).contains(&radius), "{found:?}");
    let Ok(none) = in_file.run(&look.drawn(size, [200.0, 200.0], 12.0).picture);
    assert_eq!((none.eye, none.is_sure), (None, true));
    assert!(EyeSearch::new(at, 0.5).reach < 0.05, "on a small screen a finger covers much of a photo");
}

const PUPIL: Eye = Eye { at: [0.5, 0.375], radius: 0.05, least: 2.0 };

#[test]
fn only_what_glows_within_the_circle_changes() {
    let size = (200, 150);
    let colors = [[50000, 9000, 10000], [60000, 58000, 57000], [30000, 20000, 15000]];
    for (index, color) in colors.into_iter().enumerate() {
        let photo = Picture::new(size, vec![color; 30_000]).expect("as many pixels");
        let after = dark(&photo, &[PUPIL]);
        for (at, pixel) in after.iter().enumerate() {
            let far = (at as f64 % 200.0 + 0.5 - 100.0).floor().hypot((at / 200) as f64 + 0.5 - 75.0) / 10.0;
            if index > 0 || far > 1.1 {
                assert_eq!(*pixel, color, "a glint, skin and all that is further away stay");
            } else if far < 0.7 {
                assert_eq!(*pixel, [6270, 5940, 6600]);
            }
        }
    }
}

#[test]
fn what_glows_a_little_more_loses_that_and_stays_as_bright() {
    let color = [30000, 13000, 12000];
    let photo = Picture::new((200, 150), vec![color; 30_000]).expect("as many pixels");
    let least = redness(color) / 1.05;
    let after = dark(&photo, &[Eye { least, ..PUPIL }])[75 * 200 + 100];
    assert!(redness(after) < least + 0.01 && redness(after) > 0.9 * least, "{after:?}");
    assert!(after[1] > 12000 && after[2] > 11000, "the edge of a brown iris stays brown: {after:?}");
}

#[test]
fn parts_of_a_photo_show_what_the_whole_does() {
    let drawn = Look::of(eye(RED[1])).drawn((200, 150), [100.0, 75.0], 7.0);
    let at_once = dark(&drawn.picture, &[PUPIL]);
    let mut pixels = whole(&drawn.picture);
    for area in [[0, 0, 97, 150], [97, 0, 200, 70], [97, 70, 200, 150]] {
        let area = Area { left: area[0], top: area[1], right: area[2], bottom: area[3] };
        let Ok(mut part) = drawn.picture.read(area);
        darken(&[PUPIL], (200, 150), area, &mut part);
        crate::made::lay((200, 150), &mut pixels, area, &part);
    }
    assert!(pixels == at_once && at_once != whole(&drawn.picture));
}

#[test]
fn eyes_are_valid_within_the_photo_and_their_ranges() {
    let is_valid = |eye: Eye| are_valid_eyes(&[eye], (4000, 3000));
    assert!(are_valid_eyes(&[], (1, 1)) && is_valid(PUPIL));
    assert!(is_valid(Eye { at: [1.0, 0.75], ..PUPIL }));
    for at in [[1.1, 0.5], [0.5, 0.85], [-0.1, 0.5], [f64::NAN, 0.5], [0.5, f64::INFINITY]] {
        assert!(!is_valid(Eye { at, ..PUPIL }), "{at:?}");
    }
    for radius in [0.0, 0.0001, 0.051, f64::NAN] {
        assert!(!is_valid(Eye { radius, ..PUPIL }), "{radius}");
    }
    for least in [0.0, 21.0, f64::NAN] {
        assert!(!is_valid(Eye { least, ..PUPIL }), "{least}");
    }
    assert!(are_valid_eyes(&vec![PUPIL; MAX_EYES], (4000, 3000)));
    assert!(!are_valid_eyes(&vec![PUPIL; MAX_EYES + 1], (4000, 3000)));
}

/// A photo whose file cannot be read.
struct Broken;

impl Photo for Broken {
    type Error = &'static str;

    fn size(&self) -> (u32, u32) {
        SIZE
    }

    fn read(&self, _: Area) -> Result<Vec<Rgb>, Self::Error> {
        Err("no such file")
    }
}

#[test]
fn a_photo_that_cannot_be_read_is_no_photo_without_eyes() {
    let place: Place = [0.5, 0.3];
    assert_eq!(find_eye(&Broken, place, 0.02, EYE_RADII[1]), Err("no such file"));
}
