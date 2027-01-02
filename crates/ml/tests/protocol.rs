//! `elea-ml` as the server runs it: requests in, responses out, with the tiny stand-in models of `testdata`.

use std::fmt::Write as _;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

use base64ct::{Base64, Encoding};
use elea_ml_protocol::{
    Call, Code, Face, Failure, MAX_CODES, ModelFile, Outcome, PREFIX, Person, Request, Response, TextLine,
};
use rxing::qrcode::QRCodeWriter;
use rxing::{BarcodeFormat, Writer};
use sha2::{Digest, Sha256};

struct Ml {
    child: Child,
    stdin: ChildStdin,
    stdout: ChildStdout,
}

impl Ml {
    fn start() -> Self {
        Self::start_with(|command| command.env("ORT_DISABLE_TELEMETRY", "1"))
    }

    fn start_with(more: impl FnOnce(&mut Command) -> &mut Command) -> Self {
        let mut command = Command::new(env!("CARGO_BIN_EXE_elea-ml"));
        let mut child = more(command.args(["--threads", "1"]))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .expect("elea-ml starts");
        let (stdin, stdout) = (child.stdin.take().expect("stdin"), child.stdout.take().expect("stdout"));
        Self { child, stdin, stdout }
    }

    fn send(&mut self, id: u64, call: Call) {
        self.stdin.write_all(&elea_ml_protocol::encode(&Request { id, call }).expect("encoded")).expect("sent");
        self.stdin.flush().expect("flushed");
    }

    fn receive(&mut self) -> Response {
        let mut prefix = [0; PREFIX];
        self.stdout.read_exact(&mut prefix).expect("a response");
        let mut json = vec![0; elea_ml_protocol::length(prefix).expect("length")];
        self.stdout.read_exact(&mut json).expect("the rest of the response");
        elea_ml_protocol::decode(&json).expect("a response")
    }

    fn call(&mut self, call: Call) -> Outcome {
        self.send(1, call);
        let response = self.receive();
        assert_eq!(response.id, 1);
        response.outcome
    }
}

fn testdata(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("testdata").join(name)
}

fn file(path: PathBuf) -> ModelFile {
    let sha256 = Sha256::digest(std::fs::read(&path).expect("model file"));
    let sha256 = sha256.iter().fold(String::new(), |mut hex, byte| {
        write!(hex, "{byte:02x}").expect("written to a string");
        hex
    });
    ModelFile { path, sha256 }
}

fn photo(dir: &Path, name: &str, rgb: [u8; 3]) -> PathBuf {
    let path = dir.join(name);
    image::RgbImage::from_pixel(320, 240, image::Rgb(rgb)).save(&path).expect("saved");
    path
}

fn image(path: PathBuf) -> Call {
    Call::EmbedImage { model: file(testdata("visual.onnx")), image: path }
}

fn text(text: &str) -> Call {
    Call::EmbedText {
        model: file(testdata("textual.onnx")),
        tokenizer: file(testdata("tokenizer.json")),
        text: text.into(),
    }
}

fn embedding(outcome: Outcome) -> Vec<f32> {
    match outcome {
        Outcome::Embedding { values } => values,
        other => panic!("expected an embedding, not {other:?}"),
    }
}

fn failure(outcome: &Outcome) -> Failure {
    match outcome {
        Outcome::Failed { failure, .. } => *failure,
        other => panic!("expected a failure, not {other:?}"),
    }
}

fn find_faces(image: PathBuf) -> Call {
    Call::FindFaces { detector: file(testdata("detector.onnx")), recogniser: file(testdata("recogniser.onnx")), image }
}

fn faces(outcome: Outcome) -> Vec<Face> {
    match outcome {
        Outcome::Faces { faces } => faces,
        other => panic!("expected faces, not {other:?}"),
    }
}

/// A black photo with a square of 64 pixels, which is a face to the tiny detector, at each place in its colour.
fn people(dir: &Path, name: &str, people: &[((u32, u32), [u8; 3])]) -> PathBuf {
    let path = dir.join(name);
    let mut photo = image::RgbImage::new(640, 480);
    for &((left, top), rgb) in people {
        for (x, y) in (0..64 * 64).map(|index| (left + index % 64, top + index / 64)) {
            photo.put_pixel(x, y, image::Rgb(rgb));
        }
    }
    photo.save(&path).expect("saved");
    path
}

fn read_text(image: PathBuf) -> Call {
    Call::ReadText {
        detector: file(testdata("text-detector.onnx")),
        recogniser: file(testdata("text-recogniser.onnx")),
        characters: file(testdata("text-characters.yml")),
        image,
    }
}

