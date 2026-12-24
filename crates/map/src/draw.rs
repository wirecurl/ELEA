//! What of a vector tile the map shows, from the ground up.

use std::collections::BTreeMap;

use crate::mvt::{BadTile, Kind, Layer, Shape, VectorTile};
use crate::paint::Canvas;
use crate::style::{self, Palette, Way};

/// 79 degrees south, as a share of the height of the world. Beyond it there is nothing but ice.
const ONLY_ICE: f64 = 0.8725;

/// Land, woods, waters and buildings.
pub fn ground(canvas: &mut Canvas, tile: &VectorTile<'_>, palette: &Palette, shape: &mut Shape) -> Result<(), BadTile> {
    let zoom = canvas.view().zoom();
    let mut fill = |layer: &str, color, wanted: &dyn Fn(&str, &str) -> bool| {
        let Some(layer) = tile.layer(layer) else { return Ok(()) };
        let mut path = canvas.path();
        for feature in layer.features().filter(|feature| feature.kind == Kind::Polygon) {
            let class = layer.text(feature, "class").unwrap_or_default();
            let subclass = layer.text(feature, "subclass").unwrap_or_default();
            if wanted(class, subclass) && layer.text(feature, "brunnel") != Some("tunnel") {
                shape.read(layer, feature)?;
                path.add_areas(layer.extent(), shape);
            }
        }
        canvas.fill(&path, color);
        Ok(())
    };
    if zoom >= 6 {
        fill("landuse", palette.residential, &|class, _| {
            matches!(class, "residential" | "suburb" | "neighbourhood" | "commercial" | "industrial" | "retail")
        })?;
    }
    // From far away woods are many small specks.
    let wood = style::fade(palette.wood, style::grown(1.0, &[(6.0, 0.55), (11.0, 1.0)], f32::from(zoom)));
    fill("landcover", wood, &|class, _| class == "wood")?;
    fill("landcover", palette.park, &|_, subclass| {
        matches!(subclass, "park" | "garden" | "golf_course" | "village_green" | "recreation_ground")
    })?;
    fill("landuse", palette.park, &|class, _| class == "cemetery")?;
    fill("landcover", palette.ice, &|class, _| class == "ice")?;
    fill("water", palette.water, &|class, _| class != "swimming_pool")?;
    // It lies on the sea, which the tiles go on with below it. Those of the first levels leave it out.
    fill("landcover", palette.ice, &|_, subclass| subclass == "ice_shelf")?;
    canvas.fill_south(ONLY_ICE, palette.ice);
    if let Some(layer) = tile.layer("waterway") {
        let mut path = canvas.path();
        let mut brooks = canvas.path();
        for feature in layer.features().filter(|feature| feature.kind == Kind::Line) {
            if layer.text(feature, "brunnel") == Some("tunnel") {
                continue;
            }
            let is_river = layer.text(feature, "class") == Some("river");
            shape.read(layer, feature)?;
            if is_river { &mut path } else { &mut brooks }.add_lines(layer.extent(), shape);
        }
        let width = style::grown(1.3, &[(8.0, 0.8), (14.0, 2.0), (18.0, 6.0)], f32::from(zoom));
        canvas.stroke(&path, palette.water, width);
        canvas.stroke(&brooks, palette.water, width * 0.6);
    }
    if zoom >= 13
        && let Some(layer) = tile.layer("building")
    {
        let mut path = canvas.path();
        for feature in layer.features().filter(|feature| feature.kind == Kind::Polygon) {
            shape.read(layer, feature)?;
            path.add_areas(layer.extent(), shape);
        }
        if zoom >= 15 {
            canvas.stroke(&path, palette.building_edge, 1.0);
        }
        canvas.fill(&path, palette.building);
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Level {
    Tunnel,
    Ground,
    Bridge,
}

pub fn ways(canvas: &mut Canvas, tile: &VectorTile<'_>, palette: &Palette, shape: &mut Shape) -> Result<(), BadTile> {
    let zoom = canvas.view().zoom();
    if let Some(layer) = tile.layer("aeroway") {
        runways(canvas, layer, palette, shape)?;
    }
    let Some(layer) = tile.layer("transportation") else { return Ok(()) };
    let mut paths = BTreeMap::new();
    let (mut piers, mut squares) = (canvas.path(), canvas.path());
    for feature in layer.features() {
        let class = layer.text(feature, "class").unwrap_or_default();
        let subclass = layer.text(feature, "subclass").unwrap_or_default();
        if feature.kind == Kind::Polygon {
            let areas = match (class, subclass) {
                ("pier", _) => &mut piers,
                ("path", "pedestrian") if zoom >= 14 => &mut squares,
                _ => continue,
            };
            shape.read(layer, feature)?;
            areas.add_areas(layer.extent(), shape);
            continue;
        }
        let (Kind::Line, Some(way)) = (feature.kind, Way::new(class, subclass)) else { continue };
        let level = match layer.text(feature, "brunnel") {
            Some("tunnel") => Level::Tunnel,
            Some("bridge") => Level::Bridge,
            _ => Level::Ground,
        };
        let is_ramp = layer.number(feature, "ramp") == Some(1);
        let Some(stroke) = way.stroke(zoom, is_ramp, palette) else { continue };
        shape.read(layer, feature)?;
        paths
            .entry((level, way, !is_ramp))
            .or_insert_with(|| (stroke, canvas.path()))
            .1
            .add_lines(layer.extent(), shape);
    }
    canvas.fill(&piers, palette.land);
    canvas.fill(&squares, palette.pedestrian);
    for level in [Level::Tunnel, Level::Ground, Level::Bridge] {
        let of_level = || paths.iter().filter(|((of, ..), _)| *of == level).map(|(_, drawn)| drawn);
        for (stroke, path) in of_level() {
            if let Some(edge) = stroke.edge {
                canvas.stroke_flat(path, palette.road_edge, edge);
            }
        }
        for (stroke, path) in of_level() {
            let color = if level == Level::Tunnel { palette.tunnel } else { stroke.color };
            canvas.stroke(path, color, stroke.fill);
        }
    }
    Ok(())
}

fn runways(canvas: &mut Canvas, layer: &Layer<'_>, palette: &Palette, shape: &mut Shape) -> Result<(), BadTile> {
    let zoom = canvas.view().zoom();
    if zoom < 11 {
        return Ok(());
    }
    let (mut runways, mut taxiways) = (canvas.path(), canvas.path());
    for feature in layer.features().filter(|feature| feature.kind == Kind::Line) {
        let path = match layer.text(feature, "class") {
            Some("runway") => &mut runways,
            Some("taxiway") => &mut taxiways,
            _ => continue,
        };
        shape.read(layer, feature)?;
        path.add_lines(layer.extent(), shape);
    }
    let width = style::grown(1.5, &[(11.0, 3.0), (17.0, 45.0)], f32::from(zoom));
    canvas.stroke(&taxiways, palette.street, width * 0.3);
    canvas.stroke(&runways, palette.street, width);
    Ok(())
}

/// The borders of countries and their regions, but for those at sea.
pub fn borders(
    canvas: &mut Canvas,
    tile: &VectorTile<'_>,
    palette: &Palette,
    shape: &mut Shape,
) -> Result<(), BadTile> {
    let zoom = canvas.view().zoom();
    let Some(layer) = tile.layer("boundary") else { return Ok(()) };
    let (mut countries, mut regions) = (canvas.path(), canvas.path());
    for feature in layer.features().filter(|feature| feature.kind == Kind::Line) {
        if layer.number(feature, "maritime") == Some(1) {
            continue;
        }
        let path = match layer.number(feature, "admin_level") {
            Some(2) => &mut countries,
            Some(3 | 4) if zoom >= 4 => &mut regions,
            _ => continue,
        };
        shape.read(layer, feature)?;
        path.add_lines(layer.extent(), shape);
    }
    let at = f32::from(zoom);
    canvas.stroke(&regions, palette.region, style::grown(1.0, &[(4.0, 0.7), (11.0, 1.4)], at));
    canvas.stroke(&countries, palette.country, style::grown(1.0, &[(1.0, 0.6), (5.0, 1.1), (12.0, 2.4)], at));
    Ok(())
}
