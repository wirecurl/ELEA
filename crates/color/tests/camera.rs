//! The curve that gives a RAW the light of its camera.
#![expect(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    reason = "places in small pictures and channels of 0 to 1"
)]

use elea_color::{CameraCurve, Space, ToneSurvey, Tones};

type Rgb = [f64; 3];

/// A picture in linear light, row by row.
#[derive(Clone)]
struct Scene {
    width: usize,
    height: usize,
    light: Vec<Rgb>,
}

fn encode(light: f64) -> f64 {
    if light <= 0.003_130_8 { light * 12.92 } else { 1.055 * light.powf(1.0 / 2.4) - 0.055 }
}

fn decode(shown: f64) -> f64 {
    if shown <= 0.040_45 { shown / 12.92 } else { ((shown + 0.055) / 1.055).powf(2.4) }
}

/// As cameras bend light: brighter in the middle, with a soft end.
fn camera(light: f64) -> f64 {
    let bright = 1.0 - (-light * 5.0).exp();
    let light = bright / (1.0 - (-5.0_f64).exp());
    light * light.sqrt().sqrt()
}

impl Scene {
    fn new(width: usize, height: usize, light: impl Fn(f64, f64) -> Rgb) -> Self {
        let place = |at: usize, of: usize| (at as f64 + 0.5) / of as f64;
        let light = (0..height)
            .flat_map(|row| (0..width).map(move |column| (column, row)))
            .map(|(column, row)| light(place(column, width), place(row, height)))
            .collect();
        Self { width, height, light }
    }

    /// Every tone from black to white across, in many weak colours down, brightest and darkest in the middle.
    fn tones() -> Self {
        Self::new(600, 400, |x, y| {
            let light = ((x * 2.0 - 1.0).abs() * 9.0 - 9.0).exp2();
            let tint = |turn: f64| 1.0 + 0.12 * ((y + turn / 3.0) * std::f64::consts::TAU).sin();
            [0.0, 1.0, 2.0].map(|turn| (light * tint(turn)).min(1.0))
        })
    }

    fn map(&self, change: impl Fn(Rgb) -> Rgb) -> Self {
        Self { light: self.light.iter().map(|color| change(*color)).collect(), ..self.clone() }
    }

    fn cut(&self, (left, top): (usize, usize), (width, height): (usize, usize)) -> Self {
        let rows = (top..top + height).flat_map(|row| &self.light[row * self.width + left..][..width]);
        Self { width, height, light: rows.copied().collect() }
    }

    fn turned(&self) -> Self {
        let place = |column: usize, row: usize| self.light[(self.height - 1 - column) * self.width + row];
        let light = (0..self.width).flat_map(|row| (0..self.height).map(move |column| place(column, row))).collect();
        Self { width: self.height, height: self.width, light }
    }

    fn with_bars(&self, (across, down): (usize, usize)) -> Self {
        let (width, height) = (self.width + 2 * across, self.height + 2 * down);
        let mut light = vec![[0.0; 3]; width * height];
        for (row, line) in self.light.chunks(self.width).enumerate() {
            light[(row + down) * width + across..][..self.width].copy_from_slice(line);
        }
        Self { width, height, light }
    }

    fn full(&self) -> (u32, u32) {
        (self.width as u32, self.height as u32)
    }

    fn pixels_16(&self) -> Vec<u8> {
        let number = |light: &f64| ((encode(*light) * 65535.0 + 0.5) as u16).to_ne_bytes();
        self.light.iter().flatten().flat_map(number).collect()
    }

    fn pixels_8(&self) -> Vec<u8> {
        self.light.iter().flatten().map(|light| (encode(*light) * 255.0 + 0.5) as u8).collect()
    }

    fn raw(&self) -> Tones {
        let mut survey = ToneSurvey::new(self.full(), Space::Srgb);
        self.pixels_16().chunks(6000).for_each(|part| survey.add_16(part));
        survey.tones()
    }

    fn jpeg(&self) -> Tones {
        let mut survey = ToneSurvey::new(self.full(), Space::Srgb);
        survey.add_8(&self.pixels_8());
        survey.tones()
    }
}

/// What the curve makes of a colour, both in linear light.
fn drawn(curve: &CameraCurve, light: Rgb) -> Rgb {
    let mut pixel: Vec<u8> = light.iter().flat_map(|c| ((encode(*c) * 65535.0 + 0.5) as u16).to_ne_bytes()).collect();
    curve.apply_16(&mut pixel);
    [0, 1, 2].map(|at| decode(f64::from(u16::from_ne_bytes([pixel[2 * at], pixel[2 * at + 1]])) / 65535.0))
}

/// How bright a grey is shown, from 0 to 1.
fn shown(curve: &CameraCurve, light: f64) -> f64 {
    encode(drawn(curve, [light; 3])[1])
}

