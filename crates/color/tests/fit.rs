//! What is chosen for generated photos of every kind, judged by the finished picture.

use std::collections::BTreeMap;
use std::iter;
use std::sync::Arc;

use elea_color::{Base, Cube, Develop, Picture, Space, built_in_looks, corrected, fitted, with_style};
use elea_protocol::{Adjustments, Exposing, PROCESS};
use serde_json::{Value, json};

const WIDTH: usize = 96;
const HEIGHT: usize = 72;
/// The side of the tiles photos are made of.
const TILE: usize = 6;
const SKIN: [u8; 3] = [206, 152, 122];

/// Skin, clothes, leaves, sky and plenty of grey.
const PEOPLE: [[u8; 3]; 19] = [
    [16, 16, 16],
    [34, 34, 34],
    [52, 52, 52],
    [74, 74, 74],
    [98, 98, 98],
    [122, 122, 122],
    [146, 146, 146],
    [170, 170, 170],
    [196, 196, 196],
    [220, 220, 220],
    [240, 240, 240],
    SKIN,
    [118, 78, 58],
    [66, 88, 42],
    [112, 134, 70],
    [90, 132, 188],
    [146, 180, 216],
    [168, 56, 48],
    [70, 60, 96],
];

fn adjustments(value: Value) -> Adjustments {
    serde_json::from_value(value).expect("valid settings")
}

fn look(name: &str) -> Adjustments {
    adjustments(json!({"look": {"name": name, "strength": 100}}))
}

/// Tiles of `colors` in no visible order, with `change` done to the light of each.
fn photo(colors: &[[u8; 3]], change: impl Fn([f64; 3]) -> [f64; 3]) -> Vec<u8> {
    let tile = |x: usize, y: usize| colors[(x / TILE * 7 + y / TILE * 5) % colors.len()];
    #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "clamped to 0 to 255")]
    let pixel = |color: [u8; 3]| {
        change(color.map(|channel| (f64::from(channel) / 255.0).powf(2.2)))
            .map(|light| (light.clamp(0.0, 1.0).powf(1.0 / 2.2) * 255.0).round() as u8)
    };
    (0..WIDTH * HEIGHT).flat_map(|at| pixel(tile(at % WIDTH, at / WIDTH))).collect()
}

fn people(change: impl Fn([f64; 3]) -> [f64; 3]) -> Vec<u8> {
    photo(&PEOPLE, change)
}

fn brighter(stops: f64) -> impl Fn([f64; 3]) -> [f64; 3] {
    move |light| light.map(|channel| channel * stops.exp2())
}

fn in_light(color: [f64; 3]) -> impl Fn([f64; 3]) -> [f64; 3] {
    move |light| [light[0] * color[0], light[1] * color[1], light[2] * color[2]]
}

fn picture(pixels: &[u8]) -> Picture {
    Picture::new(pixels, WIDTH)
}

fn auto(pixels: &[u8]) -> Adjustments {
    laid(pixels, &Adjustments::default())
}

fn laid(pixels: &[u8], style: &Adjustments) -> Adjustments {
    let first = Exposing::First(Some(PROCESS));
    with_style(&picture(pixels), &Adjustments::default(), style, None, first).expect("a known look")
}

fn finished(pixels: &[u8], settings: &Adjustments) -> Vec<u8> {
    let develop = Develop::new(settings, None).expect("a known look");
    let develop = develop.in_space(Space::Srgb);
    // The photos have few colours, so this is quicker than sampling a table.
    let mut done = BTreeMap::new();
    #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "developed colours are 0 to 1")]
    let mut finish = |pixel: &[u8; 3]| {
        *done.entry(*pixel).or_insert_with(|| {
            develop(pixel.map(|channel| f64::from(channel) / 255.0)).map(|channel| (channel * 255.0).round() as u8)
        })
    };
    pixels.as_chunks::<3>().0.iter().flat_map(&mut finish).collect()
}

#[expect(clippy::cast_precision_loss, reason = "a small picture")]
fn mean(pixels: &[u8], of: impl Fn([f64; 3]) -> f64) -> f64 {
    let pixels = pixels.as_chunks::<3>().0;
    pixels.iter().map(|pixel| of(pixel.map(f64::from))).sum::<f64>() / pixels.len() as f64
}

