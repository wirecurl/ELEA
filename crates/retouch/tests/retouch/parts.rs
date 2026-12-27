use elea_retouch::{Area, Missing, Parts, Photo, Picture, Piece, Rgb, Spot, colors, heal, needed, rgba};

use crate::made::{draw, lay, picture, skin, spot, whole};

const SIZE: (u32, u32) = (1500, 1000);

fn read(photo: &Picture, area: Area) -> Vec<Rgb> {
    let Ok(pixels) = photo.read(area);
    pixels
}

fn parts(photo: &Picture, areas: &[Area]) -> Parts {
    let mut parts = Parts::new(photo.size());
    for area in areas {
        assert!(parts.add(*area, read(photo, *area)));
    }
    parts
}

fn cable() -> Spot {
    let piece = |points, from| Piece { points, from };
    let pieces =
        vec![piece(vec![[0.1, 0.1], [0.5, 0.3]], [0.0, 0.03]), piece(vec![[0.5, 0.3], [0.9, 0.35]], [0.02, -0.05])];
    Spot { radius: 0.004, copies: false, pieces }
}

#[test]
fn what_is_needed_is_enough_to_draw_the_same_and_little() {
    let photo = picture(SIZE, skin);
    let spots = [spot([0.3, 0.3], 0.02, [0.3, 0.1]), cable(), spot([0.32, 0.31], 0.01, [-0.1, 0.0])];
    for within in [
        Area::whole(SIZE),
        Area { left: 400, top: 380, right: 620, bottom: 500 },
        Area { left: 450, top: 450, right: 451, bottom: 451 },
    ] {
        let areas = needed(&spots, SIZE, within);
        let mut expected = whole(&photo);
        draw(&photo, &spots, within, 1, &mut expected);
        let drawn = std::sync::Mutex::new(whole(&photo));
        let result = heal(&parts(&photo, &areas), &spots, within, 2, |area, pixels| {
            lay(SIZE, &mut drawn.lock().expect("no panic"), area, pixels);
            Ok(())
        });
        assert_eq!(result, Ok(()));
        assert!(drawn.into_inner().expect("no panic") == expected, "{within:?}");
        let read: u32 = areas.iter().map(|area| area.width() * area.height()).sum();
        assert!(read < SIZE.0 * SIZE.1 / 3, "{read} pixels for {within:?}");
    }
}

#[test]
fn nothing_is_needed_where_no_spot_is() {
    assert_eq!(needed(&[cable()], SIZE, Area { left: 0, top: 800, right: 1500, bottom: 1000 }), []);
    assert_eq!(needed(&[], SIZE, Area::whole(SIZE)), []);
}

#[test]
fn a_part_that_is_missing_is_told() {
    let photo = picture(SIZE, skin);
    let areas = needed(&[cable()], SIZE, Area::whole(SIZE));
    let result = heal(&parts(&photo, &areas[1..]), &[cable()], Area::whole(SIZE), 1, |_, _| Ok(()));
    assert_eq!(result, Err(Missing));
}

#[test]
fn only_what_is_in_the_photo_and_whole_is_a_part_of_it() {
    let mut parts = Parts::new((10, 5));
    let area = |left, top, right, bottom| Area { left, top, right, bottom };
    for (area, pixels) in [(area(8, 0, 11, 1), 3), (area(0, 4, 1, 6), 2), (area(3, 1, 3, 2), 0), (area(0, 0, 2, 2), 3)]
    {
        assert!(!parts.add(area, vec![[0; 3]; pixels]), "{area:?}");
    }
    assert!(parts.add(area(0, 0, 5, 5), vec![[1; 3]; 25]) && parts.add(area(5, 0, 10, 5), vec![[2; 3]; 25]));
    assert_eq!(parts.read(area(4, 1, 6, 2)), Ok(vec![[1; 3], [2; 3]]), "from two of them");
}

#[test]
fn pixels_of_8_bits_come_back_as_they_were() {
    let pixels: Vec<u8> = (0..=u8::MAX).flat_map(|value| [value, 255 - value, 7, 255]).collect();
    assert_eq!(rgba(&colors(&pixels, 4)), pixels);
    assert_eq!(rgba(&[[128, 129, 65535]]), [0, 1, 255, 255]);
}