fn lines(outcome: Outcome) -> Vec<TextLine> {
    match outcome {
        Outcome::Text { lines } => lines,
        other => panic!("expected text, not {other:?}"),
    }
}

/// A black photo with each text at its place, in the script of the tiny recogniser.
fn page(texts: &[((u32, u32), &str)]) -> image::RgbImage {
    let mut photo = image::RgbImage::new(640, 480);
    for &((left, top), text) in texts {
        let width = 40 * u32::try_from(text.chars().count()).expect("short") + 16;
        for (x, y) in (0..width * 20).map(|index| (index % width, index / width)) {
            photo.put_pixel(left + x, top + y, image::Rgb([255; 3]));
        }
        for (at, character) in (0..).zip(text.chars()) {
            let rgb = match character {
                'E' => [255, 0, 0],
                'L' => [0, 255, 0],
                'A' => [0, 0, 255],
                'N' => [255, 255, 0],
                'R' => [0, 255, 255],
                'T' => [255, 0, 255],
                'O' => [255, 128, 0],
                'Ü' => [255, 0, 128],
                ' ' => [128; 3],
                other => panic!("{other} is not in the script"),
            };
            for (x, y) in (0..24 * 10).map(|index| (index % 24, index / 24)) {
                photo.put_pixel(left + 16 + 40 * at + x, top + y, image::Rgb(rgb));
            }
        }
    }
    photo
}

fn codes(outcome: Outcome) -> Vec<Code> {
    match outcome {
        Outcome::Codes { codes } => codes,
        other => panic!("expected codes, not {other:?}"),
    }
}

/// A white photo with each code at its place, `side` pixels wide with its quiet zone.
fn poster((width, height): (u32, u32), side: u32, texts: &[((u32, u32), &str)]) -> image::RgbImage {
    let mut photo = image::RgbImage::from_pixel(width, height, image::Rgb([255; 3]));
    let sized = i32::try_from(side).expect("small");
    for &((left, top), text) in texts {
        let code = QRCodeWriter.encode(text, &BarcodeFormat::QR_CODE, sized, sized).expect("a code");
        for (x, y) in (0..side * side).map(|index| (index % side, index / side)) {
            if code.get(x, y) {
                photo.put_pixel(left + x, top + y, image::Rgb([0; 3]));
            }
        }
    }
    photo
}

fn saved(dir: &Path, name: &str, photo: &image::RgbImage) -> PathBuf {
    let path = dir.join(name);
    photo.save(&path).expect("saved");
    path
}

fn find_subject(image: PathBuf) -> Call {
    Call::FindSubject { model: file(testdata("subject.onnx")), image }
}

fn find_sky(image: PathBuf) -> Call {
    Call::FindSky { finder: file(testdata("sky-finder.onnx")), drawer: file(testdata("sky-drawer.onnx")), image }
}

fn find_persons(image: PathBuf) -> Call {
    Call::FindPersons { finder: file(testdata("sky-finder.onnx")), image }
}

/// The persons of a photo and the map of everyone.
fn persons(outcome: Outcome) -> (Vec<Person>, Option<String>) {
    match outcome {
        Outcome::Persons { persons, everyone } => (persons, everyone),
        other => panic!("expected persons, not {other:?}"),
    }
}

fn map(outcome: Outcome) -> Option<image::DynamicImage> {
    let Outcome::Subject { map } = outcome else { panic!("expected a subject, not {outcome:?}") };
    let png = Base64::decode_vec(&map?).expect("base64");
    Some(image::load_from_memory_with_format(&png, image::ImageFormat::Png).expect("a PNG"))
}

fn cosine(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(a, b)| a * b).sum()
}

#[test]
fn embeds_photos_and_texts_into_one_space() {
    let dir = tempfile::tempdir().expect("temporary directory");
    let mut ml = Ml::start();

    let red = embedding(ml.call(image(photo(dir.path(), "red.jpg", [255, 0, 0]))));
    let orange = embedding(ml.call(image(photo(dir.path(), "orange.jpg", [255, 128, 0]))));
    let query = embedding(ml.call(text("Red!")));
    let nonsense = embedding(ml.call(text("rot")));

    assert_eq!(red.len(), 8);
    assert!((cosine(&red, &red) - 1.0).abs() < 1e-5, "unit length");
    assert!(cosine(&query, &red) > 0.99);
    assert!((0.8..0.95).contains(&cosine(&query, &orange)), "{}", cosine(&query, &orange));
    assert!(cosine(&nonsense, &red).abs() < 1e-5);
}