/// 0 to 255.
fn brightness(pixels: &[u8]) -> f64 {
    mean(pixels, |[red, green, blue]| 0.3 * red + 0.6 * green + 0.1 * blue)
}

fn part(pixels: &[u8], is: impl Fn([f64; 3]) -> bool) -> f64 {
    mean(pixels, |pixel| if is(pixel) { 1.0 } else { 0.0 })
}

fn difference(one: &[u8], other: &[u8]) -> f64 {
    let sum: f64 = one.iter().zip(other).map(|(one, other)| f64::from(one.abs_diff(*other))).sum();
    #[expect(clippy::cast_precision_loss, reason = "a small picture")]
    let count = one.len() as f64;
    sum / count
}

/// Hue in degrees and saturation from 0 to 1.
fn hue_and_saturation([red, green, blue]: [f64; 3]) -> [f64; 2] {
    let (most, least) = (red.max(green).max(blue), red.min(green).min(blue));
    let (a, b) = (red - f64::midpoint(green, blue), (green - blue) * 0.75_f64.sqrt());
    [b.atan2(a).to_degrees(), (most - least) / most]
}

/// Lightness and the two axes of colour.
fn lab(pixel: [f64; 3]) -> [f64; 3] {
    let light = pixel.map(|channel| (channel / 255.0).powf(2.2));
    let sum = |by: [f64; 3], of: [f64; 3]| by[0] * of[0] + by[1] * of[1] + by[2] * of[2];
    let cones =
        [[0.4122, 0.5363, 0.0515], [0.2119, 0.6807, 0.1074], [0.0883, 0.2817, 0.63]].map(|by| sum(by, light).cbrt());
    [[0.2105, 0.7936, -0.0041], [1.978, -2.4286, 0.4506], [0.0259, 0.7828, -0.8087]].map(|by| sum(by, cones))
}

/// Lightness, hue in degrees and chroma over lightness of what becomes of `color`.
fn seen(color: [u8; 3], settings: &Adjustments) -> [f64; 3] {
    let develop = Develop::new(settings, None).expect("a known look");
    let done = develop.in_space(Space::Srgb)(color.map(|channel| f64::from(channel) / 255.0));
    let [lightness, a, b] = lab(done.map(|channel| channel * 255.0));
    [lightness, b.atan2(a).to_degrees(), a.hypot(b) / lightness]
}

/// What becomes of [`SKIN`].
fn skin(settings: &Adjustments) -> [f64; 3] {
    let develop = Develop::new(settings, None).expect("a known look");
    develop.in_space(Space::Srgb)(SKIN.map(|channel| f64::from(channel) / 255.0)).map(|channel| channel * 255.0)
}

fn film() -> Adjustments {
    adjustments(json!({
        "exposure": 0.2, "contrast": 45, "highlights": -20, "blacks": -30, "vibrance": 20, "saturation": 15, "temperature": 12,
        "curves": {"master": [{"x": 0, "y": 0}, {"x": 64, "y": 44}, {"x": 192, "y": 212}, {"x": 255, "y": 255}]},
        "grading": {"shadows": {"hue": 210, "saturation": 25}},
    }))
}

fn styles() -> impl Iterator<Item = (String, Adjustments)> {
    let looks = built_in_looks().keys().map(|name| (name.clone(), look(name)));
    looks.chain([("film".to_owned(), film())])
}

#[test]
fn a_good_photo_hardly_needs_anything() {
    let pixels = people(|light| light);
    assert!(difference(&pixels, &finished(&pixels, &auto(&pixels))) < 4.0);
    for (name, style) in styles() {
        let (fixed, adaptive) = (finished(&pixels, &style), finished(&pixels, &laid(&pixels, &style)));
        assert!(difference(&fixed, &adaptive) < 9.0, "{name}");
    }
}

#[test]
fn a_dark_photo_gets_the_light_it_lacks() {
    let good = people(|light| light);
    for stops in [-1.5, -2.5] {
        let dark = people(brighter(stops));
        let settings = auto(&dark);
        assert!((0.6..=1.8).contains(&settings.exposure), "{settings:?}");
        assert!(difference(&good, &finished(&dark, &settings)) < 0.6 * difference(&good, &dark));
    }
}

