//! What the develop settings of Lightroom and Camera Raw mean here. The sliders with the names of the 2012 process are
//! taken over as they are: they do the same kind of thing with the same reach, though never exactly the same.

use std::collections::{BTreeMap, BTreeSet};

use elea_color::Spline;
use elea_detail::RADII;
use elea_protocol::{
    Adjustments, CURVE_END, ColorRange, ColorRanges, CurvePoint, Curves, Grading, Grain, MAX_AMOUNT, MAX_CURVE_POINTS,
    MAX_EXPOSURE, PROCESS, PresetFailureReason, PresetNote, PresetNoteKind, Sharpness, Tone, Vignette,
};

use super::Refusal;

/// The settings of a file by their names in the schema of Camera Raw, whatever form the file has.
#[derive(Debug, Default)]
pub struct Settings {
    pub values: BTreeMap<String, String>,
    /// The points of curves, x and y by turns.
    pub lists: BTreeMap<String, Vec<String>>,
    /// Settings that are more than a value and are there at all, such as masks.
    pub structures: BTreeSet<String>,
    pub profile: Option<Profile>,
}

/// The profile a preset picks, with the settings it brings along.
#[derive(Debug, Default)]
pub struct Profile {
    pub name: Option<String>,
    pub grey: bool,
    pub table: bool,
}

const COLORS: [&str; 8] = ["Red", "Orange", "Yellow", "Green", "Aqua", "Blue", "Purple", "Magenta"];
/// Profiles that leave a photo as the camera or the program renders it anyway.
const PLAIN_PROFILES: [&str; 6] =
    ["Adobe Color", "Adobe Standard", "Adobe Monochrome", "Color", "Monochrome", "Embedded"];

/// How far a vignette spares what is bright.
const VIGNETTE_HIGHLIGHTS: &str = "PostCropVignetteHighlightContrast";
/// Where Camera Raw itself begins with sharpening and noise in colour, as raw data needs both. A photo begins here with the
/// picture of its camera, which has had as much, so only what goes beyond that is taken.
const USUAL_SHARPNESS: f64 = 40.0;
const USUAL_COLOR_NOISE: f64 = 25.0;
const MAX_SHARPNESS: f64 = 150.0;
/// The finer settings of sharpening, noise and noise in colour, which mean nothing without these.
const SHARPNESS_SHAPE: &[&str] = &["SharpenDetail"];
const NOISE_SHAPE: &[&str] = &["LuminanceNoiseReductionDetail", "LuminanceNoiseReductionContrast"];
const COLOR_NOISE_SHAPE: &[&str] = &["ColorNoiseReductionDetail", "ColorNoiseReductionSmoothness"];
/// Settings that do nothing at another value than 0.
const USUAL: &[(&str, f64)] = &[
    ("Amount", 1.0),
    ("SharpenDetail", 25.0),
    ("LuminanceNoiseReductionDetail", 50.0),
    ("ColorNoiseReductionDetail", 50.0),
    ("ColorNoiseReductionSmoothness", 50.0),
];
/// Settings without a counterpart: what they are about, their name and the values that do nothing.
const LEFT_OUT: &[(PresetNoteKind, &str, &[f64])] = &[
    (PresetNoteKind::Clarity, "Clarity", &[0.0]),
    (PresetNoteKind::Vignette, VIGNETTE_HIGHLIGHTS, &[0.0]),
    (PresetNoteKind::Vignette, "VignetteAmount", &[0.0]),
    (PresetNoteKind::LensCorrection, "LensProfileEnable", &[0.0]),
    (PresetNoteKind::LensCorrection, "LensManualDistortionAmount", &[0.0]),
    (PresetNoteKind::LensCorrection, "AutoLateralCA", &[0.0]),
    (PresetNoteKind::LensCorrection, "ChromaticAberrationR", &[0.0]),
    (PresetNoteKind::LensCorrection, "ChromaticAberrationB", &[0.0]),
    (PresetNoteKind::LensCorrection, "Defringe", &[0.0]),
    (PresetNoteKind::LensCorrection, "DefringePurpleAmount", &[0.0]),
    (PresetNoteKind::LensCorrection, "DefringeGreenAmount", &[0.0]),
    (PresetNoteKind::Transform, "PerspectiveUpright", &[0.0]),
    (PresetNoteKind::Transform, "PerspectiveVertical", &[0.0]),
    (PresetNoteKind::Transform, "PerspectiveHorizontal", &[0.0]),
    (PresetNoteKind::Transform, "PerspectiveRotate", &[0.0]),
    (PresetNoteKind::Transform, "PerspectiveAspect", &[0.0]),
    (PresetNoteKind::Transform, "PerspectiveScale", &[100.0]),
    (PresetNoteKind::Transform, "PerspectiveX", &[0.0]),
    (PresetNoteKind::Transform, "PerspectiveY", &[0.0]),
    (PresetNoteKind::Crop, "CropAngle", &[0.0]),
    (PresetNoteKind::Crop, "CropTop", &[0.0]),
    (PresetNoteKind::Crop, "CropLeft", &[0.0]),
    (PresetNoteKind::Crop, "CropBottom", &[1.0]),
    (PresetNoteKind::Crop, "CropRight", &[1.0]),
    (PresetNoteKind::Calibration, "ShadowTint", &[0.0]),
    (PresetNoteKind::Calibration, "RedHue", &[0.0]),
    (PresetNoteKind::Calibration, "RedSaturation", &[0.0]),
    (PresetNoteKind::Calibration, "GreenHue", &[0.0]),
    (PresetNoteKind::Calibration, "GreenSaturation", &[0.0]),
    (PresetNoteKind::Calibration, "BlueHue", &[0.0]),
    (PresetNoteKind::Calibration, "BlueSaturation", &[0.0]),
    (PresetNoteKind::Hdr, "HDREditMode", &[0.0]),
    (PresetNoteKind::Automatic, "AutoTone", &[0.0]),
    (PresetNoteKind::Automatic, "AutoExposure", &[0.0]),
    (PresetNoteKind::Automatic, "AutoContrast", &[0.0]),
    (PresetNoteKind::Automatic, "AutoShadows", &[0.0]),
    (PresetNoteKind::Automatic, "AutoBrightness", &[0.0]),
    // The sliders before 2012 with what they stand at untouched.
    (PresetNoteKind::OldProcess, "Exposure", &[0.0]),
    (PresetNoteKind::OldProcess, "Contrast", &[0.0, 25.0]),
    (PresetNoteKind::OldProcess, "Brightness", &[0.0, 50.0]),
    (PresetNoteKind::OldProcess, "Shadows", &[0.0, 5.0]),
    (PresetNoteKind::OldProcess, "HighlightRecovery", &[0.0]),
    (PresetNoteKind::OldProcess, "FillLight", &[0.0]),
];

