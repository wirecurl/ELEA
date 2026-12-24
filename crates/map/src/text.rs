//! Sets names in Fira Sans, the typeface of the apps.

use rustybuzz::ttf_parser::{GlyphId, OutlineBuilder, Tag};
use rustybuzz::{Face, Feature, UnicodeBuffer};
use tiny_skia::{PathBuilder, Transform};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Font {
    Regular,
    Medium,
    SemiBold,
    Italic,
}

pub struct Fonts {
    regular: Face<'static>,
    medium: Face<'static>,
    semi_bold: Face<'static>,
    italic: Face<'static>,
}

/// A line of text that starts at 0 on its baseline.
#[derive(Debug, Clone, PartialEq)]
pub struct Run {
    pub glyphs: Vec<Glyph>,
    pub width: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Glyph {
    id: GlyphId,
    pub x: f64,
    y: f64,
    pub advance: f64,
}

/// How a text is set.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Setting {
    pub font: Font,
    /// In pixels, as is `spacing`, what is added after each letter.
    pub size: f64,
    pub spacing: f64,
}

impl std::fmt::Debug for Fonts {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Fonts").finish_non_exhaustive()
    }
}

impl Fonts {
    pub fn new() -> Self {
        macro_rules! face {
            ($name:literal) => {
                Face::from_slice(include_bytes!(concat!("../../../apps/linux/fonts/FiraSans-", $name, ".ttf")), 0)
                    // Part of the binary, so every test would fail.
                    .unwrap_or_else(|| panic!("Fira Sans {} is not a font", $name))
            };
        }
        Self {
            regular: face!("Regular"),
            medium: face!("Medium"),
            semi_bold: face!("SemiBold"),
            italic: face!("Italic"),
        }
    }

    fn face(&self, font: Font) -> &Face<'static> {
        match font {
            Font::Regular => &self.regular,
            Font::Medium => &self.medium,
            Font::SemiBold => &self.semi_bold,
            Font::Italic => &self.italic,
        }
    }

    /// The text in one line, or nothing when the font lacks one of its letters.
    pub fn set(&self, text: &str, setting: Setting) -> Option<Run> {
        let face = self.face(setting.font);
        let mut buffer = UnicodeBuffer::new();
        buffer.push_str(text);
        // Letters that are spaced out do not join.
        let ligatures = Feature::new(Tag::from_bytes(b"liga"), u32::from(setting.spacing == 0.0), ..);
        let shaped = rustybuzz::shape(face, &[ligatures], buffer);
        let scale = setting.size / f64::from(face.units_per_em());
        let mut at = 0.0;
        let mut glyphs = Vec::with_capacity(shaped.len());
        for (info, position) in shaped.glyph_infos().iter().zip(shaped.glyph_positions()) {
            let id = u16::try_from(info.glyph_id).ok().filter(|&id| id != 0).map(GlyphId)?;
            let advance = f64::from(position.x_advance) * scale;
            glyphs.push(Glyph {
                id,
                x: at + f64::from(position.x_offset) * scale,
                y: f64::from(position.y_offset) * scale,
                advance,
            });
            at += advance;
            // An accent takes no room of its own.
            if position.x_advance != 0 {
                at += setting.spacing;
            }
        }
        (!glyphs.is_empty()).then_some(Run { glyphs, width: at - setting.spacing })
    }

    /// Adds the outline of `glyph` to `path`, its origin moved by `place`.
    pub fn outline(&self, glyph: &Glyph, setting: Setting, place: Transform, path: &mut PathBuilder) {
        struct Outline<'a> {
            path: &'a mut PathBuilder,
            place: Transform,
        }

        impl Outline<'_> {
            fn at(&self, x: f32, y: f32) -> tiny_skia::Point {
                let mut point = tiny_skia::Point::from_xy(x, y);
                self.place.map_point(&mut point);
                point
            }
        }

        impl OutlineBuilder for Outline<'_> {
            fn move_to(&mut self, x: f32, y: f32) {
                let to = self.at(x, y);
                self.path.move_to(to.x, to.y);
            }

            fn line_to(&mut self, x: f32, y: f32) {
                let to = self.at(x, y);
                self.path.line_to(to.x, to.y);
            }

            fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
                let (one, to) = (self.at(x1, y1), self.at(x, y));
                self.path.quad_to(one.x, one.y, to.x, to.y);
            }

            fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
                let (one, two, to) = (self.at(x1, y1), self.at(x2, y2), self.at(x, y));
                self.path.cubic_to(one.x, one.y, two.x, two.y, to.x, to.y);
            }

            fn close(&mut self) {
                self.path.close();
            }
        }

        let face = self.face(setting.font);
        let scale = crate::to_f32(setting.size / f64::from(face.units_per_em()));
        // The font counts upwards.
        let place = place.pre_translate(0.0, -crate::to_f32(glyph.y)).pre_scale(scale, -scale);
        face.outline_glyph(glyph.id, &mut Outline { path, place });
    }
}