#[test]
fn finds_the_faces_of_a_photo_and_tells_people_apart() {
    let dir = tempfile::tempdir().expect("temporary directory");
    let mut ml = Ml::start();
    let group = people(dir.path(), "group.jpg", &[((64, 96), [255, 0, 0]), ((448, 256), [0, 255, 0])]);
    let portrait = people(dir.path(), "portrait.jpg", &[((256, 128), [255, 0, 0])]);

    let mut group = faces(ml.call(find_faces(group)));
    let portrait = faces(ml.call(find_faces(portrait)));
    let nobody = faces(ml.call(find_faces(photo(dir.path(), "blue.jpg", [0, 0, 255]))));

    group.sort_by(|a, b| a.left.total_cmp(&b.left));
    let [red, green] = &group[..] else { panic!("two faces, not {group:?}") };
    let [again] = &portrait[..] else { panic!("one face, not {portrait:?}") };
    for (found, expected) in [(red, [0.1, 0.2]), (green, [0.7, 256.0 / 480.0]), (again, [0.4, 128.0 / 480.0])] {
        let close = |a: f32, b: f32| (a - b).abs() < 1e-3;
        assert!(close(found.left, expected[0]) && close(found.top, expected[1]), "{found:?}");
        assert!(close(found.width, 0.1) && close(found.height, 64.0 / 480.0), "{found:?}");
        assert!(found.pixels > 63.0 && found.score > 0.7 && found.clarity > 15.0, "{found:?}");
        assert_eq!(found.embedding.len(), 8);
    }
    assert!(cosine(&red.embedding, &again.embedding) > 0.99);
    assert!(cosine(&red.embedding, &green.embedding) < 0.0);
    assert_eq!(nobody, []);
}

#[test]
fn reads_the_lines_of_a_photo_and_says_where_their_words_are() {
    let dir = tempfile::tempdir().expect("temporary directory");
    let mut ml = Ml::start();
    let sign = page(&[((160, 256), "ALTE TÜR"), ((64, 96), "NOTAR"), ((400, 98), "TOR")]);

    let read = lines(ml.call(read_text(saved(dir.path(), "sign.jpg", &sign))));

    let [first, beside, second] = &read[..] else { panic!("three lines, not {read:?}") };
    assert_eq!([first, beside, second].map(|line| line.text.as_str()), ["NOTAR", "TOR", "ALTE TÜR"]);
    assert_eq!([first, beside, second].map(|line| line.goes_on), [false, true, false]);
    assert!(first.confidence > 0.95, "{first:?}");
    let [[left, top], [right, _], [_, bottom], _] = second.corners;
    assert!(left < 160.0 / 640.0 && right > 496.0 / 640.0 && right - left < 0.62, "{second:?}");
    assert!(top < 256.0 / 480.0 && bottom > 276.0 / 480.0 && bottom - top < 0.12, "{second:?}");
    let [old, door] = second.words[..] else { panic!("two words, not {second:?}") };
    let at = |share: f32| (left + share * (right - left)) * 640.0;
    assert!((at(old[0]) - 176.0).abs() < 16.0 && (at(old[1]) - 320.0).abs() < 16.0, "{second:?}");
    assert!((at(door[0]) - 376.0).abs() < 16.0 && (at(door[1]) - 480.0).abs() < 16.0, "{second:?}");
}

#[test]
fn text_is_read_whichever_way_the_photo_is_turned() {
    let dir = tempfile::tempdir().expect("temporary directory");
    let mut ml = Ml::start();
    let upright = page(&[((160, 224), "LATTE")]);
    let (width, height) = (640.0, 480.0);
    let turned = [
        ("over.jpg", image::imageops::rotate180(&upright), [1.0, 1.0], [-1.0, 0.0]),
        ("left.jpg", image::imageops::rotate270(&upright), [0.0, 1.0], [0.0, -1.0]),
        ("right.jpg", image::imageops::rotate90(&upright), [1.0, 0.0], [0.0, 1.0]),
    ];

    for (name, photo, corner, along) in turned {
        let read = lines(ml.call(read_text(saved(dir.path(), name, &photo))));

        let [line] = &read[..] else { panic!("one line in {name}, not {read:?}") };
        assert_eq!(line.text, "LATTE", "{name}");
        let (width, height) = if along[0] == 0.0 { (height, width) } else { (width, height) };
        let [start, end, ..] = line.corners.map(|[x, y]| [x * width, y * height]);
        let length = (end[0] - start[0]).hypot(end[1] - start[1]);
        assert!((end[0] - start[0] - along[0] * length).abs() < 4.0, "{name}: {line:?}");
        assert!((end[1] - start[1] - along[1] * length).abs() < 4.0, "{name}: {line:?}");
        // The text begins closer to where the upper left corner of the photo went.
        let away = |[x, y]: [f32; 2]| (x - corner[0] * width).hypot(y - corner[1] * height);
        assert!(away(start) < away(end), "{name}: {line:?}");
    }
}