#[test]
fn night_stays_night() {
    // Darkness with a lamp in it.
    let mut colors = [[9, 10, 16], [16, 16, 24], [24, 22, 26], [34, 28, 26], [46, 36, 28]].repeat(6);
    colors.push([255, 236, 190]);
    let night = photo(&colors, |light| light);
    assert!(auto(&night).exposure < 0.4, "{:?}", auto(&night));
    for (name, style) in styles() {
        let settings = laid(&night, &style);
        assert!(brightness(&finished(&night, &settings)) < 60.0, "{name} {settings:?}");
    }
}

#[test]
fn the_moon_keeps_its_face() {
    // The disc covers a hundredth of the photo, and reaches white with one stop more.
    let mut colors = [[7, 8, 12], [10, 11, 16], [14, 15, 20], [20, 21, 26], [28, 28, 32]].repeat(20);
    colors.push([188, 186, 178]);
    let settings = auto(&photo(&colors, |light| light));
    assert!(settings.exposure > 0.3 && settings.exposure <= 1.0, "{settings:?}");
}

#[test]
fn snow_stays_white_and_fog_soft() {
    let snow =
        photo(&[[238, 240, 244], [228, 232, 238], [246, 247, 249], [214, 220, 230], [60, 62, 66]], |light| light);
    let fog =
        photo(&[[172, 176, 180], [184, 187, 190], [198, 200, 202], [212, 213, 214], [160, 165, 168]], |light| light);
    assert!(brightness(&finished(&snow, &auto(&snow))) > brightness(&snow) - 8.0);
    let settings = auto(&fog);
    assert!(settings.contrast < 8.0 && settings.blacks > -8.0 && settings.exposure.abs() < 0.1, "{settings:?}");
    for (name, style) in styles() {
        let of = |settings: &Adjustments| {
            let develop = Develop::new(settings, None).expect("a known look");
            develop.in_space(Space::Srgb)([240.0 / 255.0; 3])[1]
        };
        assert!(of(&laid(&snow, &style)) > of(&style) - 0.03, "{name}");
    }
}

#[test]
fn a_sunset_stays_warm() {
    let evening =
        photo(&[[250, 170, 70], [236, 140, 60], [210, 110, 60], [120, 66, 44], [60, 38, 34], [30, 22, 24]], |light| {
            light
        });
    let warmth = |pixels: &[u8]| mean(pixels, |[red, _, blue]| red - blue);
    assert!(warmth(&finished(&evening, &auto(&evening))) > 0.85 * warmth(&evening));
    let golden = look("golden");
    let (fixed, adaptive) = (finished(&evening, &golden), finished(&evening, &laid(&evening, &golden)));
    assert!(warmth(&adaptive) > 0.8 * warmth(&fixed));
}

#[test]
fn a_cast_is_lessened_but_leaves_are_left_alone() {
    let away_from_grey = |pixels: &[u8]| difference(&people(|light| light), pixels);
    // Under a tube, which has no excuse to be green.
    let green = people(in_light([0.78, 1.0, 0.9]));
    let settings = auto(&green);
    assert!(settings.tint > 5.0, "{settings:?}");
    assert!(away_from_grey(&finished(&green, &settings)) < 0.9 * away_from_grey(&green));

    let leaves = photo(&[[60, 88, 34], [84, 116, 50], [112, 140, 70], [38, 56, 24], [140, 166, 92]], |light| light);
    let settings = auto(&leaves);
    assert!(settings.tint.abs() < 6.0 && settings.temperature.abs() < 6.0, "{settings:?}");
}

#[test]
fn a_photo_in_grey_or_sepia_gets_no_colour_of_its_own() {
    let grey = |light: [f64; 3]| [light[1]; 3];
    let sepia = |light: [f64; 3]| [light[1], light[1] * 0.82, light[1] * 0.6];
    for pixels in [people(grey), people(sepia)] {
        for settings in [auto(&pixels), laid(&pixels, &look("dusk"))] {
            let colour = [settings.temperature, settings.tint, settings.vibrance, settings.saturation];
            assert_eq!(colour, [0.0; 4]);
            assert_eq!(settings.ranges, Adjustments::default().ranges);
        }
    }
}

