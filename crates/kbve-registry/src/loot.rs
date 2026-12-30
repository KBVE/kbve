//! Rolling an npcdb row's `loot`, one rule for every game that drops from it.

use kbve_proto::kbve::npc::v1::LootTable;

/// What one body drops: items by the table's `item_ref`, and its coin.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Drops<'a> {
    pub items: Vec<(&'a str, u32)>,
    pub gold: u32,
}

/// Rolls `table` once. Each entry is kept as `roll()` falls under its rate and
/// a second roll picks its count between its least and most; no more entries
/// than `max_drops`; entries missed are made up to `guaranteed_drops`, the
/// likeliest first, within `max_drops`; coin last, between `gold_min` and
/// `gold_max`. `roll` gives a number in `0..1`.
pub fn roll(table: &LootTable, mut roll: impl FnMut() -> f32) -> Drops<'_> {
    let most = table
        .max_drops
        .map_or(usize::MAX, |most| most.max(0) as usize);
    let mut drops = Drops::default();
    let mut missed = Vec::new();
    for entry in &table.entries {
        if drops.items.len() >= most {
            break;
        }
        if roll() >= entry.drop_rate {
            missed.push(entry);
            continue;
        }
        let count = between(entry.min_quantity, entry.max_quantity, roll());
        if count > 0 {
            drops.items.push((entry.item_ref.as_str(), count));
        }
    }
    let least = table
        .guaranteed_drops
        .map_or(0, |least| least.max(0) as usize)
        .min(most);
    missed.sort_by(|a, b| b.drop_rate.total_cmp(&a.drop_rate));
    for entry in missed {
        if drops.items.len() >= least {
            break;
        }
        let count = between(entry.min_quantity.max(1), entry.max_quantity, roll());
        drops.items.push((entry.item_ref.as_str(), count));
    }
    if let Some(most) = table.gold_max {
        drops.gold = between(table.gold_min.unwrap_or(0), most, roll());
    }
    drops
}

fn between(least: i32, most: i32, at: f32) -> u32 {
    let least = least.max(0);
    let most = most.max(least);
    let span = (most - least + 1) as f32;
    (least + ((at * span) as i32).clamp(0, most - least)) as u32
}

#[cfg(test)]
mod tests {
    use super::*;
    use kbve_proto::kbve::npc::v1::LootEntry;

    fn entry(item: &str, rate: f32, least: i32, most: i32) -> LootEntry {
        LootEntry {
            item_ref: item.to_string(),
            min_quantity: least,
            max_quantity: most,
            drop_rate: rate,
            ..Default::default()
        }
    }

    fn table() -> LootTable {
        LootTable {
            entries: vec![
                entry("scrap", 0.8, 1, 4),
                entry("cell", 0.3, 1, 1),
                entry("chip", 0.05, 1, 2),
            ],
            max_drops: Some(2),
            gold_min: Some(5),
            gold_max: Some(10),
            ..Default::default()
        }
    }

    struct Lcg(u64);
    impl Lcg {
        fn next(&mut self) -> f32 {
            self.0 = self
                .0
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (self.0 >> 40) as f32 / (1u64 << 24) as f32
        }
    }

    #[test]
    fn the_lowest_roll_keeps_up_to_max_drops_and_the_highest_none() {
        let table = table();
        let low = roll(&table, || 0.0);
        assert_eq!(low.items, vec![("scrap", 1), ("cell", 1)]);
        assert_eq!(low.gold, 5);
        let high = roll(&table, || 0.999);
        assert!(high.items.is_empty());
        assert_eq!(high.gold, 10);
    }

    #[test]
    fn many_rolls_keep_each_entry_at_its_rate() {
        let mut table = table();
        table.max_drops = None;
        let mut rng = Lcg(7);
        let times = 20_000;
        let mut kept = [0u32; 3];
        for _ in 0..times {
            let drops = roll(&table, || rng.next());
            for (n, item) in ["scrap", "cell", "chip"].iter().enumerate() {
                if drops.items.iter().any(|(it, _)| it == item) {
                    kept[n] += 1;
                }
            }
            for (item, count) in &drops.items {
                let e = table.entries.iter().find(|e| e.item_ref == *item).unwrap();
                assert!((e.min_quantity as u32..=e.max_quantity as u32).contains(count));
            }
            assert!((5..=10).contains(&drops.gold));
        }
        for (n, e) in table.entries.iter().enumerate() {
            let rate = kept[n] as f32 / times as f32;
            assert!(
                (rate - e.drop_rate).abs() < 0.02,
                "{} at {rate}",
                e.item_ref
            );
        }
    }

    #[test]
    fn guaranteed_drops_fill_the_likeliest_missed_within_max_drops() {
        let mut table = table();
        table.guaranteed_drops = Some(1);
        let drops = roll(&table, || 0.999);
        assert_eq!(drops.items, vec![("scrap", 4)]);
        table.guaranteed_drops = Some(5);
        assert_eq!(roll(&table, || 0.999).items.len(), 2);
    }

    #[test]
    fn a_rate_of_one_always_drops() {
        let table = LootTable {
            entries: vec![entry("datamind-matrix", 1.0, 1, 1)],
            ..Default::default()
        };
        assert_eq!(roll(&table, || 0.999).items, vec![("datamind-matrix", 1)]);
    }
}