#[test]
fn a_photo_without_words_has_no_text() {
    let dir = tempfile::tempdir().expect("temporary directory");
    let mut ml = Ml::start();

    for (name, photo) in [
        ("black.jpg", image::RgbImage::new(640, 480)),
        ("speck.jpg", image::RgbImage::new(1, 1)),
        ("sliver.jpg", image::RgbImage::from_pixel(3000, 2, image::Rgb([255; 3]))),
        ("red.jpg", image::RgbImage::from_pixel(320, 240, image::Rgb([255, 0, 0]))),
        ("letters.jpg", page(&[((64, 96), "E"), ((320, 96), "O")])),
    ] {
        assert_eq!(lines(ml.call(read_text(saved(dir.path(), name, &photo)))), [], "{name}");
    }
}

#[test]
fn reads_the_codes_of_a_photo_and_says_where_they_are_without_a_runtime() {
    let dir = tempfile::tempdir().expect("temporary directory");
    let mut ml = Ml::start_with(|command| command.env("ORT_DYLIB_PATH", "/nowhere/libonnxruntime.so"));
    let wifi = "WIFI:T:WPA;S:Café Übersee;P:geheim;;";
    let photo = poster((1200, 800), 300, &[((100, 200), "https://example.org/menu"), ((800, 400), wifi)]);

    let mut read = codes(ml.call(Call::ReadCodes { image: saved(dir.path(), "poster.jpg", &photo) }));

    read.sort_by(|a, b| a.corners[0][0].total_cmp(&b.corners[0][0]));
    assert_eq!(read.iter().map(|code| code.text.as_str()).collect::<Vec<_>>(), ["https://example.org/menu", wifi]);
    for (code, [left, top]) in read.iter().zip([[100.0, 200.0], [800.0, 400.0]]) {
        // The quiet zone and what is left when each module takes whole pixels lie around it.
        let [[x0, y0], [x1, y1], [x2, y2], [x3, y3]] = code.corners.map(|[x, y]| [x * 1200.0, y * 800.0]);
        for (at, edge) in [(x0, left), (x3, left), (y0, top), (y1, top)] {
            assert!((edge + 20.0..edge + 60.0).contains(&at), "{code:?}");
        }
        for (at, edge) in [(x1, left), (x2, left), (y2, top), (y3, top)] {
            assert!((edge + 240.0..edge + 280.0).contains(&at), "{code:?}");
        }
    }
}

#[test]
fn the_corners_of_a_code_turn_with_it() {
    let dir = tempfile::tempdir().expect("temporary directory");
    let mut ml = Ml::start();
    let upright = poster((400, 400), 300, &[((50, 50), "https://example.org/menu")]);
    // Turned by a quarter to the right, its upper left corner is at the upper right of the photo.
    let turned = saved(dir.path(), "turned.jpg", &image::imageops::rotate90(&upright));

    let read = codes(ml.call(Call::ReadCodes { image: turned }));

    let [code] = &read[..] else { panic!("one code, not {read:?}") };
    let quarters = code.corners.map(|[x, y]| [x > 0.5, y > 0.5]);
    assert_eq!(quarters, [[true, false], [true, true], [false, true], [false, false]]);
}

#[test]
fn a_photo_full_of_codes_answers_with_a_limited_number() {
    let dir = tempfile::tempdir().expect("temporary directory");
    let mut ml = Ml::start();
    let texts: Vec<_> = (0..64).map(|index| (((index % 8) * 250, (index / 8) * 250), format!("Nr. {index}"))).collect();
    let texts: Vec<_> = texts.iter().map(|(at, text)| (*at, text.as_str())).collect();

    let read =
        codes(ml.call(Call::ReadCodes { image: saved(dir.path(), "sheet.jpg", &poster((2048, 2048), 240, &texts)) }));

    assert!((1..=MAX_CODES).contains(&read.len()), "{}", read.len());
}