const STRUCTURES: &[(PresetNoteKind, &str)] = &[
    (PresetNoteKind::Masks, "MaskGroupBasedCorrections"),
    (PresetNoteKind::Masks, "GradientBasedCorrections"),
    (PresetNoteKind::Masks, "CircularGradientBasedCorrections"),
    (PresetNoteKind::Masks, "PaintBasedCorrections"),
    (PresetNoteKind::Masks, "RetouchAreas"),
    (PresetNoteKind::Masks, "RetouchInfo"),
    (PresetNoteKind::Masks, "RedEyeInfo"),
    (PresetNoteKind::LensBlur, "LensBlur"),
];

/// Says something about the file or about a setting that is off or listed already, and nothing on its own.
const NO_SETTING: &[&str] = &[
    "AlreadyApplied",
    "AutoGrayscaleMix",
    "AutoGrayscaleWeights",
    "AutoToneDigest",
    "AutoWhiteVersion",
    "CompatibleVersion",
    "ConvertToGrayscale",
    "CropConstrainToUnitSquare",
    "CropConstrainToWarp",
    "CurveRefineSaturation",
    "HasCrop",
    "HasSettings",
    "ProcessVersion",
    "ShowInPresets",
    "ShowInQuickActions",
    "ToneMapStrength",
    "Version",
    "orientation",
];
const NO_SETTINGS: &[&str] = &[
    "AsShot",
    "Camera",
    "Cluster",
    "Defringe",
    "Enable",
    "Grain",
    "HDR",
    "LensProfile",
    "Orientation",
    "OverrideLook",
    "PerspectiveUpright",
    "PostCropVignette",
    "Requires",
    "SDR",
    "Supports",
    "ToneCurveName",
    "Upright",
    "Vignette",
];

/// Parts of the program that a template may switch off, with the settings in them.
const SWITCHES: &[(&str, &[&str])] = &[
    ("EnableColorAdjustments", &["HueAdjustment", "SaturationAdjustment", "LuminanceAdjustment"]),
    ("EnableGrayscaleMix", &["GrayMixer"]),
    ("EnableSplitToning", &["SplitToning", "ColorGrade"]),
    ("EnableToneCurve", &["ToneCurve", "Parametric"]),
    ("EnableDetail", &["Sharp", "LuminanceSmoothing", "LuminanceNoiseReduction", "ColorNoiseReduction"]),
    ("EnableEffects", &["PostCropVignette", "Grain", "Dehaze"]),
    ("EnableVignettes", &["Vignette"]),
    ("EnableLensCorrections", &["Lens", "AutoLateralCA", "ChromaticAberration", "Defringe"]),
    ("EnableTransform", &["Perspective"]),
    ("EnableCalibration", &["Red", "Green", "Blue", "ShadowTint", "CameraProfile"]),
    ("EnableGradientBasedCorrections", &["GradientBasedCorrections"]),
    ("EnableCircularGradientBasedCorrections", &["CircularGradientBasedCorrections"]),
    ("EnablePaintBasedCorrections", &["PaintBasedCorrections"]),
    ("EnableMaskGroupBasedCorrections", &["MaskGroupBasedCorrections"]),
    ("EnableRetouch", &["Retouch"]),
    ("EnableRedEye", &["RedEye"]),
];

/// The most names of unknown settings that are listed.
const MAX_NAMED: usize = 12;

/// Collects what is left out, each kind once.
#[derive(Default)]
struct Notes(BTreeMap<PresetNoteKind, Option<String>>);

impl Notes {
    fn add(&mut self, kind: PresetNoteKind) {
        self.0.entry(kind).or_default();
    }

    fn list(self) -> Vec<PresetNote> {
        self.0.into_iter().map(|(kind, detail)| PresetNote { kind, detail }).collect()
    }
}

impl Settings {
    /// The settings as far as Elea can draw them, and notes on the rest.
    pub fn mapped(mut self) -> Result<(Adjustments, Vec<PresetNote>), Refusal> {
        if self.text("PresetType").is_some_and(|kind| kind == "Look") {
            return Err(PresetFailureReason::Profile.into());
        }
        self.switch_off();
        let mut notes = Notes::default();
        let grey = self.is_true("ConvertToGrayscale")
            || self.text("Treatment").is_some_and(|treatment| treatment.starts_with("Black"))
            || self.profile.as_ref().is_some_and(|profile| profile.grey);
        let mut adjustments = Adjustments {
            exposure: self.number("Exposure2012", MAX_EXPOSURE)?,
            contrast: self.amount("Contrast2012")?,
            highlights: self.amount("Highlights2012")?,
            shadows: self.amount("Shadows2012")?,
            whites: self.amount("Whites2012")?,
            blacks: self.amount("Blacks2012")?,
            temperature: self.amount("IncrementalTemperature")?,
            tint: self.amount("IncrementalTint")?,
            vibrance: self.amount("Vibrance")?,
            saturation: self.amount("Saturation")?,
            curves: self.curves(&mut notes)?,
            ranges: self.ranges(grey)?,
            grading: self.grading()?,
            texture: self.amount("Texture")?,
            clarity: self.amount("Clarity2012")?,
            dehaze: self.amount("Dehaze")?,
            sharpness: self.sharpness()?,
            noise: self.noise()?,
            color_noise: self.color_noise()?,
            vignette: self.vignette()?,
            grain: self.grain()?,
            // Camera Raw has no even light, and a look is not in the settings.
            ..Adjustments::default()
        };
        // Camera Raw changes the light a camera caught, too.
        adjustments.process = (adjustments.exposure != 0.0).then_some(PROCESS);
        if grey {
            (adjustments.vibrance, adjustments.saturation) = (0.0, -MAX_AMOUNT);
            if self.is_true("AutoGrayscaleMix") || self.is_true("AutoGrayscaleWeights") {
                notes.add(PresetNoteKind::Automatic);
            }
        }
        self.left_out(&mut notes);
        let notes = notes.list();
        if adjustments.is_neutral() {
            let reason =
                if notes.is_empty() { PresetFailureReason::NotAPreset } else { PresetFailureReason::NothingUsable };
            return Err(Refusal { reason, notes });
        }
        Ok((adjustments, notes))
    }

