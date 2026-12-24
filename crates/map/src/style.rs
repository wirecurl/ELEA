//! What the map looks like. Zoom levels here are those of the vector tiles, one less than those of the pictures, whose
//! tiles are half as long.

use tiny_skia::ColorU8 as Color;

use crate::text::Font;

/// The two looks of the map, for light and for dark interfaces.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Look {
    Light,
    Dark,
}

#[derive(Debug)]
pub struct Palette {
    pub land: Color,
    pub residential: Color,
    pub wood: Color,
    pub park: Color,
    pub ice: Color,
    pub water: Color,
    pub building: Color,
    pub building_edge: Color,
    /// The fill of the roads that lead through, their edges and those that only lead to a house.
    pub road: Color,
    pub road_edge: Color,
    pub street: Color,
    pub pedestrian: Color,
    pub path: Color,
    pub tunnel: Color,
    pub rail: Color,
    /// Roads seen from so far that they are single lines.
    pub far_road: Color,
    pub country: Color,
    pub region: Color,
    pub halo: Color,
    pub strong_text: Color,
    pub soft_text: Color,
    pub water_text: Color,
}

impl Look {
    pub(crate) fn palette(self) -> &'static Palette {
        match self {
            Self::Light => &LIGHT,
            Self::Dark => &DARK,
        }
    }
}

const fn rgb(r: u8, g: u8, b: u8) -> Color {
    Color::from_rgba(r, g, b, u8::MAX)
}

/// The colour with this share of its strength.
pub fn fade(color: Color, share: f32) -> Color {
    let alpha = crate::to_u8(share * 255.0);
    Color::from_rgba(color.red(), color.green(), color.blue(), alpha)
}

static LIGHT: Palette = Palette {
    land: rgb(0xf3, 0xf3, 0xf1),
    residential: rgb(0xef, 0xef, 0xec),
    wood: rgb(0xe2, 0xe6, 0xe1),
    park: rgb(0xe4, 0xe8, 0xe2),
    ice: rgb(0xfa, 0xfb, 0xfb),
    water: rgb(0xc3, 0xcb, 0xcf),
    building: rgb(0xe8, 0xe8, 0xe5),
    building_edge: rgb(0xde, 0xde, 0xdb),
    road: rgb(0xff, 0xff, 0xff),
    road_edge: rgb(0xd7, 0xd8, 0xd7),
    street: rgb(0xde, 0xdf, 0xdd),
    pedestrian: rgb(0xf6, 0xf6, 0xf4),
    path: rgb(0xe2, 0xe3, 0xe1),
    tunnel: rgb(0xee, 0xee, 0xec),
    rail: rgb(0xd9, 0xda, 0xd9),
    far_road: rgb(0xdc, 0xdd, 0xdc),
    country: rgb(0xaa, 0xac, 0xad),
    region: rgb(0xcf, 0xd0, 0xd0),
    halo: rgb(0xfb, 0xfb, 0xfa),
    strong_text: rgb(0x26, 0x28, 0x2a),
    soft_text: rgb(0x6a, 0x6d, 0x70),
    water_text: rgb(0x68, 0x7a, 0x84),
};

static DARK: Palette = Palette {
    land: rgb(0x2c, 0x2e, 0x30),
    residential: rgb(0x31, 0x33, 0x35),
    wood: rgb(0x2e, 0x32, 0x30),
    park: rgb(0x2f, 0x34, 0x32),
    ice: rgb(0x37, 0x39, 0x3b),
    water: rgb(0x1b, 0x21, 0x25),
    building: rgb(0x34, 0x36, 0x38),
    building_edge: rgb(0x3b, 0x3d, 0x3f),
    road: rgb(0x4a, 0x4d, 0x50),
    road_edge: rgb(0x23, 0x25, 0x27),
    street: rgb(0x39, 0x3b, 0x3e),
    pedestrian: rgb(0x3f, 0x42, 0x45),
    path: rgb(0x38, 0x3a, 0x3d),
    tunnel: rgb(0x37, 0x39, 0x3c),
    rail: rgb(0x3e, 0x40, 0x43),
    far_road: rgb(0x3d, 0x3f, 0x42),
    country: rgb(0x73, 0x76, 0x79),
    region: rgb(0x46, 0x49, 0x4c),
    halo: rgb(0x23, 0x25, 0x27),
    strong_text: rgb(0xdf, 0xe1, 0xe3),
    soft_text: rgb(0xa0, 0xa4, 0xa8),
    water_text: rgb(0x87, 0x99, 0xa3),
};

