//! Streets kept whole: OpenStreetMap often calls the middle of a main road a
//! lesser one, and the lesser classes are hidden from far out.

use std::collections::{HashMap, HashSet};

use crate::pack::{Class, Road};

type Node = [i32; 2];

fn ends(r: &Road) -> [Node; 2] {
    [r.points.first(), r.points.last()]
        .map(|p| p.map_or([0; 2], |p| p.map(|v| (v * 2.0).round() as i32)))
}

/// Raises each lesser stretch between two parts of the same named road to the
/// lesser class of the two. Never to a freeway: a frontage road has its name.
/// Returns how many roads were raised.
pub fn bridge(roads: &mut [Road]) -> usize {
    let mut raised = 0;
    let mut at: HashMap<(u32, Node), Vec<usize>> = HashMap::new();
    for (i, r) in roads.iter().enumerate().filter(|(_, r)| r.name != 0) {
        for n in ends(r) {
            at.entry((r.name, n)).or_default().push(i);
        }
    }
    for from in [Class::Secondary, Class::Minor, Class::Street] {
        let mut seen = vec![false; roads.len()];
        for start in 0..roads.len() {
            if roads[start].name == 0 || roads[start].class < from || seen[start] {
                continue;
            }
            seen[start] = true;
            let (mut stretch, mut next) = (vec![start], 0);
            let mut meets: HashSet<Node> = HashSet::new();
            let mut to = Class::Primary;
            while let Some(&i) = stretch.get(next) {
                next += 1;
                for n in ends(&roads[i]) {
                    for &j in &at[&(roads[i].name, n)] {
                        let class = roads[j].class;
                        if class == Class::Freeway {
                            continue;
                        }
                        if class < from {
                            meets.insert(n);
                            to = to.max(class);
                        } else if !std::mem::replace(&mut seen[j], true) {
                            stretch.push(j);
                        }
                    }
                }
            }
            if meets.len() > 1 {
                raised += stretch.len();
                for i in stretch {
                    roads[i].class = to;
                }
            }
        }
    }
    raised
}

#[cfg(test)]
mod tests {
    use super::*;

    fn road(class: Class, name: u32, from: f32, to: f32) -> Road {
        Road {
            class,
            name,
            points: vec![[from, 0.0], [to, 0.0]],
        }
    }

    #[test]
    fn a_main_road_has_no_hole_and_its_tail_stays_minor() {
        let mut roads = [
            road(Class::Primary, 1, 0.0, 10.0),
            road(Class::Minor, 1, 10.0, 20.0),
            road(Class::Street, 1, 20.0, 30.0),
            road(Class::Secondary, 1, 30.0, 40.0),
            road(Class::Street, 1, 40.0, 50.0),
            road(Class::Street, 2, 10.0, 30.0),
        ];
        assert_eq!(bridge(&mut roads), 2);
        let classes = roads.map(|r| r.class);
        use Class::*;
        assert_eq!(
            classes,
            [Primary, Secondary, Secondary, Secondary, Street, Street]
        );
    }

    #[test]
    fn a_frontage_road_is_no_freeway() {
        let mut roads = [
            road(Class::Freeway, 1, 0.0, 10.0),
            road(Class::Secondary, 1, 10.0, 20.0),
            road(Class::Freeway, 1, 20.0, 30.0),
        ];
        assert_eq!(bridge(&mut roads), 0);
    }
}