    fn switch_off(&mut self) {
        for (switch, prefixes) in SWITCHES {
            if self.values.get(*switch).is_some_and(|value| value.eq_ignore_ascii_case("false") || value == "0") {
                let stays = |name: &String| !prefixes.iter().any(|prefix| name.starts_with(prefix));
                self.values.retain(|name, _| stays(name));
                self.lists.retain(|name, _| stays(name));
                self.structures.retain(stays);
            }
        }
    }

    fn text(&self, name: &str) -> Option<&str> {
        self.values.get(name).map(String::as_str)
    }

    fn is_true(&self, name: &str) -> bool {
        self.text(name).is_some_and(|value| value.eq_ignore_ascii_case("true") || value == "1")
    }

    /// Takes a number from `-most` to `most`; 0 when it is not there.
    fn number(&mut self, name: &str, most: f64) -> Result<f64, Refusal> {
        let Some(text) = self.values.remove(name) else { return Ok(0.0) };
        parsed(&text)
            .filter(|number| (-most..=most).contains(number))
            .ok_or_else(|| PresetFailureReason::Damaged.into())
    }

    fn amount(&mut self, name: &str) -> Result<f64, Refusal> {
        self.number(name, MAX_AMOUNT)
    }

    /// Takes an amount from `least` on, which is `usual` when it is not there.
    fn part(&mut self, name: &str, usual: f64, least: f64) -> Result<f64, Refusal> {
        if !self.values.contains_key(name) {
            return Ok(usual);
        }
        let amount = self.amount(name)?;
        if amount < least { Err(PresetFailureReason::Damaged.into()) } else { Ok(amount) }
    }

    fn sharpness(&mut self) -> Result<Sharpness, Refusal> {
        let usual = Sharpness::default();
        let sharpness = Sharpness {
            amount: beyond(self.number("Sharpness", MAX_SHARPNESS)?, USUAL_SHARPNESS, MAX_SHARPNESS)?,
            radius: self.part("SharpenRadius", usual.radius, RADII[0])?,
            protection: self.part("SharpenEdgeMasking", usual.protection, 0.0)?,
        };
        if sharpness.radius > RADII[1] {
            return Err(PresetFailureReason::Damaged.into());
        }
        if sharpness.amount == 0.0 {
            self.forget(SHARPNESS_SHAPE);
            return Ok(usual);
        }
        Ok(sharpness)
    }

    fn noise(&mut self) -> Result<f64, Refusal> {
        let noise = self.part("LuminanceSmoothing", 0.0, 0.0)?;
        if noise == 0.0 {
            self.forget(NOISE_SHAPE);
        }
        Ok(noise)
    }

    fn color_noise(&mut self) -> Result<f64, Refusal> {
        let noise = beyond(self.amount("ColorNoiseReduction")?, USUAL_COLOR_NOISE, MAX_AMOUNT)?;
        if noise == 0.0 {
            self.forget(COLOR_NOISE_SHAPE);
        }
        Ok(noise)
    }

    fn forget(&mut self, names: &[&str]) {
        for name in names {
            self.values.remove(*name);
        }
    }

    /// One that does nothing has no shape.
    fn vignette(&mut self) -> Result<Vignette, Refusal> {
        let usual = Vignette::default();
        let vignette = Vignette {
            amount: self.part("PostCropVignetteAmount", usual.amount, -MAX_AMOUNT)?,
            midpoint: self.part("PostCropVignetteMidpoint", usual.midpoint, 0.0)?,
            feather: self.part("PostCropVignetteFeather", usual.feather, 0.0)?,
            roundness: self.part("PostCropVignetteRoundness", usual.roundness, -MAX_AMOUNT)?,
        };
        if vignette.amount == 0.0 {
            self.forget(&[VIGNETTE_HIGHLIGHTS]);
            return Ok(usual);
        }
        Ok(vignette)
    }

    /// None has no size either.
    fn grain(&mut self) -> Result<Grain, Refusal> {
        let usual = Grain::default();
        let grain = Grain {
            amount: self.part("GrainAmount", usual.amount, 0.0)?,
            size: self.part("GrainSize", usual.size, 0.0)?,
            roughness: self.part("GrainFrequency", usual.roughness, 0.0)?,
        };
        Ok(if grain.amount == 0.0 { usual } else { grain })
    }

    /// A black and white photo takes its brightness from the grey mix, and no other colour setting matters to it.
    fn ranges(&mut self, grey: bool) -> Result<ColorRanges, Refusal> {
        let mut ranges = ColorRanges::default();
        for (range, color) in ranges.all_mut().into_iter().zip(COLORS) {
            let own = ColorRange {
                hue: self.amount(&format!("HueAdjustment{color}"))?,
                saturation: self.amount(&format!("SaturationAdjustment{color}"))?,
                luminance: self.amount(&format!("LuminanceAdjustment{color}"))?,
            };
            let mixed = self.amount(&format!("GrayMixer{color}"))?;
            *range = if grey { ColorRange { luminance: mixed, ..ColorRange::default() } } else { own };
        }
        Ok(ranges)
    }