#[test]
fn every_picture_gets_valid_settings_and_always_the_same() {
    let one = |color: [u8; 3]| color.repeat(WIDTH * HEIGHT);
    let noise: Vec<u8> = (0..WIDTH * HEIGHT * 3).map(|at| (at * 7919 % 251).to_le_bytes()[0]).collect();
    let pictures: [(&str, Vec<u8>, usize); 13] = [
        ("black", one([0; 3]), WIDTH),
        ("white", one([255; 3]), WIDTH),
        ("grey", one([128; 3]), WIDTH),
        ("nearly black", one([3; 3]), WIDTH),
        ("nearly white", one([251; 3]), WIDTH),
        ("red", one([255, 0, 0]), WIDTH),
        ("blue", one([0, 0, 255]), WIDTH),
        ("black and white", one([0; 3]).into_iter().chain(one([255; 3])).collect(), WIDTH),
        ("noise", noise, WIDTH),
        ("a pixel", vec![90, 120, 60], 1),
        ("a line", people(|light| light), WIDTH * HEIGHT),
        ("nothing", Vec::new(), WIDTH),
        ("no width", people(|light| light), 0),
    ];
    for (name, pixels, width) in pictures {
        let picture = Picture::new(&pixels, width);
        let own = Adjustments::default();
        let settings = corrected(&picture, &own, None).expect("no look");
        assert!(settings.is_valid(), "{name} {settings:?}");
        assert_eq!(Ok(settings), corrected(&Picture::new(&pixels, width), &own, None));
        for (style_name, style) in styles() {
            let settings = fitted(&picture, &own, &style, None).expect("a known look");
            assert!(settings.is_valid(), "{style_name} on {name} {settings:?}");
            assert_eq!(
                Ok(settings),
                fitted(&Picture::new(&pixels, width), &own, &style, None),
                "{style_name} on {name}"
            );
        }
    }
}

#[test]
fn a_picture_that_says_nothing_gets_just_the_style() {
    for pixels in [[0; 3].repeat(WIDTH * HEIGHT), [255; 3].repeat(WIDTH * HEIGHT), Vec::new()] {
        assert!(auto(&pixels).is_neutral());
        assert_eq!(laid(&pixels, &look("dusk")), look("dusk"));
    }
}

/// Transparent parts of a photo are white or black in its preview.
#[test]
fn what_surrounds_a_cut_out_does_not_count() {
    let dark = people(brighter(-1.5));
    let alone = laid(&dark, &look("dusk"));
    for around in [0, 255] {
        let mut pixels = dark.clone();
        pixels.extend(vec![around; dark.len()]);
        let settings = laid(&pixels, &look("dusk"));
        assert!((settings.exposure - alone.exposure).abs() < 0.2, "{settings:?} instead of {alone:?}");
    }
}

#[test]
fn a_hard_style_does_not_sink_a_dark_photo_or_bleach_a_bright_one() {
    let black = |pixels: &[u8]| part(pixels, |pixel| pixel.into_iter().all(|channel| channel < 14.0));
    let white = |pixels: &[u8]| part(pixels, |pixel| pixel.into_iter().any(|channel| channel > 250.0));
    let dark = people(brighter(-1.5));
    let (fixed, adaptive) = (finished(&dark, &film()), finished(&dark, &laid(&dark, &film())));
    assert!(black(&adaptive) < 0.6 * black(&fixed), "{} of {}", black(&adaptive), black(&fixed));

    let hard = adjustments(json!({"exposure": 0.7, "contrast": 40, "whites": 40}));
    let bright = people(brighter(0.4));
    let (fixed, adaptive) = (finished(&bright, &hard), finished(&bright, &laid(&bright, &hard)));
    assert!(white(&adaptive) < 0.8 * white(&fixed), "{} of {}", white(&adaptive), white(&fixed));
}

#[test]
fn skin_keeps_its_hue_and_does_not_glow() {
    let colors = [[40, 42, 46], [92, 92, 94], [160, 160, 162], [172, 172, 172], [214, 214, 214], SKIN, SKIN];
    let portrait = photo(&colors, |light| light);
    let loud =
        adjustments(json!({"saturation": 60, "vibrance": 40, "ranges": {"orange": {"hue": 60, "saturation": 40}}}));
    let [hue, saturation] = hue_and_saturation(SKIN.map(f64::from));
    let off = |settings: &Adjustments| {
        let now = hue_and_saturation(skin(settings));
        [(now[0] - hue).abs(), now[1] - saturation]
    };
    let (fixed, adaptive) = (off(&loud), off(&laid(&portrait, &loud)));
    assert!(fixed[0] > 14.0 && fixed[1] > 0.25, "the style is too tame to show anything: {fixed:?}");
    assert!(adaptive[0] < 0.7 * fixed[0] && adaptive[1] < 0.7 * fixed[1], "{adaptive:?} instead of {fixed:?}");
}