/// A size that follows the zoom level between stops, each step `base` times the one before.
pub fn grown(base: f32, stops: &[(f32, f32)], zoom: f32) -> f32 {
    let (Some(first), Some(last)) = (stops.first(), stops.last()) else { return 0.0 };
    if zoom <= first.0 {
        return first.1;
    }
    for pair in stops.windows(2) {
        let [(from, start), (to, end)] = *pair else { continue };
        if zoom <= to {
            let way = if (base - 1.0).abs() < f32::EPSILON {
                (zoom - from) / (to - from)
            } else {
                (base.powf(zoom - from) - 1.0) / (base.powf(to - from) - 1.0)
            };
            return start + (end - start) * way;
        }
    }
    last.1
}

/// The ways of the map, in the order they are drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Way {
    Path,
    Rail,
    Service,
    Pedestrian,
    Minor,
    Tertiary,
    Secondary,
    Primary,
    Trunk,
    Motorway,
}

/// How a way is drawn: a line, on top of a wider one where it has edges. Widths are in pixels.
#[derive(Debug, Clone, Copy)]
pub struct Stroke {
    pub edge: Option<f32>,
    pub fill: f32,
    pub color: Color,
}

impl Way {
    /// The way by its class in the tiles, unless the map leaves it out.
    pub fn new(class: &str, subclass: &str) -> Option<Self> {
        Some(match class {
            "motorway" => Self::Motorway,
            "trunk" => Self::Trunk,
            "primary" => Self::Primary,
            "secondary" => Self::Secondary,
            "tertiary" => Self::Tertiary,
            "minor" | "busway" => Self::Minor,
            "service" => Self::Service,
            "path" if subclass == "pedestrian" => Self::Pedestrian,
            "path" | "track" => Self::Path,
            "rail" => Self::Rail,
            _ => return None,
        })
    }

    pub fn stroke(self, zoom: u8, ramp: bool, palette: &Palette) -> Option<Stroke> {
        let at = f32::from(zoom);
        let stroke = match self {
            Self::Motorway if zoom < 6 => {
                Stroke { edge: None, fill: grown(1.0, &[(3.0, 0.6), (6.0, 1.2)], at), color: palette.far_road }
            }
            Self::Motorway => {
                let fill = grown(1.4, &[(6.0, 1.4), (20.0, 30.0)], at);
                Stroke { edge: Some(fill + grown(1.0, &[(6.0, 1.5), (16.0, 2.5)], at)), fill, color: palette.road }
            }
            Self::Trunk | Self::Primary | Self::Secondary | Self::Tertiary if zoom < 11 => {
                let fill = if matches!(self, Self::Trunk | Self::Primary) { 1.5 } else { 1.1 };
                Stroke { edge: None, fill, color: palette.far_road }
            }
            Self::Trunk | Self::Primary | Self::Secondary | Self::Tertiary => {
                let most = if matches!(self, Self::Trunk | Self::Primary) { 26.0 } else { 23.0 };
                let fill = grown(1.35, &[(11.0, 2.0), (20.0, most)], at);
                Stroke { edge: Some(fill + 1.5), fill, color: palette.road }
            }
            Self::Minor if zoom < 15 => {
                let fill = grown(1.55, &[(11.0, 0.7), (14.0, 2.4)], at);
                Stroke { edge: None, fill, color: palette.street }
            }
            Self::Minor => {
                let fill = grown(1.4, &[(15.0, 4.0), (20.0, 20.0)], at);
                Stroke { edge: Some(fill + 1.5), fill, color: palette.road }
            }
            Self::Service | Self::Pedestrian if zoom < 14 => return None,
            Self::Service => {
                let fill = grown(1.4, &[(14.0, 1.2), (20.0, 10.0)], at);
                Stroke { edge: None, fill, color: palette.street }
            }
            Self::Pedestrian => {
                let fill = grown(1.4, &[(14.0, 1.8), (15.0, 3.0), (20.0, 15.0)], at);
                Stroke { edge: Some(fill + 1.5), fill, color: palette.pedestrian }
            }
            Self::Path if zoom < 13 => return None,
            Self::Path => Stroke { edge: None, fill: grown(1.2, &[(13.0, 0.8), (20.0, 4.0)], at), color: palette.path },
            Self::Rail if zoom < 10 => return None,
            Self::Rail => Stroke { edge: None, fill: grown(1.2, &[(10.0, 0.8), (20.0, 3.0)], at), color: palette.rail },
        };
        let share = if ramp { 0.65 } else { 1.0 };
        Some(Stroke { edge: stroke.edge.map(|edge| edge * share), fill: stroke.fill * share, ..stroke })
    }
}