    fn grading(&mut self) -> Result<Grading, Refusal> {
        // Split toning, which came before the blending, reaches over the whole range.
        let blending = if self.values.contains_key("ColorGradeBlending") {
            self.amount("ColorGradeBlending")?.max(0.0)
        } else {
            MAX_AMOUNT
        };
        let grading = Grading {
            shadows: self.tone("SplitToningShadowHue", "SplitToningShadowSaturation", "ColorGradeShadowLum")?,
            midtones: self.tone("ColorGradeMidtoneHue", "ColorGradeMidtoneSat", "ColorGradeMidtoneLum")?,
            highlights: self.tone(
                "SplitToningHighlightHue",
                "SplitToningHighlightSaturation",
                "ColorGradeHighlightLum",
            )?,
            global: self.tone("ColorGradeGlobalHue", "ColorGradeGlobalSat", "ColorGradeGlobalLum")?,
            balance: self.amount("SplitToningBalance")?,
            blending,
        };
        let colored = grading.all().into_iter().any(|tone| *tone != Tone::default());
        Ok(if colored { grading } else { Grading::default() })
    }

    /// A tone that is not saturated has no hue.
    fn tone(&mut self, hue: &str, saturation: &str, luminance: &str) -> Result<Tone, Refusal> {
        let (hue, saturation) = (self.number(hue, 360.0)?, self.amount(saturation)?);
        if hue < 0.0 || saturation < 0.0 {
            return Err(PresetFailureReason::Damaged.into());
        }
        let luminance = self.amount(luminance)?;
        Ok(Tone { hue: if saturation == 0.0 { 0.0 } else { hue }, saturation, luminance })
    }

    fn curves(&mut self, notes: &mut Notes) -> Result<Curves, Refusal> {
        let mut curves = Curves {
            master: self.curve("ToneCurvePV2012")?,
            red: self.curve("ToneCurvePV2012Red")?,
            green: self.curve("ToneCurvePV2012Green")?,
            blue: self.curve("ToneCurvePV2012Blue")?,
        };
        let regions = [
            self.amount("ParametricShadows")?,
            self.amount("ParametricDarks")?,
            self.amount("ParametricLights")?,
            self.amount("ParametricHighlights")?,
        ];
        let mut splits = [0.25, 0.5, 0.75];
        for (split, name) in
            splits.iter_mut().zip(["ParametricShadowSplit", "ParametricMidtoneSplit", "ParametricHighlightSplit"])
        {
            if self.values.contains_key(name) {
                *split = self.amount(name)? / MAX_AMOUNT;
            }
        }
        if splits[0] < 0.01 || splits[2] > 0.99 || splits.windows(2).any(|pair| pair[1] - pair[0] < 0.01) {
            return Err(PresetFailureReason::Damaged.into());
        }
        if regions.iter().any(|amount| *amount != 0.0) {
            notes.add(PresetNoteKind::ParametricCurve);
            let points = Spline::through(&curves.master);
            curves.master = sampled(17, |x| {
                let x = parametric(x, regions, splits);
                points.as_ref().map_or(x, |points| points.at(x))
            });
        }
        Ok(curves)
    }

    /// The points of a curve; none when it is a straight line.
    fn curve(&mut self, name: &str) -> Result<Vec<CurvePoint>, Refusal> {
        let damaged = || Refusal::from(PresetFailureReason::Damaged);
        let Some(list) = self.lists.remove(name) else { return Ok(Vec::new()) };
        let numbers: Vec<f64> = list
            .iter()
            .flat_map(|item| item.split(','))
            .map(|number| parsed(number).filter(|number| (0.0..=CURVE_END).contains(number)))
            .collect::<Option<_>>()
            .ok_or_else(damaged)?;
        let (pairs, []) = numbers.as_chunks::<2>() else { return Err(damaged()) };
        let points: Vec<CurvePoint> = pairs.iter().map(|[x, y]| CurvePoint::new(*x, *y)).collect();
        if points.len() < 2 || points.windows(2).any(|pair| pair[1].x - pair[0].x < 1.0) {
            return Err(damaged());
        }
        if points == CurvePoint::STRAIGHT {
            return Ok(Vec::new());
        }
        match Spline::through(&points) {
            Some(spline) if points.len() > MAX_CURVE_POINTS => Ok(sampled(MAX_CURVE_POINTS, |x| spline.at(x))),
            _ => Ok(points),
        }
    }

    /// Notes everything that is set and was not taken.
    fn left_out(&mut self, notes: &mut Notes) {
        for (kind, name, nothing) in LEFT_OUT {
            let Some(value) = self.values.remove(*name) else { continue };
            // A file for several process versions says the same twice.
            let twice = *kind == PresetNoteKind::OldProcess && self.values.contains_key("ToneCurveName2012");
            if does_something(&value, nothing) && !twice {
                notes.add(*kind);
            }
        }
        for (kind, name) in STRUCTURES {
            if self.structures.remove(*name) {
                notes.add(*kind);
            }
        }
        for name in ["PointColors", "ColorVariance"] {
            // A place that no colour was picked for is filled with -1.
            let used = |list: Vec<String>| {
                list.iter().flat_map(|item| item.split(',')).any(|number| parsed(number) != Some(-1.0))
            };
            if self.lists.remove(name).is_some_and(used) {
                notes.add(PresetNoteKind::PointColor);
            }
        }
        let fixed = ["Temperature", "Tint"].map(|name| self.values.remove(name).is_some()).contains(&true);
        let chosen = self.text("WhiteBalance").is_some_and(|name| !matches!(name, "" | "As Shot" | "Custom"));
        if fixed || chosen {
            notes.add(PresetNoteKind::WhiteBalance);
        }
        self.profile_note(notes);
        let is_setting =
            |name: &str| !NO_SETTING.contains(&name) && !NO_SETTINGS.iter().any(|prefix| name.starts_with(prefix));
        let untouched = |name: &str| [USUAL.iter().find(|(usual, _)| *usual == name).map_or(0.0, |(_, value)| *value)];
        let values =
            self.values.iter().filter(|(name, value)| does_something(value, &untouched(name))).map(|(name, _)| name);
        let lists = self.lists.keys().filter(|name| !name.starts_with("ToneCurve"));
        let unknown: Vec<String> = values
            .chain(lists)
            .chain(&self.structures)
            .filter(|name| is_setting(name))
            .take(MAX_NAMED)
            .map(|name| name.chars().take(40).collect())
            .collect();
        if !unknown.is_empty() {
            notes.0.insert(PresetNoteKind::Other, Some(unknown.join(", ")));
        }
    }

