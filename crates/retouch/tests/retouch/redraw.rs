use elea_retouch::{Area, Piece, Spot, to_redraw};

use crate::made::{draw, healed, lay, picture, skin, spot, whole};

const SIZE: (u32, u32) = (900, 600);

/// Changes one after the other, each drawn only where it has to be, end in what is drawn at once.
#[test]
fn drawing_again_what_changed_is_as_good_as_drawing_all() {
    let photo = picture(SIZE, |column, row| {
        let field = if (column / 40 + row / 40) % 2 == 0 { 0.8 } else { 1.0 };
        skin(column, row).map(|value| value * field)
    });
    let one = spot([0.3, 0.3], 0.03, [0.0, 0.1]);
    let beside = spot([0.355, 0.3], 0.02, [0.0, 0.15]);
    let over = spot([0.32, 0.31], 0.01, [0.1, 0.0]);
    let apart = spot([0.8, 0.5], 0.02, [-0.1, 0.0]);
    let stroke = Spot {
        radius: 0.012,
        copies: false,
        pieces: vec![
            Piece { points: vec![[0.2, 0.36], [0.4, 0.34]], from: [0.0, 0.1] },
            Piece { points: vec![[0.4, 0.34], [0.6, 0.3]], from: [0.0, -0.1] },
        ],
    };
    let mut moved = stroke.clone();
    moved.pieces[0].from = [0.05, 0.12];
    let wider = Spot { radius: 0.035, ..one.clone() };
    let states: [&[Spot]; 12] = [
        &[],
        std::slice::from_ref(&one),
        &[one.clone(), apart.clone()],
        &[one.clone(), apart.clone(), beside.clone()],
        &[one.clone(), apart.clone(), beside.clone(), over.clone()],
        &[one.clone(), apart.clone(), over.clone(), beside.clone()],
        &[apart.clone(), over.clone(), beside.clone()],
        &[wider, apart.clone(), over.clone(), beside.clone(), stroke.clone()],
        &[one.clone(), apart.clone(), over.clone(), beside, moved],
        &[one.clone(), apart.clone(), over, stroke],
        &[one.clone(), apart],
        &[],
    ];
    let mut shown = whole(&photo);
    for (index, pair) in states.windows(2).enumerate() {
        let areas = to_redraw(pair[0], pair[1], SIZE);
        assert!(!areas.is_empty(), "{index}");
        for area in areas {
            assert_eq!(area.within(Area::whole(SIZE)), area);
            let Ok(file) = elea_retouch::Photo::read(&photo, area);
            lay(SIZE, &mut shown, area, &file);
            draw(&photo, pair[1], area, 2, &mut shown);
        }
        assert!(shown == healed(&photo, pair[1]), "change {index}");
    }
}

#[test]
fn what_stays_is_not_drawn_again() {
    let spots: Vec<_> = (0_u32..20).map(|index| spot([0.05 * f64::from(index), 0.3], 0.005, [0.0, 0.1])).collect();
    assert_eq!(to_redraw(&spots, &spots, SIZE), []);
    let mut other = spots.clone();
    other[10].pieces[0].from = [0.0, 0.2];
    assert_eq!(to_redraw(&spots, &other, SIZE), [Area { left: 445, top: 265, right: 455, bottom: 275 }; 2]);
    other.remove(10);
    assert_eq!(to_redraw(&spots, &other, SIZE).len(), 1);
}

/// The place that a neighbour hides comes and goes with it.
#[test]
fn a_spot_beside_a_change_is_drawn_again() {
    let (still, beside) = (spot([0.3, 0.3], 0.02, [0.0, 0.1]), spot([0.34, 0.3], 0.02, [0.0, 0.1]));
    let (alone, both) = ([still.clone()], [still, beside]);
    let edge = Area { left: 253, top: 270, right: 254, bottom: 271 };
    for (before, after) in [(&alone[..], &both[..]), (&both, &alone)] {
        assert!(to_redraw(before, after, SIZE).iter().any(|area| area.within(edge) == edge));
    }
}