/// How far greys are from what `camera` makes of them, at the most.
fn off(curve: &CameraCurve, camera: impl Fn(f64) -> f64) -> f64 {
    (0..=60)
        .map(|step| (f64::from(step) / 10.0 - 6.0).exp2())
        .map(|light| (shown(curve, light) - encode(camera(light))).abs())
        .fold(0.0, f64::max)
}

#[test]
fn a_raw_gets_the_light_of_the_picture_of_the_camera() {
    let scene = Scene::tones();
    let curve = CameraCurve::new(&scene.raw(), &scene.map(|color| color.map(camera)).jpeg());
    assert!(off(&curve, camera) < 0.015, "{}", off(&curve, camera));
    assert!(off(&curve, |light| light) > 0.15, "the scene tells the two apart");
    // Without anything white in it, what is brighter than all of it is a guess.
    let same = CameraCurve::new(&scene.raw(), &scene.jpeg());
    assert!(off(&same, |light| light) < 0.035, "{}", off(&same, |light| light));
}

#[test]
fn a_small_picture_of_the_camera_is_enough() {
    let small = Scene::new(180, 120, |x, y| {
        let light = ((x * 2.0 - 1.0).abs() * 9.0 - 9.0).exp2();
        let tint = |turn: f64| 1.0 + 0.12 * ((y + turn / 3.0) * std::f64::consts::TAU).sin();
        [0.0, 1.0, 2.0].map(|turn| camera((light * tint(turn)).min(1.0)))
    });
    let curve = CameraCurve::new(&Scene::tones().raw(), &small.jpeg());
    assert!(off(&curve, camera) < 0.02, "{}", off(&curve, camera));
}

/// Above and below is something bright that the camera cut off or laid bars over.
#[test]
fn only_what_both_show_counts() {
    let wide = Scene::tones();
    let mut raw = Scene { width: 600, height: 500, light: vec![[0.9; 3]; 600 * 500] };
    raw.light[50 * 600..450 * 600].copy_from_slice(&wide.light);
    let shown = wide.map(|color| color.map(camera));
    for (case, picture) in [
        ("cut", shown.clone()),
        ("bars above and below", shown.with_bars((0, 50))),
        ("turned", shown.turned()),
        ("turned, with bars", shown.with_bars((0, 50)).turned()),
    ] {
        let curve = CameraCurve::new(&raw.raw(), &picture.jpeg());
        assert!(off(&curve, camera) < 0.02, "{case}: {}", off(&curve, camera));
    }
    let narrow = shown.cut((100, 0), (400, 400));
    let square = CameraCurve::new(&wide.cut((100, 0), (400, 400)).raw(), &narrow.cut((0, 50), (400, 300)).jpeg());
    assert!(off(&square, camera) < 0.04, "{}", off(&square, camera));
}

#[test]
fn a_dark_side_of_the_photo_is_no_bar() {
    let dark = |x: f64, light: Rgb| if x < 0.2 { [0.0002; 3] } else { light };
    let tones = Scene::tones();
    let scene = Scene::new(600, 400, |x, y| {
        dark(x, tones.light[(y * 400.0) as usize * 600 + (((x - 0.2).max(0.0) / 0.8) * 600.0) as usize])
    });
    let curve = CameraCurve::new(&scene.raw(), &scene.map(|color| color.map(camera)).jpeg());
    assert!(off(&curve, camera) < 0.02, "{}", off(&curve, camera));
}

#[test]
fn a_black_and_white_picture_only_tells_how_bright() {
    let scene = Scene::tones();
    // The tone in the middle, without the edges of the picture, which do not count.
    let middle = encode(camera((-4.86_f64).exp2()));
    let grey = |hard: f64| {
        scene.map(|color| {
            let light = 0.2126 * color[0] + 0.7152 * color[1] + 0.0722 * color[2];
            [decode((middle + (encode(camera(light)) - middle) * hard).clamp(0.0, 1.0)); 3]
        })
    };
    let (soft, hard) =
        (CameraCurve::new(&scene.raw(), &grey(1.0).jpeg()), CameraCurve::new(&scene.raw(), &grey(2.0).jpeg()));
    for light in [0.02, 0.1, 0.3] {
        assert!(
            (shown(&soft, light) - shown(&hard, light)).abs() < 0.03,
            "the contrast of the style is not taken over"
        );
        let leaf = drawn(&hard, [light * 0.5, light, light * 0.3]);
        assert!(leaf[1] > 1.5 * leaf[0] && leaf[0] > leaf[2], "{leaf:?}");
    }
    let darker = CameraCurve::new(&scene.raw(), &grey(1.0).map(|color| color.map(|light| light * 0.4)).jpeg());
    assert!(shown(&darker, 0.1) < shown(&soft, 0.1) - 0.05);
}