#[test]
fn a_photo_without_codes_has_none_and_a_broken_or_huge_one_fails_only_its_call() {
    let dir = tempfile::tempdir().expect("temporary directory");
    let mut ml = Ml::start();
    let mut state = 1_u32;
    let noise = image::RgbImage::from_fn(1024, 1024, |_, _| {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        image::Rgb([(state >> 24).to_le_bytes()[0]; 3])
    });
    for (name, photo) in [
        ("black.jpg", image::RgbImage::new(640, 480)),
        ("speck.jpg", image::RgbImage::new(1, 1)),
        ("sliver.jpg", image::RgbImage::from_pixel(3000, 2, image::Rgb([255; 3]))),
        ("noise.jpg", noise),
    ] {
        assert_eq!(codes(ml.call(Call::ReadCodes { image: saved(dir.path(), name, &photo) })), [], "{name}");
    }

    let whole = saved(dir.path(), "whole.jpg", &poster((640, 480), 300, &[((100, 100), "whole")]));
    let whole = std::fs::read(whole).expect("read");
    let cut = dir.path().join("cut.jpg");
    std::fs::write(&cut, &whole[..whole.len() / 8]).expect("written");
    // Says in its header that it is 65500 pixels wide and high.
    let bomb = dir.path().join("bomb.jpg");
    let frame = whole.windows(2).position(|marker| marker == [0xff, 0xc0]).expect("a frame header");
    let mut huge = whole.clone();
    huge[frame + 5..frame + 9].copy_from_slice(&[0xff, 0xdc, 0xff, 0xdc]);
    std::fs::write(&bomb, huge).expect("written");
    let wide = saved(dir.path(), "wide.jpg", &image::RgbImage::new(4097, 8));

    for image in [bomb, wide, dir.path().join("gone.jpg")] {
        assert_eq!(failure(&ml.call(Call::ReadCodes { image: image.clone() })), Failure::ImageUnreadable, "{image:?}");
    }
    // The decoder fills up what is missing, and nothing is found in it.
    assert!(!matches!(ml.call(Call::ReadCodes { image: cut }), Outcome::Codes { codes } if !codes.is_empty()));
    let read = codes(ml.call(Call::ReadCodes { image: dir.path().join("whole.jpg") }));
    assert_eq!(read.len(), 1, "still answers: {read:?}");
}

#[test]
fn finds_the_subject_of_a_photo_and_says_where_it_is() {
    let dir = tempfile::tempdir().expect("temporary directory");
    let mut ml = Ml::start();
    let mut square = image::RgbImage::new(1200, 800);
    for (x, y) in (0..400 * 400).map(|index| (300 + index % 400, 200 + index / 400)) {
        square.put_pixel(x, y, image::Rgb([255; 3]));
    }

    let found = map(ml.call(find_subject(saved(dir.path(), "square.jpg", &square)))).expect("a subject");

    assert_eq!((found.color(), found.width(), found.height()), (image::ColorType::L8, 512, 341));
    let found = found.into_luma8();
    let at = |x: u32, y: u32| found.get_pixel(x * 512 / 1200, y * 512 / 1200).0[0];
    for inside in [at(310, 210), at(690, 210), at(310, 590), at(500, 400)] {
        assert_eq!(inside, 255);
    }
    for outside in [at(290, 210), at(710, 400), at(500, 190), at(500, 610), at(0, 0), at(1199, 799)] {
        assert_eq!(outside, 0);
    }

    let small = image::RgbImage::from_pixel(90, 120, image::Rgb([255; 3]));
    let found = map(ml.call(find_subject(saved(dir.path(), "small.jpg", &small)))).expect("nothing but subject");
    assert_eq!((found.width(), found.height()), (90, 120), "no larger than the photo");
}

#[test]
fn a_photo_without_a_clear_subject_has_no_map_and_a_broken_one_fails() {
    let dir = tempfile::tempdir().expect("temporary directory");
    let mut ml = Ml::start();
    let mut speck = image::RgbImage::new(640, 480);
    for (x, y) in (0..32 * 32).map(|index| (320 + index % 32, 320 + index / 32)) {
        speck.put_pixel(x, y, image::Rgb([255; 3]));
    }

    for (name, photo) in [
        ("black.jpg", image::RgbImage::new(640, 480)),
        ("grey.jpg", image::RgbImage::from_pixel(640, 480, image::Rgb([128; 3]))),
        ("speck.jpg", speck),
        ("pixel.jpg", image::RgbImage::new(1, 1)),
        ("sliver.jpg", image::RgbImage::new(3000, 2)),
    ] {
        assert!(map(ml.call(find_subject(saved(dir.path(), name, &photo)))).is_none(), "{name}");
    }
    let broken = dir.path().join("broken.jpg");
    std::fs::write(&broken, b"\xff\xd8 not really a JPEG").expect("written");
    assert_eq!(failure(&ml.call(find_subject(broken))), Failure::ImageUnreadable);
    let another =
        Call::FindSubject { model: file(testdata("visual.onnx")), image: photo(dir.path(), "a.jpg", [255; 3]) };
    assert_eq!(failure(&ml.call(another)), Failure::Runtime);
}

