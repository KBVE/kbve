//! The map that ships, checked against places whose coordinates are well known.

use geoatlas_core::{
    geo::Geo,
    map::{RoadMap, View},
    pack::{Class, Pack},
};

fn houston() -> RoadMap {
    let file = concat!(env!("CARGO_MANIFEST_DIR"), "/../app/map/houston.pack");
    RoadMap::new(Pack::decode(&std::fs::read(file).unwrap()).unwrap())
}

#[test]
fn real_crossings_are_where_they_are() {
    let map = houston();
    let downtown = Geo {
        lat: 29.7604,
        lon: -95.3698,
    };
    for (text, lat, lon) in [
        ("Kirby Dr & Westheimer Rd, Houston, TX", 29.7427, -95.4186),
        ("Main St & Texas Ave", 29.7610, -95.3620),
        ("Westheimer Road and Montrose Boulevard", 29.7449, -95.3907),
    ] {
        let at = map
            .crossing(text, downtown)
            .unwrap_or_else(|| panic!("{text} not found"));
        let off = at.metres_to(Geo { lat, lon });
        assert!(off < 400.0, "{text}: {at:?} is {off:.0} m off");
    }
}

#[test]
fn a_street_level_view_is_small_enough_to_draw() {
    let map = houston();
    map.find_names();
    let view = View {
        min: [-1500.0; 2],
        max: [1500.0; 2],
        px_per_m: 0.4,
    };
    for class in Class::ALL {
        let quads: Vec<_> = map
            .cells_in(class, &view)
            .into_iter()
            .map(|c| map.ribbon(c).indices.len() / 6)
            .collect();
        assert!(!quads.is_empty(), "{class:?}");
        assert!(quads.iter().all(|q| *q < 120_000), "{class:?}: {quads:?}");
    }
    let start = std::time::Instant::now();
    let names = map.labels(&view, 0.3, &Class::ALL, 60, &[]);
    println!("{} names in {:?}", names.len(), start.elapsed());
    assert!(names.len() > 10);
    assert_eq!(map.labels(&view, 0.3, &Class::ALL, 60, &names), names);
}

#[test]
fn a_freeway_is_named_from_far_out() {
    let map = houston();
    map.find_names();
    for px_per_m in [0.012, 0.027, 0.06] {
        let half = [320.0 / px_per_m, 210.0 / px_per_m];
        let view = View {
            min: half.map(|h: f32| -h),
            max: half,
            px_per_m,
        };
        let names = map.labels(&view, 0.0, &[Class::Freeway, Class::Primary], 60, &[]);
        assert!(names.len() >= 3, "{px_per_m}: {names:?}");
    }
}

/// Points every 20 m along the roads of a view, each held against what is drawn.
#[test]
fn every_road_in_view_is_drawn() {
    let map = houston();
    let mut missing = 0.0;
    let mut whole = 0.0;
    for i in 0..60 {
        let turn = i as f32 * 2.4;
        let far = 700.0 * (i as f32 + 1.0).sqrt() * 5.0;
        let c = [far * turn.cos(), far * turn.sin()];
        let view = View {
            min: [c[0] - 370.0, c[1] - 245.0],
            max: [c[0] + 370.0, c[1] + 245.0],
            px_per_m: 1.6,
        };
        let mut drawn = std::collections::HashSet::new();
        for class in Class::ALL {
            for cell in map.cells_in(class, &view) {
                for q in map.ribbon(cell).points.chunks(4) {
                    drawn.insert([q[0], q[2]].map(|p| p.map(f32::to_bits)));
                }
            }
        }
        for road in &map.pack().roads {
            for w in road.points.windows(2) {
                let len = (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]);
                let steps = (len / 20.0).ceil().max(1.0);
                let seen = (0..=steps as usize)
                    .map(|s| s as f32 / steps)
                    .map(|t| [0, 1].map(|k| w[0][k] + (w[1][k] - w[0][k]) * t))
                    .filter(|p| (0..2).all(|k| p[k] >= view.min[k] && p[k] <= view.max[k]))
                    .count() as f32
                    * 20.0;
                whole += seen;
                if !drawn.contains(&[w[0], w[1]].map(|p| p.map(f32::to_bits))) {
                    missing += seen;
                }
            }
        }
    }
    println!("{missing:.0} of {whole:.0} m missing");
    assert_eq!(missing, 0.0, "of {whole} m on screen");
}