/// Protected are skin, and colours that would glow.
#[test]
fn a_look_stays_recognisable_on_every_kind_of_photo() {
    let as_is = |light| light;
    let photos = [
        ("people", people(as_is)),
        ("a dark one", people(brighter(-1.5))),
        (
            "a meadow",
            photo(&[[60, 88, 34], [84, 116, 50], [112, 140, 70], [38, 56, 24], [140, 166, 92], [30, 34, 28]], as_is),
        ),
        (
            "a beach",
            photo(
                &[[92, 144, 206], [120, 168, 220], [150, 186, 226], [214, 196, 168], [226, 210, 186], [70, 62, 54]],
                as_is,
            ),
        ),
        ("snow", photo(&[[84, 130, 184], [64, 110, 168], [206, 206, 214], [226, 226, 232], [190, 190, 200]], as_is)),
        (
            "a pale room",
            photo(&[[226, 220, 214], [204, 198, 192], [180, 174, 168], [120, 112, 104], [52, 62, 58]], as_is),
        ),
        (
            "an evening",
            photo(&[[250, 170, 70], [236, 140, 60], [200, 110, 64], [120, 66, 44], [60, 38, 34], [30, 22, 24]], as_is),
        ),
    ];
    for (name, pixels) in photos {
        let corrected = finished(&pixels, &auto(&pixels));
        let labs = |pixels: &[u8]| -> Vec<[f64; 3]> {
            pixels.as_chunks::<3>().0.iter().map(|pixel| lab(pixel.map(f64::from))).collect()
        };
        for (style_name, style) in styles() {
            let pictures =
                [&pixels, &finished(&pixels, &style), &corrected, &finished(&pixels, &laid(&pixels, &style))];
            let [plain, exact, before, after] = pictures.map(|pixels| labs(pixels));
            let (mut kept, mut whole) = (0.0, 0.0);
            for at in 0..plain.len() {
                let hue = plain[at][2].atan2(plain[at][1]).to_degrees();
                let chroma = |lab: [f64; 3]| lab[1].hypot(lab[2]);
                let is_skin = name == "people" && (20.0..75.0).contains(&hue) && chroma(plain[at]) > 0.03;
                if is_skin || chroma(exact[at]) > 0.15 {
                    continue;
                }
                for axis in [1, 2] {
                    let way = exact[at][axis] - plain[at][axis];
                    kept += way * (after[at][axis] - before[at][axis]);
                    whole += way * way;
                }
            }
            // What a hard style does to the colours of a dark photo is mostly drowning them.
            let least = if style_name == "film" { 0.55 } else { 0.75 };
            #[expect(clippy::cast_precision_loss, reason = "a small picture")]
            let visible = whole > 0.008_f64.powi(2) * plain.len() as f64;
            assert!(!visible || kept > least * whole, "{style_name} on {name}: {:.2}", kept / whole);
        }
    }
}

#[test]
fn from_sensor_data_the_same_white_balance_takes_a_shorter_way_of_the_slider() {
    let found = |light: [f64; 3]| {
        let photo = people(in_light(light));
        [picture(&photo), picture(&photo).with_light()]
            .map(|photo| corrected(&photo, &Adjustments::default(), None).expect("no look"))
    };
    let [plain, from_data] = found([2.6, 0.9, 0.1]);
    assert!(from_data.temperature < -25.0 && from_data.temperature > plain.temperature, "{plain:?} {from_data:?}");
    assert!((Base::Light.acting(&from_data).temperature - plain.temperature).abs() <= 1.0);

    let [plain, from_data] = found([0.7, 1.0, 1.5]);
    assert!(plain.temperature > 10.0 && from_data == plain, "up to 25 both are the same");
}