#[test]
fn without_enough_memory_no_subject_is_looked_for_and_the_rest_goes_on() {
    let dir = tempfile::tempdir().expect("temporary directory");
    let cgroup = dir.path().join("cgroup");
    std::fs::create_dir(&cgroup).expect("created");
    let limit = |max: &str| std::fs::write(cgroup.join("memory.max"), max).expect("written");
    std::fs::write(cgroup.join("memory.current"), "2000000000").expect("written");
    std::fs::write(cgroup.join("memory.stat"), "inactive_file 500000000\n").expect("written");
    limit("2900000000");
    let mut ml = Ml::start_with(|command| command.env("ORT_DISABLE_TELEMETRY", "1").arg("--cgroup").arg(&cgroup));
    let white = photo(dir.path(), "white.jpg", [255; 3]);

    assert_eq!(failure(&ml.call(find_subject(white.clone()))), Failure::NotEnoughMemory);
    assert_eq!(embedding(ml.call(image(white.clone()))).len(), 8);
    assert_eq!(embedding(ml.call(text("red"))).len(), 8);

    limit("max");
    assert!(map(ml.call(find_subject(white.clone()))).is_some());
    limit("2800000000");
    assert!(map(ml.call(find_subject(white.clone()))).is_some(), "a model that is loaded needs less");
    limit("2550000000");
    assert_eq!(failure(&ml.call(find_subject(white.clone()))), Failure::NotEnoughMemory);

    let blue = photo(dir.path(), "blue.jpg", [0, 0, 255]);
    assert!(map(ml.call(find_sky(blue.clone()))).is_some(), "the sky needs less than a subject");
    limit("2050000000");
    assert_eq!(failure(&ml.call(find_sky(blue.clone()))), Failure::NotEnoughMemory);
    assert_eq!(failure(&ml.call(find_persons(blue))), Failure::NotEnoughMemory);
}

/// A photo with something of each colour from a height on, down to the next one.
fn landscape((width, height): (u32, u32), colours: &[(u32, [u8; 3])]) -> image::RgbImage {
    let colour = |y: u32| colours.iter().rev().find(|(top, _)| y >= *top).map_or([0; 3], |&(_, colour)| colour);
    image::RgbImage::from_fn(width, height, |_, y| image::Rgb(colour(y)))
}

#[test]
fn finds_the_sky_of_a_photo_and_says_where_it_is() {
    let dir = tempfile::tempdir().expect("temporary directory");
    let mut ml = Ml::start();
    // The model for edges takes white for sky as well, and only the other one says that it is a wall.
    let colours = [(0, [0, 0, 255]), (300, [90, 60, 0]), (500, [255; 3])];

    for (name, size, map_size) in [
        ("wide.jpg", (1200, 800), (512, 341)),
        ("high.jpg", (750, 1000), (384, 512)),
        ("small.jpg", (90, 800), (58, 512)),
    ] {
        let photo = saved(dir.path(), name, &landscape(size, &colours));
        let found = map(ml.call(find_sky(photo))).expect("a sky");
        assert_eq!((found.color(), (found.width(), found.height())), (image::ColorType::L8, map_size), "{name}");
        let found = found.into_luma8();
        let at = |y: u32| found.get_pixel(map_size.0 / 2, y * map_size.1 / size.1).0[0];
        assert_eq!([at(0), at(150), at(280)], [255; 3], "{name}");
        assert_eq!([at(320), at(450), at(520), at(size.1 - 1)], [0; 4], "{name}");
    }
}

#[test]
fn a_photo_without_a_sky_has_no_map_and_a_broken_one_fails() {
    let dir = tempfile::tempdir().expect("temporary directory");
    let mut ml = Ml::start();
    for (name, photo) in [
        ("white.jpg", image::RgbImage::from_pixel(640, 480, image::Rgb([255; 3]))),
        ("black.jpg", image::RgbImage::new(640, 480)),
        ("tree.jpg", image::RgbImage::from_pixel(640, 480, image::Rgb([0, 255, 0]))),
        ("strip.jpg", landscape((1000, 1000), &[(0, [0, 0, 255]), (4, [0; 3])])),
        ("pixel.jpg", image::RgbImage::new(1, 1)),
        ("sliver.jpg", image::RgbImage::new(3000, 2)),
    ] {
        assert!(map(ml.call(find_sky(saved(dir.path(), name, &photo)))).is_none(), "{name}");
    }
    let blue = photo(dir.path(), "blue.jpg", [0, 0, 255]);
    assert!(map(ml.call(find_sky(blue.clone()))).is_some(), "nothing but sky");

    let broken = dir.path().join("broken.jpg");
    std::fs::write(&broken, b"\xff\xd8 not really a JPEG").expect("written");
    assert_eq!(failure(&ml.call(find_sky(broken))), Failure::ImageUnreadable);
    let [finder, drawer, other] =
        ["sky-finder.onnx", "sky-drawer.onnx", "visual.onnx"].map(|name| file(testdata(name)));
    let damaged = ModelFile { sha256: "00".repeat(32), ..drawer.clone() };
    for (finder, drawer, expected) in [
        (other.clone(), drawer, Failure::Runtime),
        (finder.clone(), other, Failure::Runtime),
        (finder, damaged, Failure::ModelDamaged),
    ] {
        assert_eq!(failure(&ml.call(Call::FindSky { finder, drawer, image: blue.clone() })), expected);
    }
}