    fn profile_note(&self, notes: &mut Notes) {
        let camera = self.text("CameraProfile").map(str::to_owned);
        let Profile { name, table, .. } =
            self.profile.as_ref().unwrap_or(&Profile { name: None, grey: false, table: false });
        let names = name.iter().chain(&camera).find(|name| !PLAIN_PROFILES.contains(&name.as_str()));
        let kind = if *table { PresetNoteKind::LookTable } else { PresetNoteKind::Profile };
        if *table || names.is_some() {
            notes.0.insert(kind, names.and_then(|name| super::title(name)));
        }
    }
}

/// How far an amount goes beyond the `usual` one, in whole steps of 0 to 100, which stands for the `most`.
fn beyond(amount: f64, usual: f64, most: f64) -> Result<f64, Refusal> {
    if amount < 0.0 {
        return Err(PresetFailureReason::Damaged.into());
    }
    Ok(((amount - usual).max(0.0) / (most - usual) * MAX_AMOUNT).round())
}

/// A finite number.
fn parsed(text: &str) -> Option<f64> {
    let text = text.trim();
    // Rust also reads `inf` and `nan`.
    let plain = text.bytes().all(|byte| matches!(byte, b'0'..=b'9' | b'+' | b'-' | b'.' | b'e' | b'E'));
    text.parse().ok().filter(|number: &f64| plain && number.is_finite())
}

/// Whether a value is neither off nor one of those that do nothing. Text says what something is, not how much.
fn does_something(value: &str, nothing: &[f64]) -> bool {
    match parsed(value) {
        Some(number) => !nothing.contains(&number),
        None => value.eq_ignore_ascii_case("true"),
    }
}

/// `count` points of a curve, evenly from black to white.
#[expect(clippy::cast_precision_loss, reason = "a few points")]
fn sampled(count: usize, at: impl Fn(f64) -> f64) -> Vec<CurvePoint> {
    let hundredths = |value: f64| (value * 100.0).round() / 100.0;
    (0..count)
        .map(|index| {
            let x = index as f64 / (count - 1) as f64;
            CurvePoint::new(hundredths(x * CURVE_END), hundredths(at(x) * CURVE_END))
        })
        .collect()
}