#[test]
fn a_preset_warms_a_photo_as_much_from_its_sensor_data() {
    let photo = people(|light| light);
    let photo = [picture(&photo), picture(&photo).with_light()];
    for (own, preset) in [(0.0, 70.0), (40.0, 30.0), (-60.0, -20.0)] {
        let warm = |temperature| Adjustments { temperature, ..Adjustments::default() };
        // The same white balance on each scale.
        let own = [warm(own), Base::Light.laid(&warm(own))];
        let [plain, from_data] =
            [0, 1].map(|at| fitted(&photo[at], &own[at], &warm(preset), None).expect("no look").temperature);
        let acting = Base::Light.acting(&warm(from_data)).temperature;
        assert!((acting - plain).abs() <= 2.0, "{preset}: {plain} on the picture, {from_data} acts as {acting}");
        assert!(from_data.abs() < plain.abs(), "{plain} {from_data}");
    }
}

#[test]
fn a_teal_sky_is_no_cast_but_lamp_light_is() {
    let sky =
        photo(&[[110, 226, 222], [130, 220, 210], [90, 200, 206], [20, 34, 36], [12, 20, 22], [40, 60, 62]], |light| {
            light
        });
    let settings = auto(&sky);
    assert!(settings.temperature.abs() < 6.0 && settings.tint.abs() < 10.0, "{settings:?}");
    let lamp = people(in_light([1.25, 0.95, 0.55]));
    let good = people(|light| light);
    let settings = auto(&lamp);
    assert!(settings.temperature <= -4.0, "{settings:?}");
    assert!(difference(&good, &finished(&lamp, &settings)) < 0.95 * difference(&good, &lamp));
}

/// From fair and pink to very dark, in photos with little else.
#[test]
fn every_skin_leans_to_gold_and_keeps_its_depth() {
    let skins: [([u8; 3], bool); 7] = [
        ([226, 178, 172], false),
        ([224, 172, 143], false),
        ([206, 152, 122], false),
        ([190, 134, 100], false),
        ([141, 85, 60], true),
        ([98, 60, 44], true),
        ([70, 42, 31], true),
    ];
    for (skin, dark) in skins {
        let shade = skin.map(|channel| channel / 8 * 7);
        let colors =
            [[40, 42, 46], [92, 92, 94], [160, 160, 162], [172, 172, 172], [214, 214, 214], [66, 88, 120], skin, shade];
        let portrait = photo(&colors, |light| light);
        let [light, hue, saturation] = seen(skin, &Adjustments::default());
        for (name, settings) in [("auto", auto(&portrait)), ("portrait", laid(&portrait, &look("portrait")))] {
            let now = seen(skin, &settings);
            let said = format!("{name} on {skin:?}: {now:?} was {light} {hue} {saturation}");
            let gold = 60.0;
            assert!((now[1] - gold).abs() < (hue - gold).abs().max(6.0), "{said}");
            assert!((now[1] - hue).abs() < 14.0, "{said}");
            if dark {
                assert!((now[0] - light).abs() < 0.035 && now[2] > saturation, "{said}");
            } else {
                assert!((-0.01..0.09).contains(&(now[0] - light)) && now[2] < 1.12 * saturation, "{said}");
            }
        }
    }
}

#[test]
fn what_is_warm_all_over_is_no_skin() {
    let wood = photo(&[[150, 104, 62], [120, 80, 46], [176, 126, 80], [92, 58, 34], [200, 150, 104]], |light| light);
    assert_eq!(auto(&wood).ranges, Adjustments::default().ranges);
}

#[test]
fn dark_faces_do_not_drown_in_a_dark_style() {
    let face = [84, 52, 40];
    let group = photo(
        &[[222, 220, 214], [200, 198, 194], [150, 148, 146], [90, 90, 92], [40, 40, 44], [196, 150, 112], face],
        |light| light,
    );
    let dark = adjustments(json!({"exposure": -0.6, "contrast": 28, "shadows": -14, "blacks": -16}));
    let lightness = |settings: &Adjustments| seen(face, settings)[0];
    let before = lightness(&Adjustments::default());
    let (fixed, adaptive) = (lightness(&dark), lightness(&laid(&group, &dark)));
    assert!(before - adaptive < 0.45 * (before - fixed), "{before} became {adaptive} instead of {fixed}");
}

