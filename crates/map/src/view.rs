use crate::Block;

/// What a picture shows of a vector tile. Places are in pixels of the world at the zoom level.
#[derive(Debug, Clone, Copy)]
pub struct View {
    zoom: u8,
    /// The length of the vector tile and its first corner.
    tile: f64,
    tile_at: [f64; 2],
    /// The same of what the picture shows of it.
    side: f64,
    side_at: [f64; 2],
    density: f32,
}

impl View {
    pub fn new(block: Block, density: f32) -> Self {
        let (tile, whole) = (block.vector_tile(), block.whole());
        let side = 256.0 * f64::from(block.tiles());
        let length = side * f64::from(1u32 << (whole.z - tile.z));
        Self {
            zoom: whole.z,
            tile: length,
            tile_at: [f64::from(tile.x) * length, f64::from(tile.y) * length],
            side,
            side_at: [f64::from(whole.x) * side, f64::from(whole.y) * side],
            density,
        }
    }

    pub fn zoom(&self) -> u8 {
        self.zoom
    }

    /// How many pixels of the picture are one of the map.
    pub fn density(&self) -> f32 {
        self.density
    }

    /// The length of the picture in its own pixels.
    pub fn pixels(&self) -> u32 {
        u32::from(crate::to_u16(self.side)) * u32::from(crate::to_u8(self.density))
    }

    /// The corners of what the picture shows.
    pub fn area(&self) -> ([f64; 2], [f64; 2]) {
        (self.side_at, self.side_at.map(|at| at + self.side))
    }

    /// The length of the world.
    pub fn world(&self) -> f64 {
        self.side * f64::from(1u32 << self.zoom)
    }

    pub fn tile_area(&self) -> ([f64; 2], [f64; 2]) {
        (self.tile_at, self.tile_at.map(|at| at + self.tile))
    }

    /// Where a point of a layer that is `extent` units long lies.
    pub fn in_world(&self, extent: u32, point: [i32; 2]) -> [f64; 2] {
        let scale = self.tile / f64::from(extent);
        [self.tile_at[0] + f64::from(point[0]) * scale, self.tile_at[1] + f64::from(point[1]) * scale]
    }

    /// The same for each time the tile and its neighbours show the point: the first zoom levels show the world more
    /// than once, of which the tiles only sometimes hold all.
    pub fn copies(&self, extent: u32, point: [i32; 2]) -> impl Iterator<Item = [f64; 2]> + use<> {
        let [x, y] = self.in_world(extent, point);
        let world = self.world();
        let around = self.tile_at[0] - self.tile..=self.tile_at[0] + 2.0 * self.tile;
        let turns = if self.zoom <= 1 { -3..=3 } else { 0..=0 };
        turns.map(move |turn| [x + f64::from(turn) * world, y]).filter(move |at| around.contains(&at[0]))
    }

    /// Where a place is in the picture.
    pub fn place(&self, at: [f64; 2]) -> [f32; 2] {
        [0, 1].map(|axis| crate::to_f32(at[axis] - self.side_at[axis]) * self.density)
    }
}