/// Nearly everything has one brightness, so that there are no two tones a curve could go through.
#[test]
fn a_picture_of_few_tones_gets_the_usual_curve_as_bright_as_it_is() {
    let wall = Scene::new(300, 200, |_, y| if y < 0.5 { [0.12, 0.1, 0.08] } else { [0.12, 0.101, 0.08] });
    for bright in [0.6, 1.5, 3.0] {
        let curve = CameraCurve::new(&wall.raw(), &wall.map(|color| color.map(|light| light * bright)).jpeg());
        let light = 0.102;
        assert!((shown(&curve, light) - encode(light * bright)).abs() < 0.02, "{bright}: {}", shown(&curve, light));
        assert!(shown(&curve, 0.0) < 1e-6 && shown(&curve, light / 4.0) < shown(&curve, light) - 0.1);
    }
}

/// Of any two pictures, however little they have to do with each other.
#[test]
fn more_light_is_never_darker_and_every_colour_can_be_shown() {
    let tones = Scene::tones();
    let flat = |light: f64| Scene::new(40, 30, move |_, _| [light; 3]);
    let single = Scene::new(1, 1, |_, _| [0.2, 0.3, 0.1]);
    let line = Scene::new(700, 1, |x, _| [x, x * x, 0.3]);
    let noise =
        Scene::new(90, 60, |x, y| [0.0, 1.0, 2.0].map(|turn| ((x * 91.7 + y * 47.3 + turn) * 13.7).sin().abs()));
    let scenes =
        [tones.clone(), tones.map(|color| color.map(camera)), flat(0.0), flat(1.0), flat(0.3), single, line, noise];
    for (raw, camera) in scenes.iter().flat_map(|raw| scenes.iter().map(move |camera| (raw, camera))) {
        let curve = CameraCurve::new(&raw.raw(), &camera.jpeg());
        let case = format!("{:?} by {:?}", raw.full(), camera.full());
        assert!(shown(&curve, 0.0) < 1e-6, "{case}");
        let mut last = [0.0; 3];
        for step in 0..=400 {
            let grey = drawn(&curve, [decode(f64::from(step) / 400.0); 3]);
            assert!(
                (grey[0] - grey[2]).abs() < 1e-4 && (grey[0] - grey[1]).abs() < 1e-4,
                "{case}: {grey:?} is no grey"
            );
            assert!(grey[0] >= last[0] - 1e-6, "{case}: {step}");
            last = grey;
        }
    }
}

#[test]
fn colours_become_as_strong_as_the_camera_shows_them_and_keep_their_hue() {
    let scene = Scene::tones();
    let curve = CameraCurve::new(&scene.raw(), &scene.map(|color| color.map(camera)).jpeg());
    let steps = [0.0, 0.02, 0.1, 0.4, 0.8, 1.0];
    for color in steps.iter().flat_map(|red| steps.iter().map(move |green| [*red, *green])) {
        for color in steps.map(|blue| [color[0], color[1], blue]) {
            let after = drawn(&curve, color);
            let ends = |color: Rgb| (color.into_iter().fold(1.0, f64::min), color.into_iter().fold(0.0, f64::max));
            let ((low, high), (dark, bright)) = (ends(color), ends(after));
            assert!((encode(bright) - encode(camera(high))).abs() < 0.02, "{color:?} {after:?}");
            assert!((encode(dark) - encode(camera(low))).abs() < 0.02, "{color:?} {after:?}");
            for channel in 0..3 {
                let place = (color[channel] - low) * (bright - dark) - (after[channel] - dark) * (high - low);
                assert!(place.abs() < 1e-4, "{color:?} {after:?}");
            }
        }
    }
}

/// The sky around the sun: two channels are full, and it is not white.
#[test]
fn what_is_bright_is_not_bleached() {
    let scene = Scene::tones();
    let curve = CameraCurve::new(&scene.raw(), &scene.map(|color| color.map(camera)).jpeg());
    let glow = drawn(&curve, [1.0, 1.0, 0.3]);
    assert!(glow[2] < 0.9 && glow[0] > 0.99, "{glow:?}");
    assert!((shown(&curve, 1.0) - 1.0).abs() < 1e-3);
}

#[test]
fn more_light_keeps_every_hue_even_beyond_white() {
    let curve = CameraCurve::brighter(2.0);
    for (light, wanted) in [
        ([0.1, 0.2, 0.05], [0.2, 0.4, 0.1]),
        ([0.0; 3], [0.0; 3]),
        ([0.7; 3], [1.0; 3]),
        // An orange sun does not turn yellow, though its green is full, too.
        ([1.0, 0.6, 0.2], [1.0, 0.7, 0.4]),
    ] {
        let shown = drawn(&curve, light);
        assert!(shown.iter().zip(wanted).all(|(shown, wanted)| (shown - wanted).abs() < 1e-3), "{light:?}: {shown:?}");
    }
    let same = drawn(&CameraCurve::brighter(1.0), [0.3, 0.9, 0.01]);
    assert!(same.iter().zip([0.3, 0.9, 0.01]).all(|(shown, light)| (shown - light).abs() < 1e-4), "{same:?}");
}