#[test]
fn a_series_becomes_one() {
    let series = [
        people(|light| light),
        people(brighter(-1.2)),
        people(brighter(-2.0)),
        people(in_light([0.86, 0.96, 1.0])),
        people(in_light([0.85, 1.0, 0.8])),
    ];
    for (name, style) in styles() {
        let spread = |lay: &dyn Fn(&[u8]) -> Adjustments| -> f64 {
            let done: Vec<Vec<u8>> = series.iter().map(|pixels| finished(pixels, &lay(pixels))).collect();
            done[1..].iter().map(|other| difference(&done[0], other)).sum()
        };
        let (fixed, adaptive) = (spread(&|_| style.clone()), spread(&|pixels| laid(pixels, &style)));
        assert!(adaptive < 0.7 * fixed, "{name}: {adaptive:.1} instead of {fixed:.1}");
    }
}

#[test]
fn what_the_user_set_stays_exactly() {
    let dark = people(brighter(-1.5));
    let own = adjustments(json!({
        "exposure": 0.333, "contrast": -7.5, "tint": 2.5, "saturation": 11, "ranges": {"orange": {"hue": 3.5}, "blue": {"hue": 9}},
        "curves": {"red": [{"x": 0, "y": 9}, {"x": 255, "y": 250}]}, "look": {"name": "ember", "strength": 40},
    }));
    let kept = |settings: &Adjustments| {
        let Adjustments { exposure, contrast, temperature, tint, saturation, ranges, curves, .. } = settings.clone();
        (exposure, contrast, [temperature, tint], saturation, ranges, curves)
    };
    let corrected = corrected(&picture(&dark), &own, None).expect("a known look");
    assert_eq!(kept(&corrected), kept(&own));
    assert_eq!(corrected.look, own.look);
    let neutral = Adjustments { exposure: 0.0, ..own.clone() };
    let corrected = elea_color::corrected(&picture(&dark), &neutral, None).expect("a known look");
    assert!(corrected.exposure > 0.3, "what is neutral may be chosen: {corrected:?}");
    assert_eq!(kept(&Adjustments { exposure: own.exposure, ..corrected }), kept(&own));

    let dusk = fitted(&picture(&dark), &own, &look("dusk"), None).expect("a known look");
    assert_eq!(kept(&dusk), kept(&own));
    assert_eq!(dusk.look.expect("the look").name, "dusk");
}

#[test]
fn a_style_of_more_than_a_look_replaces_all_but_exposure_and_white_balance() {
    let good = people(|light| light);
    let own = adjustments(json!({
        "exposure": 0.5, "temperature": -10, "whites": 80, "evenLight": 30, "noise": 20, "sharpness": {"amount": 40, "radius": 2}, "curves": {"red": [{"x": 0, "y": 90}, {"x": 255, "y": 255}]},
        "look": {"name": "ember", "strength": 40},
    }));
    let settings = fitted(&picture(&good), &own, &film(), None).expect("a known look");
    // The author's own exposure and warmth, or the part of them the strength leaves, come on top.
    assert!(settings.exposure > 0.5 && settings.exposure <= 0.7, "{settings:?}");
    assert!(settings.temperature > -10.0 && settings.temperature <= 2.0, "{settings:?}");
    assert!(settings.whites < 40.0, "{settings:?}");
    assert_eq!(settings.curves.red, film().curves.red);
    assert_eq!((settings.look, settings.even_light, settings.noise), (None, 30.0, 20.0));
    assert_eq!(settings.sharpness, own.sharpness);
    let sharp = adjustments(json!({"contrast": 5, "sharpness": {"amount": 10}}));
    let sharp = fitted(&picture(&good), &own, &sharp, None).expect("no look");
    assert_eq!((sharp.sharpness.amount, sharp.sharpness.radius, sharp.noise), (10.0, 1.0, 20.0));
    let even = fitted(&picture(&good), &own, &adjustments(json!({"contrast": 5, "evenLight": 10})), None);
    assert!((even.expect("no look").even_light - 10.0).abs() < 1e-9);
}

