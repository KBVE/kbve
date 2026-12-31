use psx_sim::zone::{Company, GALLOP, RUN, TICK_HZ};
use psx_sim::{Input, PlayerId, Ride, Valley, Zone};

/// On the road, clear of everything for some metres.
fn road() -> [f32; 3] {
    let v = Valley::baked();
    let (x, z) = (
        17.0 * (-60.0f32 / 61.0).sin() + 11.0 * (-60.0f32 / 33.0 + 1.1).sin(),
        -60.0,
    );
    [x, v.height(x, z), z]
}

fn way(seq: u32, yaw: f32) -> Input {
    Input {
        seq,
        x: yaw.sin(),
        z: yaw.cos(),
        yaw,
        ..Input::default()
    }
}

#[test]
fn a_jump_goes_up_as_high_as_the_games_and_comes_down() {
    let mut zone = Zone::default();
    zone.join(1, road());
    let floor = road()[1];
    let (mut most, mut landed) = (0f32, None);
    for t in 1..60 {
        zone.input(
            1,
            Input {
                seq: t,
                jump: t == 5,
                ..Input::default()
            },
        );
        zone.step();
        let s = zone.state(1).unwrap();
        most = most.max(s.foot[1] - floor);
        if t > 6 && s.rise.is_none() {
            landed.get_or_insert(t);
        }
    }
    assert!((most - 25.0 / 28.0).abs() < 0.03, "{most} m");
    let air = 10.0 / 14.0 * TICK_HZ as f32;
    assert!(
        (landed.unwrap() as f32 - 5.0 - air).abs() < 2.0,
        "{landed:?}"
    );
}

#[test]
fn a_solo_zone_predicts_a_crowded_one_exactly() {
    let (mut solo, mut crowd) = (Zone::default(), Zone::default());
    for id in 1..=30 {
        crowd.join(id, road());
    }
    solo.join(7, road());
    for t in 1..400u32 {
        let of = |id: PlayerId| Input {
            jump: t.is_multiple_of(50),
            ..way(t, id as f32 + (t / 60) as f32)
        };
        for id in 1..=30 {
            crowd.input(id, of(id));
        }
        solo.input(7, of(7));
        solo.step();
        crowd.step();
        assert_eq!(solo.state(7), crowd.state(7), "tick {t}");
    }
}

#[test]
fn replaying_from_a_snapshot_ends_where_the_zone_does() {
    let (mut zone, mut mine) = (Zone::default(), Zone::default());
    zone.join(1, road());
    mine.join(1, road());
    let mut was = None;
    for t in 1..=200u32 {
        let input = Input {
            jump: t == 150,
            ..way(t, (t / 40) as f32)
        };
        zone.input(1, input);
        zone.step();
        if t == 145 {
            was = zone.state(1);
        }
    }
    mine.reset(&was.unwrap());
    for t in 146..=200u32 {
        mine.input(
            1,
            Input {
                jump: t == 150,
                ..way(t, (t / 40) as f32)
            },
        );
        mine.step();
    }
    assert_eq!(mine.state(1), zone.state(1));
}

#[test]
fn a_rider_goes_as_fast_as_a_horse_and_no_faster() {
    let mut zone = Zone::default();
    let [x, y, z] = road();
    zone.join(1, [x, y, z]);
    let ride = |seq: u32, z: f32| Input {
        seq,
        ride: Some(Ride {
            foot: [x, y + 1.0, z],
        }),
        ..Input::default()
    };
    for t in 1..=60u32 {
        zone.input(1, ride(t, z + t as f32 * GALLOP * 0.9 / TICK_HZ as f32));
        zone.step();
    }
    let at = zone.state(1).unwrap();
    assert!(
        at.riding && (at.foot[2] - z - GALLOP * 1.8).abs() < 0.1,
        "{at:?}"
    );
    zone.input(1, ride(61, z + 300.0));
    zone.step();
    assert_eq!(zone.state(1).unwrap().foot[2], at.foot[2]);
}