/// A black photo with a rectangle in a colour from each place on.
fn group((width, height): (u32, u32), people: &[([u32; 4], [u8; 3])]) -> image::RgbImage {
    image::RgbImage::from_fn(width, height, |x, y| {
        let is_within = |&&([left, top, width, height], _): &&([u32; 4], [u8; 3])| {
            (left..left + width).contains(&x) && (top..top + height).contains(&y)
        };
        image::Rgb(people.iter().find(is_within).map_or([0; 3], |&(_, colour)| colour))
    })
}

const RED: [u8; 3] = [255, 0, 0];
const MAGENTA: [u8; 3] = [255, 0, 255];
const YELLOW: [u8; 3] = [255, 255, 0];

#[test]
fn finds_each_person_of_a_photo_from_left_to_right() {
    let dir = tempfile::tempdir().expect("temporary directory");
    let mut ml = Ml::start();
    let (left, right) = ([200, 160, 200, 480], [400, 80, 320, 640]);
    for (name, colours) in [("one.jpg", [MAGENTA, RED]), ("other.jpg", [RED, MAGENTA])] {
        let people = [(left, colours[0]), (right, colours[1]), ([880, 80, 240, 640], YELLOW)];
        let (found, everyone) = persons(ml.call(find_persons(saved(dir.path(), name, &group((1200, 800), &people)))));

        assert_eq!(found.len(), 2, "{name}: it is less sure of the yellow one");
        for (person, [left, top, width, height]) in found.iter().zip([left, right]) {
            let [left, top, width, height] = [(left, 1200), (top, 800), (width, 1200), (height, 800)]
                .map(|(part, side)| f64::from(part) / f64::from(side));
            for (found, expected) in
                [(person.left, left), (person.top, top), (person.width, width), (person.height, height)]
            {
                assert!((f64::from(found) - expected).abs() < 0.015, "{name}: {found} {expected}");
            }
        }
        let maps = found.into_iter().map(|person| person.map).chain(everyone).map(|found| {
            let map = map(Outcome::Subject { map: Some(found) }).expect("a map");
            assert_eq!((map.color(), (map.width(), map.height())), (image::ColorType::L8, (512, 341)), "{name}");
            [300, 560, 1000].map(|x| map.to_luma8().get_pixel(x * 512 / 1200, 170).0[0])
        });
        assert_eq!(maps.collect::<Vec<_>>(), [[255, 0, 0], [0, 255, 0], [255, 255, 0]], "{name}");
    }
}

#[test]
fn a_photo_without_clear_persons_has_none_and_a_broken_one_fails() {
    let dir = tempfile::tempdir().expect("temporary directory");
    let mut ml = Ml::start();
    for (name, photo) in [
        ("white.jpg", image::RgbImage::from_pixel(640, 480, image::Rgb([255; 3]))),
        ("unsure.jpg", image::RgbImage::from_pixel(640, 480, image::Rgb(YELLOW))),
        ("far.jpg", group((1200, 800), &[([600, 400, 40, 70], RED)])),
        ("pixel.jpg", image::RgbImage::new(1, 1)),
        ("sliver.jpg", image::RgbImage::new(3000, 2)),
    ] {
        assert_eq!(persons(ml.call(find_persons(saved(dir.path(), name, &photo)))), (Vec::new(), None), "{name}");
    }
    let red = photo(dir.path(), "red.jpg", RED);
    let (alone, everyone) = persons(ml.call(find_persons(red.clone())));
    let [Person { left, top, width, height, .. }] = &alone[..] else { panic!("one person") };
    assert_eq!(everyone, None, "the map of one is that of all");
    assert_eq!([left, top, width, height], [&0.0, &0.0, &1.0, &1.0], "nothing but somebody");

    let broken = dir.path().join("broken.jpg");
    std::fs::write(&broken, b"\xff\xd8 not really a JPEG").expect("written");
    assert_eq!(failure(&ml.call(find_persons(broken))), Failure::ImageUnreadable);
    let damaged = ModelFile { sha256: "00".repeat(32), ..file(testdata("sky-finder.onnx")) };
    for (finder, expected) in [(file(testdata("visual.onnx")), Failure::Runtime), (damaged, Failure::ModelDamaged)] {
        assert_eq!(failure(&ml.call(Call::FindPersons { finder, image: red.clone() })), expected);
    }
}

