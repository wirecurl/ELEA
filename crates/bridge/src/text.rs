use elea_library::{AssetTextLine, AssetTextWord, FoundIn, FoundRow, PhotoPoint, PictureSearch, Strip};

use crate::ffi;

pub struct TextSheet(pub elea_library::TextSheet);

pub fn new_text_sheet(lines: Vec<ffi::TextLine>) -> Box<TextSheet> {
    let word = |word: ffi::TextWord| {
        let ffi::TextWord { text, start, end, found } = word;
        AssetTextWord { text, start, end, found }
    };
    let lines = lines.into_iter().map(|line| AssetTextLine {
        corners: line.corners.into_iter().map(|ffi::Spot { x, y }| PhotoPoint { x, y }).collect(),
        words: line.words.into_iter().map(word).collect(),
        goes_on: line.goes_on,
    });
    Box::new(TextSheet(elea_library::TextSheet::new(lines.collect())))
}

pub fn line(line: AssetTextLine) -> ffi::TextLine {
    let word = |word: AssetTextWord| {
        let AssetTextWord { text, start, end, found } = word;
        ffi::TextWord { text, start, end, found }
    };
    ffi::TextLine {
        corners: line.corners.into_iter().map(|PhotoPoint { x, y }| ffi::Spot { x, y }).collect(),
        words: line.words.into_iter().map(word).collect(),
        goes_on: line.goes_on,
    }
}

impl TextSheet {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn words(&self) -> Vec<String> {
        self.0.words().map(str::to_owned).collect()
    }

    pub fn measure(&mut self, word: usize, reaches: &[f64]) {
        self.0.measure(word, reaches);
    }

    pub fn lay_on(&mut self, aspect: f64) {
        self.0.lay_on(aspect);
    }

    pub fn lines(&self) -> Vec<ffi::Strip> {
        strips(self.0.lines())
    }

    pub fn found(&self) -> Vec<ffi::Strip> {
        strips(self.0.found())
    }

    pub fn links(&self) -> Vec<ffi::SheetLink> {
        let links = self.0.links().into_iter();
        links.map(|link| ffi::SheetLink { strip: strip(link.strip), text: link.text, address: link.address }).collect()
    }

    pub fn is_on_word(&self, x: f64, y: f64, slack: f64) -> bool {
        self.0.is_on_word((x, y), slack)
    }

    pub fn link_at(&self, x: f64, y: f64, slack: f64) -> String {
        self.0.link_at((x, y), slack).unwrap_or_default().to_owned()
    }

    pub fn begin(&mut self, x: f64, y: f64) {
        self.0.begin((x, y));
    }

    pub fn extend(&mut self, x: f64, y: f64) {
        self.0.extend((x, y));
    }

    pub fn select_word(&mut self, x: f64, y: f64) {
        self.0.select_word((x, y));
    }

    pub fn select_row(&mut self, x: f64, y: f64) {
        self.0.select_row((x, y));
    }

    pub fn select_all(&mut self) {
        self.0.select_all();
    }

    pub fn clear(&mut self) {
        self.0.clear();
    }

    pub fn selected(&self) -> Vec<ffi::Strip> {
        strips(self.0.selected())
    }

    pub fn selected_text(&self) -> String {
        self.0.selected_text()
    }

    pub fn whole_text(&self) -> String {
        self.0.whole_text()
    }
}

fn strip(Strip { x, y, width, height, turn }: Strip) -> ffi::Strip {
    ffi::Strip { x, y, width, height, turn }
}

fn strips(strips: Vec<Strip>) -> Vec<ffi::Strip> {
    strips.into_iter().map(strip).collect()
}

pub fn found(key: i64, rows: Vec<FoundRow>) -> ffi::FoundText {
    let row = |row: FoundRow| ffi::FoundRow {
        source: match row.source {
            FoundIn::Caption => ffi::FoundIn::Caption,
            FoundIn::FileName => ffi::FoundIn::FileName,
            FoundIn::Photo => ffi::FoundIn::Photo,
            FoundIn::Camera => ffi::FoundIn::Camera,
        },
        parts: row.parts.into_iter().map(|part| ffi::FoundPart { text: part.text, found: part.found }).collect(),
    };
    ffi::FoundText { key, rows: rows.into_iter().map(row).collect() }
}

pub fn pictures(pictures: PictureSearch) -> ffi::PictureSearch {
    match pictures {
        PictureSearch::Searched => ffi::PictureSearch::Searched,
        PictureSearch::Disabled => ffi::PictureSearch::Disabled,
        PictureSearch::NotReady => ffi::PictureSearch::NotReady,
        PictureSearch::Unavailable => ffi::PictureSearch::Unavailable,
    }
}