/// The inks of names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ink {
    Strong,
    Soft,
    Water,
}

impl Palette {
    pub fn ink(&self, ink: Ink) -> Color {
        match ink {
            Ink::Strong => self.strong_text,
            Ink::Soft => self.soft_text,
            Ink::Water => self.water_text,
        }
    }
}

/// The first zoom level with the names of countries of this rank. The last ones are smaller than their names for long.
fn first_level(rank: i64) -> u8 {
    match rank {
        ..=2 => 0,
        3 | 4 => 2,
        _ => 6,
    }
}

/// How the name of a place is set.
#[derive(Debug, Clone, Copy)]
pub struct Name {
    /// What gives way where two names meet, the higher one.
    pub tier: u8,
    pub font: Font,
    pub ink: Ink,
    pub size: f32,
    /// In shares of the size.
    pub spacing: f32,
    pub capitals: bool,
    /// The radius of the dot that marks the place, with the name above it.
    pub dot: Option<f32>,
}

impl Name {
    /// The name of a place by its class and rank, unless the map leaves it out at this zoom level.
    pub fn of_place(class: &str, rank: i64, capital: bool, zoom: u8) -> Option<Self> {
        let at = f32::from(zoom);
        let plain = Self {
            tier: 0,
            font: Font::Regular,
            ink: Ink::Strong,
            size: 12.0,
            spacing: 0.0,
            capitals: false,
            dot: None,
        };
        let dot = |radius| (zoom < 9).then_some(radius);
        Some(match class {
            "country" if zoom < 9 && zoom >= first_level(rank) => {
                let late = if rank <= 1 {
                    1.0
                } else if rank == 2 {
                    2.0
                } else {
                    3.0
                };
                let size = grown(1.0, &[(late, 11.0), (late + 3.0, 16.0)], at);
                Self { tier: 0, font: Font::SemiBold, size, ..plain }
            }
            "city" if zoom >= 3 && capital => {
                let size = grown(1.2, &[(3.0, 11.5), (7.0, 14.5), (11.0, 20.0)], at);
                Self { tier: 1, font: Font::Medium, size, dot: dot(2.4), ..plain }
            }
            "city" if zoom >= 3 => {
                let size = grown(1.2, &[(3.0, 11.0), (7.0, 14.0), (11.0, 18.5)], at);
                Self { tier: 2, size, dot: dot(2.0), ..plain }
            }
            "state" if (5..8).contains(&zoom) => {
                let size = grown(1.0, &[(5.0, 10.0), (7.0, 12.0)], at);
                Self { tier: 3, ink: Ink::Soft, size, spacing: 0.14, capitals: true, ..plain }
            }
            "town" if zoom >= 6 => {
                let size = grown(1.2, &[(6.0, 12.0), (11.0, 15.0)], at);
                Self { tier: 4, size, dot: dot(1.6), ..plain }
            }
            "village" if zoom >= 9 => Self { tier: 5, size: grown(1.2, &[(9.0, 11.5), (12.0, 13.0)], at), ..plain },
            "island" if zoom >= 8 => Self { tier: 6, font: Font::Italic, ink: Ink::Soft, ..plain },
            "suburb" | "quarter" | "neighbourhood" if zoom >= 11 => {
                Self { tier: 7, ink: Ink::Soft, size: 11.0, spacing: 0.1, capitals: true, ..plain }
            }
            "hamlet" if zoom >= 12 => Self { tier: 8, ink: Ink::Soft, ..plain },
            _ => return None,
        })
    }
}