#[test]
fn an_exposure_that_is_chosen_changes_light_as_the_one_there_is_or_that_of_the_style() {
    let (dark, good) = (picture(&people(brighter(-1.5))), picture(&people(|light| light)));
    let newest = Some(PROCESS);
    let none = Adjustments::default();
    let old = adjustments(json!({"exposure": 0.4, "contrast": 5}));
    let new = Adjustments { process: newest, ..old.clone() };
    let of = |picture: &Picture, own: &Adjustments, style: &Adjustments, newest: Option<u8>| {
        let found = with_style(picture, own, style, None, Exposing::of(own, &[], newest)).expect("a known look");
        (found.exposure != 0.0, found.process)
    };
    assert_eq!(of(&dark, &none, &none, newest), (true, newest));
    assert_eq!(of(&dark, &none, &look("dusk"), newest), (true, newest));
    assert_eq!(of(&dark, &none, &none, None), (true, None), "the server knows no other");
    assert_eq!(of(&dark, &none, &old, newest), (true, None), "a preset from before");
    assert_eq!(of(&dark, &none, &new, newest), (true, newest));
    assert_eq!(of(&dark, &old, &new, newest), (true, None), "both add up");
    assert_eq!(of(&dark, &new, &old, newest), (true, newest));
    assert_eq!(of(&good, &none, &adjustments(json!({"contrast": 5})), newest).1, None, "nothing to say it of");
}

#[test]
fn doing_it_again_adds_next_to_nothing() {
    for pixels in [people(|light| light), people(brighter(-1.5)), people(in_light([0.8, 1.0, 0.72]))] {
        let picture = picture(&pixels);
        let once = auto(&pixels);
        let twice = corrected(&picture, &once, None).expect("no look");
        assert!(difference(&finished(&pixels, &once), &finished(&pixels, &twice)) < 2.5, "{once:?} {twice:?}");
        // One look over another ends near where it would have from the start.
        let direct = laid(&pixels, &look("dusk"));
        let over = fitted(&picture, &laid(&pixels, &look("ember")), &look("dusk"), None).expect("a known look");
        assert!(difference(&finished(&pixels, &direct), &finished(&pixels, &over)) < 4.0, "{direct:?} {over:?}");
    }
}

#[test]
fn more_strength_is_never_less_of_a_change() {
    let own = adjustments(json!({"contrast": 10, "temperature": 6}));
    for pixels in [people(|light| light), people(brighter(-1.5))] {
        let before = finished(&pixels, &own);
        for (name, style) in styles() {
            let full = fitted(&picture(&pixels), &own, &style, None).expect("a known look");
            let mut last = 0.0;
            for strength in [0.0, 25.0, 50.0, 75.0, 100.0] {
                let change = difference(&before, &finished(&pixels, &own.towards(&full, strength)));
                assert!(strength > 0.0 || change == 0.0, "{name}");
                assert!(change >= last, "{name} at {strength}");
                last = change;
            }
        }
    }
}

#[test]
fn a_look_in_grey_is_laid_on_whole() {
    let settings = laid(&people(brighter(-1.0)), &look("charcoal"));
    assert_eq!(settings.look, look("charcoal").look);
    assert_eq!(settings.ranges, Adjustments::default().ranges);
}

#[test]
fn an_imported_look_is_fitted_and_a_missing_one_refused() {
    let hash = "a".repeat(64);
    let style = adjustments(json!({"look": {"name": "Hard", "lut": hash, "strength": 100}}));
    let bend = |step: usize| {
        let value = f64::from(u8::try_from(step).expect("a small number")) / 8.0;
        value * value * (3.0 - 2.0 * value) * value.sqrt()
    };
    let line = |at: usize| {
        let [red, green, blue] = [at % 9, at / 9 % 9, at / 81].map(bend);
        format!("{red} {green} {blue}")
    };
    let lines: Vec<String> = iter::once("LUT_3D_SIZE 9".to_owned()).chain((0..9 * 9 * 9).map(line)).collect();
    let cube = Arc::new(Cube::parse(lines.join("\n").as_bytes()).expect("a table").0);
    let dark = people(brighter(-1.0));
    let own = Adjustments::default();
    let settings = fitted(&picture(&dark), &own, &style, Some(&cube)).expect("the table is there");
    assert!(settings.is_valid() && settings.exposure > 0.3, "{settings:?}");
    assert_eq!(settings.look.expect("the look").lut, style.look.clone().expect("the look").lut);

    assert!(fitted(&picture(&dark), &own, &style, None).is_err());
    assert!(fitted(&picture(&dark), &own, &look("no such look"), None).is_err());
    assert!(corrected(&picture(&dark), &look("no such look"), None).is_err());
}