/// The parametric curve: each region lifts or lowers its middle and fades out at the middles of its neighbours. How far
/// is nowhere published; this is as far as the curve can go and still rise everywhere.
fn parametric(x: f64, regions: [f64; 4], [shadows, midtones, highlights]: [f64; 3]) -> f64 {
    let borders = [0.0, shadows, midtones, highlights, 1.0];
    let middles: Vec<f64> = borders.windows(2).map(|pair| f64::midpoint(pair[0], pair[1])).collect();
    let mut result = x;
    for (index, amount) in regions.into_iter().enumerate() {
        let before = if index == 0 { 0.0 } else { middles[index - 1] };
        let after = middles.get(index + 1).copied().unwrap_or(1.0);
        let middle = middles[index];
        let away = if x < middle { (middle - x) / (middle - before) } else { (x - middle) / (after - middle) };
        let share = if away >= 1.0 { 0.0 } else { f64::midpoint((away * std::f64::consts::PI).cos(), 1.0) };
        result += amount / MAX_AMOUNT * 0.3 * (middle - before).min(after - middle) * share;
    }
    result.clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn settings(values: &[(&str, &str)]) -> Settings {
        let values = values.iter().map(|(name, value)| ((*name).to_owned(), (*value).to_owned())).collect();
        Settings { values, ..Settings::default() }
    }

    fn with_curve(name: &str, points: &[&str]) -> Settings {
        let mut settings = settings(&[]);
        settings.lists.insert(name.to_owned(), points.iter().map(|point| (*point).to_owned()).collect());
        settings
    }

    fn json_of(settings: Settings) -> (serde_json::Value, Vec<PresetNote>) {
        let (adjustments, notes) = settings.mapped().expect("a preset");
        assert!(adjustments.is_valid(), "{adjustments:?}");
        (serde_json::to_value(adjustments).expect("JSON"), notes)
    }

    fn kinds(notes: &[PresetNote]) -> Vec<PresetNoteKind> {
        notes.iter().map(|note| note.kind).collect()
    }

    fn reason(settings: Settings) -> PresetFailureReason {
        settings.mapped().expect_err("no preset").reason
    }

    #[test]
    fn sliders_are_taken_over() {
        let (adjustments, notes) = json_of(settings(&[
            ("ProcessVersion", "11.0"),
            ("Exposure2012", "+0.35"),
            ("Contrast2012", "-12"),
            ("Highlights2012", "-100"),
            ("Shadows2012", "+40"),
            ("Whites2012", "0"),
            ("Blacks2012", "-5"),
            ("IncrementalTemperature", "+8"),
            ("IncrementalTint", "-3"),
            ("Vibrance", "+20"),
            ("Saturation", "-10"),
            ("HueAdjustmentOrange", "-15"),
            ("SaturationAdjustmentGreen", "-60"),
            ("LuminanceAdjustmentMagenta", "+5"),
            ("Texture", "+25"),
            ("Clarity2012", "-30"),
            ("Dehaze", "+12"),
            ("Sharpness", "40"),
            ("ColorNoiseReduction", "25"),
            ("SharpenRadius", "+1.0"),
            ("SharpenEdgeMasking", "0"),
            ("LuminanceSmoothing", "0"),
            ("ColorNoiseReductionDetail", "50"),
            ("PerspectiveScale", "100"),
            ("GrayMixerRed", "-8"),
            ("CameraProfile", "Adobe Standard"),
            ("WhiteBalance", "As Shot"),
            ("LensProfileSetup", "LensDefaults"),
        ]));
        assert_eq!(
            adjustments,
            json!({
                "exposure": 0.35, "process": 2, "contrast": -12.0, "highlights": -100.0, "shadows": 40.0, "blacks": -5.0,
                "temperature": 8.0, "tint": -3.0, "vibrance": 20.0, "saturation": -10.0,
                "texture": 25.0, "clarity": -30.0, "dehaze": 12.0,
                "ranges": {
                    "orange": { "hue": -15.0 }, "green": { "saturation": -60.0 }, "magenta": { "luminance": 5.0 },
                },
            })
        );
        assert_eq!(notes, []);
    }

    #[test]
    fn a_vignette_is_that_of_the_cropped_photo_with_its_shape() {
        let vignette = [
            ("PostCropVignetteAmount", "-25"),
            ("PostCropVignetteMidpoint", "40"),
            ("PostCropVignetteFeather", "100"),
            ("PostCropVignetteRoundness", "-30"),
            ("PostCropVignetteStyle", "1"),
            ("PostCropVignetteHighlightContrast", "0"),
        ];
        let shaped = json!({ "amount": -25.0, "midpoint": 40.0, "feather": 100.0, "roundness": -30.0 });
        assert_eq!(json_of(settings(&vignette)), (json!({ "vignette": shaped }), vec![]));
        assert_eq!(json_of(settings(&vignette[..1])).0, json!({ "vignette": { "amount": -25.0 } }));
        let spared = [&vignette[..1], &[("PostCropVignetteHighlightContrast", "30")]].concat();
        assert_eq!(kinds(&json_of(settings(&spared)).1), [PresetNoteKind::Vignette]);
        let nothing = [("Contrast2012", "10"), ("PostCropVignetteAmount", "0"), vignette[1], spared[1]];
        assert_eq!(json_of(settings(&nothing)), (json!({ "contrast": 10.0 }), vec![]));
        let lens = [("Contrast2012", "10"), ("VignetteAmount", "+20"), ("VignetteMidpoint", "50")];
        let (adjustments, notes) = json_of(settings(&lens));
        assert_eq!((adjustments, kinds(&notes)), (json!({ "contrast": 10.0 }), vec![PresetNoteKind::Vignette]));
    }

    #[test]
    fn grain_has_its_size_and_roughness() {
        let grain = [("GrainAmount", "30"), ("GrainSize", "60"), ("GrainFrequency", "10"), ("GrainSeed", "4711")];
        let whole = json!({ "grain": { "amount": 30.0, "size": 60.0, "roughness": 10.0 } });
        assert_eq!(json_of(settings(&grain)), (whole, vec![]));
        assert_eq!(json_of(settings(&grain[..1])), (json!({ "grain": { "amount": 30.0 } }), vec![]));
        let nothing = [("Contrast2012", "10"), ("GrainAmount", "0"), grain[1], grain[2]];
        assert_eq!(json_of(settings(&nothing)), (json!({ "contrast": 10.0 }), vec![]));
    }

    #[test]
    fn sharpness_and_noise_are_what_goes_beyond_that_of_raw_data() {
        let whole = [
            ("Sharpness", "95"),
            ("SharpenRadius", "+1.4"),
            ("SharpenDetail", "25"),
            ("SharpenEdgeMasking", "60"),
            ("LuminanceSmoothing", "20"),
            ("LuminanceNoiseReductionDetail", "50"),
            ("LuminanceNoiseReductionContrast", "0"),
            ("ColorNoiseReduction", "40"),
            ("ColorNoiseReductionDetail", "50"),
            ("ColorNoiseReductionSmoothness", "50"),
        ];
        let sharpness = json!({ "amount": 50.0, "radius": 1.4, "protection": 60.0 });
        assert_eq!(
            json_of(settings(&whole)),
            (json!({ "sharpness": sharpness, "noise": 20.0, "colorNoise": 20.0 }), vec![])
        );
        assert_eq!(json_of(settings(&[("Sharpness", "150")])).0, json!({ "sharpness": { "amount": 100.0 } }));
        assert_eq!(json_of(settings(&[("ColorNoiseReduction", "100")])).0, json!({ "colorNoise": 100.0 }));
        // As much as raw data gets, or less, is nothing, whatever its shape.
        for (sharpness, color) in [("40", "25"), ("25", "10"), ("0", "0")] {
            let usual = [
                ("Contrast2012", "10"),
                ("Sharpness", sharpness),
                ("SharpenRadius", "2"),
                ("SharpenDetail", "80"),
                ("SharpenEdgeMasking", "60"),
                ("LuminanceNoiseReductionContrast", "40"),
                ("ColorNoiseReduction", color),
                ("ColorNoiseReductionSmoothness", "90"),
            ];
            assert_eq!(json_of(settings(&usual)), (json!({ "contrast": 10.0 }), vec![]), "{sharpness} {color}");
        }
    }

    #[test]
    fn the_finer_settings_of_sharpness_and_noise_are_named() {
        for (amount, finer) in [
            (("Sharpness", "90"), ("SharpenDetail", "0")),
            (("LuminanceSmoothing", "20"), ("LuminanceNoiseReductionDetail", "10")),
            (("LuminanceSmoothing", "20"), ("LuminanceNoiseReductionContrast", "10")),
            (("ColorNoiseReduction", "80"), ("ColorNoiseReductionDetail", "0")),
            (("ColorNoiseReduction", "80"), ("ColorNoiseReductionSmoothness", "0")),
        ] {
            let note = PresetNote { kind: PresetNoteKind::Other, detail: Some(finer.0.into()) };
            assert_eq!(json_of(settings(&[amount, finer])).1, [note], "{finer:?}");
        }
    }

    #[test]
    fn split_toning_reaches_further_than_grading() {
        let split = [
            ("SplitToningShadowHue", "220"),
            ("SplitToningShadowSaturation", "12"),
            ("SplitToningHighlightHue", "45"),
            ("SplitToningHighlightSaturation", "0"),
            ("SplitToningBalance", "-20"),
        ];
        let shadows = json!({ "hue": 220.0, "saturation": 12.0 });
        assert_eq!(
            json_of(settings(&split)).0,
            json!({ "grading": { "shadows": shadows, "balance": -20.0, "blending": 100.0 } }),
            "a hue without saturation is none"
        );
        let graded = [
            split.as_slice(),
            &[("ColorGradeBlending", "50"), ("ColorGradeMidtoneLum", "+10"), ("ColorGradeGlobalSat", "0")],
        ]
        .concat();
        assert_eq!(
            json_of(settings(&graded)).0,
            json!({ "grading": { "shadows": shadows, "midtones": { "luminance": 10.0 }, "balance": -20.0 } })
        );
    }

    #[test]
    fn black_and_white_comes_from_the_grey_mix() {
        let mut values = settings(&[
            ("ConvertToGrayscale", "True"),
            ("GrayMixerRed", "+30"),
            ("GrayMixerBlue", "-40"),
            ("Vibrance", "50"),
            ("HueAdjustmentRed", "20"),
            ("SaturationAdjustmentRed", "20"),
        ]);
        let grey = json!({
            "saturation": -100.0, "ranges": { "red": { "luminance": 30.0 }, "blue": { "luminance": -40.0 } },
        });
        assert_eq!(json_of(values).0, grey);
        values = settings(&[("AutoGrayscaleMix", "true"), ("Treatment", "Black & White")]);
        let (adjustments, notes) = json_of(values);
        assert_eq!((adjustments, kinds(&notes)), (json!({ "saturation": -100.0 }), vec![PresetNoteKind::Automatic]));
        let profile = Profile { name: Some("B&W 01".into()), grey: true, table: true };
        let (adjustments, notes) = json_of(Settings { profile: Some(profile), ..Settings::default() });
        assert_eq!(adjustments, json!({ "saturation": -100.0 }));
        assert_eq!(notes, [PresetNote { kind: PresetNoteKind::LookTable, detail: Some("B&W 01".into()) }]);
    }

    #[test]
    fn curves_keep_their_points() {
        let points = ["0, 20", "64, 60", "255, 240"];
        let (adjustments, notes) = json_of(with_curve("ToneCurvePV2012Red", &points));
        let red = json!([{ "x": 0.0, "y": 20.0 }, { "x": 64.0, "y": 60.0 }, { "x": 255.0, "y": 240.0 }]);
        assert_eq!((adjustments, notes), (json!({ "curves": { "red": red } }), vec![]));
        // Templates list the numbers one by one.
        let flat = ["0", "20", "64", "60", "255", "240"];
        assert_eq!(json_of(with_curve("ToneCurvePV2012Red", &flat)).0, json!({ "curves": { "red": red } }));
        assert_eq!(reason(with_curve("ToneCurvePV2012", &["0, 0", "255, 255"])), PresetFailureReason::NotAPreset);
        let many: Vec<String> = (0..=255).map(|x| format!("{x}, {}", x * x / 255)).collect();
        let many: Vec<&str> = many.iter().map(String::as_str).collect();
        let (adjustments, _) = with_curve("ToneCurvePV2012", &many).mapped().expect("a preset");
        let master = adjustments.curves.master;
        assert_eq!(master.len(), MAX_CURVE_POINTS);
        assert!(master.iter().all(|point| (point.x * point.x / 255.0 - point.y).abs() < 1.1), "{master:?}");
        for bad in [
            &["0, 0"][..],
            &["0, 0", "0, 5"],
            &["9, 0", "5, 5"],
            &["0, 0", "255"],
            &["0, 0", "256, 0"],
            &["0, 0", "x, 0"],
            &["0, 0", "255, nan"],
        ] {
            assert_eq!(reason(with_curve("ToneCurvePV2012", bad)), PresetFailureReason::Damaged, "{bad:?}");
        }
    }

    #[test]
    fn the_parametric_curve_is_drawn_close_to_it_and_said_to_be() {
        for ends in [[100.0, -100.0, 100.0, -100.0], [-100.0, 100.0, -100.0, 100.0], [100.0; 4], [-100.0; 4]] {
            for splits in [[0.25, 0.5, 0.75], [0.1, 0.2, 0.3], [0.7, 0.8, 0.9]] {
                let ys: Vec<f64> = (0..=1000).map(|x| parametric(f64::from(x) / 1000.0, ends, splits)).collect();
                assert!(ys.windows(2).all(|pair| pair[1] >= pair[0]), "{ends:?} {splits:?}");
                assert_eq!((ys[0], ys[1000]), (0.0, 1.0));
            }
        }
        let mut lights = with_curve("ToneCurvePV2012", &["0, 0", "128, 100", "255, 255"]);
        lights.values.insert("ParametricLights".into(), "50".into());
        lights.values.insert("ParametricHighlightSplit".into(), "80".into());
        let (adjustments, notes) = lights.mapped().expect("a preset");
        assert_eq!(kinds(&notes), [PresetNoteKind::ParametricCurve]);
        let at = |x: f64| Spline::through(&adjustments.curves.master).expect("a curve").at(x);
        let point = Spline::through(&[(0.0, 0.0), (128.0, 100.0), (255.0, 255.0)].map(|(x, y)| CurvePoint::new(x, y)));
        let point = point.expect("a curve");
        assert!(at(0.65) > point.at(0.65) + 0.02 && (at(0.2) - point.at(0.2)).abs() < 0.005);
        let crossed = settings(&[("ParametricShadowSplit", "60"), ("Vibrance", "5")]);
        assert_eq!(reason(crossed), PresetFailureReason::Damaged);
    }

    #[test]
    fn what_cannot_be_drawn_is_named_once_each() {
        let mut full = settings(&[
            ("Vibrance", "1"),
            ("Clarity", "+20"),
            ("Sharpness", "80"),
            ("SharpenDetail", "80"),
            ("LuminanceSmoothing", "20"),
            ("LuminanceNoiseReductionDetail", "20"),
            ("VignetteAmount", "-12"),
            ("LensProfileEnable", "1"),
            ("PerspectiveUpright", "1"),
            ("CropAngle", "1.5"),
            ("RedHue", "+4"),
            ("BlueSaturation", "+4"),
            ("AutoTone", "True"),
            ("HDREditMode", "1"),
            ("Temperature", "5200"),
            ("CameraProfile", "Camera Vivid"),
            ("NewSlider", "7"),
            ("NewSwitch", "True"),
            ("NewOff", "0"),
            ("NewText", "words"),
        ]);
        full.structures.extend(["MaskGroupBasedCorrections", "LensBlur"].map(str::to_owned));
        full.lists.insert("PointColors".into(), vec!["0.5, 0.2, -1.000000".into()]);
        let (_, notes) = full.mapped().expect("a preset");
        assert_eq!(
            kinds(&notes),
            [
                PresetNoteKind::Profile,
                PresetNoteKind::WhiteBalance,
                PresetNoteKind::Automatic,
                PresetNoteKind::Masks,
                PresetNoteKind::PointColor,
                PresetNoteKind::Calibration,
                PresetNoteKind::Clarity,
                PresetNoteKind::Vignette,
                PresetNoteKind::LensCorrection,
                PresetNoteKind::LensBlur,
                PresetNoteKind::Transform,
                PresetNoteKind::Crop,
                PresetNoteKind::Hdr,
                PresetNoteKind::Other,
            ]
        );
        assert_eq!(notes[0].detail.as_deref(), Some("Camera Vivid"));
        assert_eq!(
            notes[13].detail.as_deref(),
            Some("LuminanceNoiseReductionDetail, NewSlider, NewSwitch, SharpenDetail")
        );
    }

    #[test]
    fn the_old_process_means_something_else() {
        let (_, notes) = json_of(settings(&[("Vibrance", "5"), ("FillLight", "20"), ("Shadows", "5")]));
        assert_eq!(kinds(&notes), [PresetNoteKind::OldProcess]);
        let both = settings(&[("Exposure2012", "1"), ("Exposure", "0.8"), ("ToneCurveName2012", "Linear")]);
        assert_eq!(json_of(both), (json!({ "exposure": 1.0, "process": 2 }), vec![]));
    }

    #[test]
    fn what_a_template_switches_off_is_not_there() {
        let mut off = settings(&[
            ("EnableColorAdjustments", "false"),
            ("HueAdjustmentRed", "50"),
            ("EnableCalibration", "false"),
            ("RedHue", "50"),
            ("EnableEffects", "false"),
            ("Dehaze", "20"),
            ("PostCropVignetteAmount", "-20"),
            ("GrainAmount", "20"),
            ("EnableDetail", "false"),
            ("Sharpness", "90"),
            ("SharpenDetail", "90"),
            ("LuminanceSmoothing", "20"),
            ("LuminanceNoiseReductionContrast", "20"),
            ("EnableTransform", "true"),
            ("PerspectiveRotate", "2"),
            ("Contrast2012", "10"),
            ("EnablePaintBasedCorrections", "0"),
        ]);
        off.structures.insert("PaintBasedCorrections".into());
        let (adjustments, notes) = json_of(off);
        assert_eq!((adjustments, kinds(&notes)), (json!({ "contrast": 10.0 }), vec![PresetNoteKind::Transform]));
    }

    #[test]
    fn presets_that_do_nothing_or_too_much_are_refused() {
        assert_eq!(reason(settings(&[])), PresetFailureReason::NotAPreset);
        assert_eq!(reason(settings(&[("Sharpness", "40")])), PresetFailureReason::NotAPreset);
        let turned = settings(&[("PerspectiveRotate", "2")]).mapped().expect_err("nothing usable");
        assert_eq!(
            (turned.reason, kinds(&turned.notes)),
            (PresetFailureReason::NothingUsable, vec![PresetNoteKind::Transform])
        );
        assert_eq!(reason(settings(&[("PresetType", "Look"), ("Vibrance", "5")])), PresetFailureReason::Profile);
        for (name, value) in [
            ("Exposure2012", "5.01"),
            ("Exposure2012", "NaN"),
            ("Exposure2012", "inf"),
            ("Contrast2012", "1e300"),
            ("Contrast2012", ""),
            ("Contrast2012", "ten"),
            ("HueAdjustmentRed", "-101"),
            ("SplitToningShadowHue", "-1"),
            ("ColorGradeMidtoneSat", "-1"),
            ("Dehaze", "101"),
            ("PostCropVignetteAmount", "-101"),
            ("PostCropVignetteMidpoint", "-1"),
            ("PostCropVignetteFeather", "nan"),
            ("GrainAmount", "-1"),
            ("GrainSize", "101"),
            ("GrainFrequency", "-1"),
            ("Sharpness", "-1"),
            ("Sharpness", "151"),
            ("SharpenRadius", "0.4"),
            ("SharpenRadius", "3.1"),
            ("SharpenEdgeMasking", "101"),
            ("LuminanceSmoothing", "-1"),
            ("ColorNoiseReduction", "-1"),
            ("ColorNoiseReduction", "101"),
        ] {
            assert_eq!(reason(settings(&[(name, value)])), PresetFailureReason::Damaged, "{name} {value}");
        }
    }
}