#[test]
fn characters_of_another_recogniser_are_damage() {
    let dir = tempfile::tempdir().expect("temporary directory");
    let mut ml = Ml::start();
    let characters = dir.path().join("characters.yml");
    std::fs::write(&characters, "  character_dict:\n  - E\n").expect("written");
    let Call::ReadText { detector, recogniser, image, .. } =
        read_text(saved(dir.path(), "sign.jpg", &page(&[((64, 96), "TEE")])))
    else {
        unreachable!("built as such");
    };

    let outcome = ml.call(Call::ReadText { detector, recogniser, characters: file(characters), image });

    assert_eq!(failure(&outcome), Failure::ModelDamaged);
}

#[test]
fn the_models_for_photos_take_turns_in_memory() {
    let dir = tempfile::tempdir().expect("temporary directory");
    let mut ml = Ml::start();
    let portrait = people(dir.path(), "portrait.jpg", &[((256, 128), [255; 3])]);

    for _ in 0..2 {
        assert_eq!(embedding(ml.call(image(portrait.clone()))).len(), 8);
        assert_eq!(faces(ml.call(find_faces(portrait.clone()))).len(), 1);
        assert_eq!(lines(ml.call(read_text(portrait.clone()))), []);
        assert!(map(ml.call(find_subject(portrait.clone()))).is_some());
        assert!(map(ml.call(find_sky(portrait.clone()))).is_none());
        assert_eq!(persons(ml.call(find_persons(portrait.clone()))), (Vec::new(), None));
    }
}

#[test]
fn answers_each_request_by_its_id() {
    let dir = tempfile::tempdir().expect("temporary directory");
    let mut ml = Ml::start();

    ml.send(10, image(photo(dir.path(), "blue.jpg", [0, 0, 255])));
    ml.send(11, text("blue"));
    let mut ids = [ml.receive().id, ml.receive().id];
    ids.sort_unstable();

    assert_eq!(ids, [10, 11]);
}

#[test]
fn a_damaged_model_or_photo_fails_the_call_and_not_the_process() {
    let dir = tempfile::tempdir().expect("temporary directory");
    let mut ml = Ml::start();
    let mut swapped = file(testdata("visual.onnx"));
    swapped.sha256 = "00".repeat(32);
    let truncated = dir.path().join("visual.onnx");
    std::fs::write(&truncated, &std::fs::read(testdata("visual.onnx")).expect("model")[..100]).expect("written");
    let broken = dir.path().join("broken.jpg");
    std::fs::write(&broken, b"\xff\xd8 not really a JPEG").expect("written");

    let wrong_hash = ml.call(Call::EmbedImage { model: swapped, image: photo(dir.path(), "a.jpg", [1, 2, 3]) });
    let unloadable = ml.call(Call::EmbedImage { model: file(truncated), image: photo(dir.path(), "b.jpg", [1, 2, 3]) });
    let unreadable = ml.call(image(broken));
    let missing = ml.call(image(dir.path().join("gone.jpg")));
    let not_faces = ml.call(Call::FindFaces {
        detector: file(testdata("visual.onnx")),
        recogniser: file(testdata("recogniser.onnx")),
        image: photo(dir.path(), "c.jpg", [1, 2, 3]),
    });

    assert_eq!(
        [failure(&wrong_hash), failure(&unloadable), failure(&unreadable), failure(&missing)],
        [Failure::ModelDamaged, Failure::ModelDamaged, Failure::ImageUnreadable, Failure::ImageUnreadable]
    );
    assert_eq!(failure(&not_faces), Failure::Runtime);
    assert_eq!(embedding(ml.call(text("green"))).len(), 8, "still answers");
}

#[test]
fn does_not_load_a_runtime_that_would_report_to_microsoft() {
    for telemetry in [None, Some(""), Some("0")] {
        let mut ml = Ml::start_with(|command| match telemetry {
            Some(value) => command.env("ORT_DISABLE_TELEMETRY", value),
            None => command.env_remove("ORT_DISABLE_TELEMETRY"),
        });

        assert_eq!(failure(&ml.call(text("red"))), Failure::Runtime, "{telemetry:?}");
    }
}

#[test]
fn ends_when_its_input_ends_and_refuses_a_malformed_frame() {
    let mut ml = Ml::start();
    drop(ml.stdin);
    assert!(ml.child.wait().expect("exit").success());

    let mut ml = Ml::start();
    ml.stdin.write_all(&[0, 0, 0, 2, b'{', b'}']).expect("sent");
    assert_eq!(ml.child.wait().expect("exit").code(), Some(2));
}