#[test]
fn numbers_that_are_none_are_dropped() {
    let mut zone = Zone::default();
    zone.join(1, road());
    zone.input(
        1,
        Input {
            x: f32::NAN,
            ..way(1, 0.0)
        },
    );
    zone.input(
        1,
        Input {
            ride: Some(Ride {
                foot: [f32::INFINITY; 3],
            }),
            ..way(2, 0.0)
        },
    );
    zone.step();
    let s = zone.state(1).unwrap();
    assert!(s.ack == 0 && s.foot.iter().all(|v| v.is_finite()));
}

#[test]
fn nobody_walks_out_of_the_world() {
    let mut zone = Zone::default();
    let reach = Valley::baked().reach();
    zone.join(1, [reach - 1.0, 0.0, 0.0]);
    for t in 1..60 {
        zone.input(1, way(t, std::f32::consts::FRAC_PI_2));
        zone.step();
    }
    assert!(zone.state(1).unwrap().foot[0] <= reach);
}

#[test]
fn sending_faster_does_not_walk_faster() {
    let mut zone = Zone::default();
    let from = road();
    zone.join(1, from);
    let (seconds, mut seq) = (5, 0);
    for t in 0..seconds * TICK_HZ {
        for _ in 0..2 {
            seq += 1;
            zone.input(1, way(seq, if t / 30 % 2 == 0 { 0.0 } else { 0.4 }));
        }
        zone.step();
    }
    let to = zone.state(1).unwrap().foot;
    let went = (to[0] - from[0]).hypot(to[2] - from[2]);
    assert!(went < RUN * seconds as f32 * 1.1, "{went} m");
}

#[test]
fn one_put_beside_the_inns_counter_is_not_lifted_onto_it() {
    // Close by its corner, where the game's own feet can stand.
    let at = [4.006, 3.207, 94.876];
    let mut zone = Zone::default();
    zone.join(1, at);
    for seq in 1..90 {
        let ride = (seq == 40).then_some(Ride { foot: at });
        zone.input(
            1,
            Input {
                seq,
                ride,
                ..Input::default()
            },
        );
        zone.step();
        let [x, y, z] = zone.state(1).unwrap().foot;
        assert!(y < at[1] + 0.5, "{seq}: {y}");
        assert!((x - at[0]).hypot(z - at[2]) < 0.7, "{seq}: {x} {z}");
    }
}

#[test]
fn a_player_by_the_den_is_bitten_and_can_kill_what_bites_them() {
    let mut zone = Zone::peopled();
    zone.join(1, [16.0, 0.0, -53.0]);
    zone.join(2, [13.0, 0.0, 40.0]);
    let mut bites = Vec::new();
    for _ in 0..300 {
        zone.step();
        bites.extend(zone.bites());
    }
    assert!(bites.iter().all(|b| b.who.player == 1) && bites.len() > 2);
    let by = bites[0].by;
    assert!(!zone.strike(2, by, 99.0, true), "from too far off");
    assert!(zone.strike(1, by, 99.0, true) && zone.strike(1, by, 99.0, true));
    assert!(!zone.strike(1, by, 1.0, true), "it is dead");
    let left = |zone: &mut Zone| zone.creatures().iter().find(|c| c.id == by).unwrap().left;
    assert_eq!(left(&mut zone), 0.0);
    zone.bites();
    for _ in 0..300 {
        zone.step();
    }
    assert!(zone.bites().iter().all(|b| b.by != by));
}

#[test]
fn an_ally_is_bitten_on_the_ground_and_not_on_a_floor_over_it() {
    let [x, z] = [16.0, -53.0];
    let ground = psx_sim::ground::Valley::baked().height(x, z);
    for (up, bitten) in [(0.0, true), (3.4, false)] {
        let mut zone = Zone::peopled();
        zone.join(1, [x, 0.0, z]);
        let company = Company {
            down: true,
            allies: vec![(7, [x, ground + up, z])],
        };
        zone.company(1, company);
        let mut bites = Vec::new();
        for _ in 0..300 {
            zone.step();
            bites.extend(zone.bites());
        }
        assert_eq!(!bites.is_empty(), bitten, "{up} m up");
        assert!(bites.iter().all(|b| b.who.ally == Some(7)));
    }
}

#[test]
fn a_zone_that_only_predicts_has_no_creatures() {
    let mut zone = Zone::default();
    zone.join(1, [16.0, 0.0, -53.0]);
    zone.step();
    assert!(zone.creatures().is_empty() && zone.bites().is_empty());
}
