//! `docs/battledb` as a `BattleRegistry`: how a war's squad goes about a fight
//! under each stance a commander can give it.
//!
//! One row per file, in ref order, read as `statusdb` reads its rows. A row's
//! `row` says which kind it is: a `stance`, or one of the single rows such as
//! `march`.

use kbve_proto::kbve::battle::v1::{
    ArmyRule, BattleRegistry, BeatRule, ColumnRule, DrillRule, ForecastRule, HeartRule, LineRule,
    MarchRule, OutpostRule, OutriderRule, PartyRule, SightRule, SquadStanceKind, SquadStanceRule,
    WedgeRule,
};

use crate::front::Front;
use crate::spelldb::{coded, ulid};
use crate::{Fault, meta, rows};

/// Reads every row in `docs/battledb` into a registry.
pub fn read(table: &std::path::Path) -> Result<BattleRegistry, Fault> {
    let mut stances = Vec::new();
    let mut march = None;
    let mut heart = None;
    let mut sight = None;
    let mut party = None;
    let mut wedge = None;
    let mut line = None;
    let mut column = None;
    let mut drill = None;
    let mut forecast = None;
    let mut beat = None;
    let mut army = None;
    let mut outrider = None;
    let mut outpost = None;
    for (name, text) in rows(table)? {
        let row = Front::parse(&text);
        if row.flag("drafted") == Some(true) {
            continue;
        }
        match row.get("row") {
            Some("stance") => stances.push(read_row(&name, &row)?),
            Some("march") if march.is_none() => march = Some(read_march(&name, &row)?),
            Some("heart") if heart.is_none() => heart = Some(read_heart(&name, &row)?),
            Some("sight") if sight.is_none() => sight = Some(read_sight(&name, &row)?),
            Some("party") if party.is_none() => party = Some(read_party(&name, &row)?),
            Some("wedge") if wedge.is_none() => wedge = Some(read_wedge(&name, &row)?),
            Some("outrider") if outrider.is_none() => {
                outrider = Some(read_outrider(&name, &row)?);
            }
            Some("line") if line.is_none() => line = Some(read_line(&name, &row)?),
            Some("column") if column.is_none() => column = Some(read_column(&name, &row)?),
            Some("drill") if drill.is_none() => drill = Some(read_drill(&name, &row)?),
            Some("forecast") if forecast.is_none() => forecast = Some(read_forecast(&name, &row)?),
            Some("beat") if beat.is_none() => beat = Some(read_beat(&name, &row)?),
            Some("army") if army.is_none() => army = Some(read_army(&name, &row)?),
            Some("outpost") if outpost.is_none() => outpost = Some(read_outpost(&name, &row)?),
            Some(
                kind @ ("march" | "heart" | "sight" | "party" | "wedge" | "line" | "column"
                | "drill" | "forecast" | "beat" | "army" | "outrider" | "outpost"),
            ) => {
                return Err(Fault::Malformed(
                    name,
                    "row".into(),
                    format!("a second {kind} row"),
                ));
            }
            Some(other) => {
                return Err(Fault::Malformed(
                    name,
                    "row".into(),
                    format!("{other} is no kind of battle row"),
                ));
            }
            None => return Err(Fault::Missing(name, "row".into())),
        }
    }
    stances.sort_by(|a, b| a.r#ref.cmp(&b.r#ref));
    Ok(BattleRegistry {
        meta: Some(meta("docs/battledb")),
        stances,
        march,
        heart,
        sight,
        party,
        wedge,
        line,
        column,
        drill,
        forecast,
        beat,
        army,
        outrider,
        outpost,
    })
}

/// The outpost row.
pub fn read_outpost(name: &str, row: &Front) -> Result<OutpostRule, Fault> {
    let single = Single { name, row };
    let malformed = |key: &str, why: String| Fault::Malformed(name.to_string(), key.into(), why);
    let count = row
        .int("count")
        .ok_or_else(|| Fault::Missing(name.to_string(), "count".into()))?;
    // Fewer than two is a side with nothing to lose but its last, and an
    // outpost is numbered in a byte across both sides.
    let count = match u32::try_from(count) {
        Ok(count @ 2..=127) => count,
        _ => {
            return Err(malformed(
                "count",
                format!("{count} is not a side's outposts"),
            ));
        }
    };
    let takes = row
        .float("takes")
        .ok_or_else(|| Fault::Missing(name.to_string(), "takes".into()))?;
    // Taken in no time, an outpost changes hands as a foe walks past it.
    if !(takes.is_finite() && takes > 0.0) {
        return Err(malformed("takes", format!("{takes} is not a wait")));
    }
    Ok(OutpostRule {
        r#ref: single.slug()?,
        id: Some(ulid(name, &single.want("id")?)?),
        name: single.want("name")?,
        description: row.get("description").map(str::to_string),
        count,
        radius: single.pixels("radius", "an outpost nobody can stand in")?,
        takes: takes as f32,
    })
}

/// The beat row.
pub fn read_beat(name: &str, row: &Front) -> Result<BeatRule, Fault> {
    let want = |key: &str| -> Result<String, Fault> {
        row.get(key)
            .map(str::to_string)
            .ok_or_else(|| Fault::Missing(name.to_string(), key.to_string()))
    };
    let malformed =
        |key: &str, why: String| Fault::Malformed(name.to_string(), key.to_string(), why);
    let count = |key: &str| -> Result<u32, Fault> {
        let said = row
            .int(key)
            .ok_or_else(|| Fault::Missing(name.to_string(), key.to_string()))?;
        u32::try_from(said).map_err(|_| malformed(key, format!("{said} is not a count")))
    };
    let slug = want("ref")?;
    if slug != name {
        return Err(Fault::Misfiled(name.to_string(), slug));
    }
    let stops = count("stops")?;
    // A route goes round at least three stops, or it has no round to keep.
    if stops < 3 {
        return Err(malformed(
            "stops",
            format!("{stops} is too few for a round"),
        ));
    }
    let answers = count("answers")?;
    // A crossing nobody answers is a border nobody keeps.
    if answers == 0 {
        return Err(malformed("answers", "nobody answers a crossing".into()));
    }
    let looks = row
        .float("looks")
        .ok_or_else(|| Fault::Missing(name.to_string(), "looks".into()))?;
    if !(looks.is_finite() && looks > 0.0) {
        return Err(malformed("looks", format!("{looks} is not a wait")));
    }
    let stays = row
        .float("stays")
        .ok_or_else(|| Fault::Missing(name.to_string(), "stays".into()))?;
    if !(stays.is_finite() && stays >= 0.0) {
        return Err(malformed("stays", format!("{stays} is not a wait")));
    }
    Ok(BeatRule {
        id: Some(ulid(name, &want("id")?)?),
        r#ref: slug,
        name: want("name")?,
        description: row.get("description").map(str::to_string),
        stops,
        band: count("band")?,
        answers,
        looks: looks as f32,
        stays: stays as f32,
    })
}

/// The forecast row.
pub fn read_forecast(name: &str, row: &Front) -> Result<ForecastRule, Fault> {
    let want = |key: &str| -> Result<String, Fault> {
        row.get(key)
            .map(str::to_string)
            .ok_or_else(|| Fault::Missing(name.to_string(), key.to_string()))
    };
    let malformed =
        |key: &str, why: String| Fault::Malformed(name.to_string(), key.to_string(), why);
    let share = |key: &str| -> Result<f32, Fault> {
        let said = row
            .float(key)
            .ok_or_else(|| Fault::Missing(name.to_string(), key.to_string()))?;
        match said.is_finite() && said >= 0.0 {
            true => Ok(said as f32),
            false => Err(malformed(key, format!("{said} is not a weight"))),
        }
    };
    let slug = want("ref")?;
    if slug != name {
        return Err(Fault::Misfiled(name.to_string(), slug));
    }
    let spell = share("spell")?;
    // A spell of nothing rolls a new weather every instant of the clock.
    if spell <= 0.0 {
        return Err(malformed("spell", "a weather that never holds".into()));
    }
    let (clear, overcast, rain, fog) = (
        share("clear")?,
        share("overcast")?,
        share("rain")?,
        share("fog")?,
    );
    if clear + overcast + rain + fog <= 0.0 {
        return Err(malformed("clear", "no weather is ever rolled".into()));
    }
    Ok(ForecastRule {
        id: Some(ulid(name, &want("id")?)?),
        r#ref: slug,
        name: want("name")?,
        description: row.get("description").map(str::to_string),
        spell,
        clear,
        overcast,
        rain,
        fog,
    })
}

/// The ref, id, name and description every single row carries, and its
/// distance `key` in world pixels, of which nought is refused as `nought`.
struct Single<'a> {
    name: &'a str,
    row: &'a Front,
}

impl Single<'_> {
    fn want(&self, key: &str) -> Result<String, Fault> {
        self.row
            .get(key)
            .map(str::to_string)
            .ok_or_else(|| Fault::Missing(self.name.to_string(), key.to_string()))
    }

    fn slug(&self) -> Result<String, Fault> {
        let slug = self.want("ref")?;
        match slug == self.name {
            true => Ok(slug),
            false => Err(Fault::Misfiled(self.name.to_string(), slug)),
        }
    }

    fn pixels(&self, key: &str, nought: &str) -> Result<u32, Fault> {
        let malformed = |why: String| Fault::Malformed(self.name.to_string(), key.to_string(), why);
        let said = self
            .row
            .int(key)
            .ok_or_else(|| Fault::Missing(self.name.to_string(), key.to_string()))?;
        match u32::try_from(said) {
            Ok(0) => Err(malformed(nought.into())),
            Ok(said) => Ok(said),
            Err(_) => Err(malformed(format!("{said} is not a distance"))),
        }
    }
}

/// The line row.
pub fn read_line(name: &str, row: &Front) -> Result<LineRule, Fault> {
    let single = Single { name, row };
    Ok(LineRule {
        r#ref: single.slug()?,
        id: Some(ulid(name, &single.want("id")?)?),
        name: single.want("name")?,
        description: row.get("description").map(str::to_string),
        across: single.pixels("across", "squads on one spot are no line")?,
    })
}

/// The column row.
pub fn read_column(name: &str, row: &Front) -> Result<ColumnRule, Fault> {
    let single = Single { name, row };
    Ok(ColumnRule {
        r#ref: single.slug()?,
        id: Some(ulid(name, &single.want("id")?)?),
        name: single.want("name")?,
        description: row.get("description").map(str::to_string),
        along: single.pixels("along", "squads on one spot are no column")?,
    })
}

/// The army row.
pub fn read_army(name: &str, row: &Front) -> Result<ArmyRule, Fault> {
    let single = Single { name, row };
    let count = |key: &str, none: &str| -> Result<u32, Fault> {
        let malformed = |why: String| Fault::Malformed(name.to_string(), key.to_string(), why);
        let said = row
            .int(key)
            .ok_or_else(|| Fault::Missing(name.to_string(), key.to_string()))?;
        match u32::try_from(said) {
            Ok(0) => Err(malformed(none.into())),
            Ok(said) => Ok(said),
            Err(_) => Err(malformed(format!("{said} is not a count"))),
        }
    };
    let squads = count("squads", "a side with no squads has no army")?;
    let generals = count("generals", "squads with no general hear no order")?;
    if !squads.is_multiple_of(generals) {
        return Err(Fault::Malformed(
            name.to_string(),
            "generals".into(),
            format!("{squads} squads do not share out evenly among {generals}"),
        ));
    }
    // A soldier is numbered in a byte across both sides, and a general after
    // the last squad.
    if squads * 2 > u32::from(u8::MAX) || squads + generals > u32::from(u8::MAX) {
        return Err(Fault::Malformed(
            name.to_string(),
            "squads".into(),
            format!("{squads} squads and {generals} generals are past a byte"),
        ));
    }
    Ok(ArmyRule {
        r#ref: single.slug()?,
        id: Some(ulid(name, &single.want("id")?)?),
        name: single.want("name")?,
        description: row.get("description").map(str::to_string),
        squads,
        generals,
    })
}

/// The drill row.
pub fn read_drill(name: &str, row: &Front) -> Result<DrillRule, Fault> {
    let single = Single { name, row };
    Ok(DrillRule {
        r#ref: single.slug()?,
        id: Some(ulid(name, &single.want("id")?)?),
        name: single.want("name")?,
        description: row.get("description").map(str::to_string),
        file: single.pixels("file", "soldiers on one spot stand nowhere")?,
        depth: single.pixels("depth", "two ranks on one line are one")?,
    })
}

/// The wedge row.
pub fn read_wedge(name: &str, row: &Front) -> Result<WedgeRule, Fault> {
    let want = |key: &str| -> Result<String, Fault> {
        row.get(key)
            .map(str::to_string)
            .ok_or_else(|| Fault::Missing(name.to_string(), key.to_string()))
    };
    let malformed =
        |key: &str, why: String| Fault::Malformed(name.to_string(), key.to_string(), why);
    let pixels = |key: &str| -> Result<u32, Fault> {
        let said = row
            .int(key)
            .ok_or_else(|| Fault::Missing(name.to_string(), key.to_string()))?;
        match u32::try_from(said) {
            Ok(0) => Err(malformed(key, "nothing apart is no wedge".into())),
            Ok(said) => Ok(said),
            Err(_) => Err(malformed(key, format!("{said} is not a distance"))),
        }
    };
    let slug = want("ref")?;
    if slug != name {
        return Err(Fault::Misfiled(name.to_string(), slug));
    }
    Ok(WedgeRule {
        id: Some(ulid(name, &want("id")?)?),
        r#ref: slug,
        name: want("name")?,
        description: row.get("description").map(str::to_string),
        across: pixels("across")?,
        back: pixels("back")?,
    })
}

/// The outrider row.
pub fn read_outrider(name: &str, row: &Front) -> Result<OutriderRule, Fault> {
    let want = |key: &str| -> Result<String, Fault> {
        row.get(key)
            .map(str::to_string)
            .ok_or_else(|| Fault::Missing(name.to_string(), key.to_string()))
    };
    let malformed =
        |key: &str, why: String| Fault::Malformed(name.to_string(), key.to_string(), why);
    let count = |key: &str| -> Result<u32, Fault> {
        let said = row
            .int(key)
            .ok_or_else(|| Fault::Missing(name.to_string(), key.to_string()))?;
        u32::try_from(said).map_err(|_| malformed(key, format!("{said} is not a count")))
    };
    let above_nothing = |key: &str| -> Result<f32, Fault> {
        let said = row
            .float(key)
            .ok_or_else(|| Fault::Missing(name.to_string(), key.to_string()))?;
        match said.is_finite() && said > 0.0 {
            true => Ok(said as f32),
            false => Err(malformed(key, format!("{said} is not above nothing"))),
        }
    };
    let slug = want("ref")?;
    if slug != name {
        return Err(Fault::Misfiled(name.to_string(), slug));
    }
    let health = above_nothing("health")?;
    if health > 1.0 {
        return Err(malformed(
            "health",
            format!("{health} is more than a soldier's"),
        ));
    }
    let outnumbers = above_nothing("outnumbers")?;
    if outnumbers <= 1.0 {
        return Err(malformed(
            "outnumbers",
            format!("{outnumbers} to one is not outnumbering"),
        ));
    }
    let weakened = above_nothing("weakened")?;
    if weakened >= 1.0 {
        return Err(malformed(
            "weakened",
            format!("{weakened} of their health is not weakened"),
        ));
    }
    Ok(OutriderRule {
        id: Some(ulid(name, &want("id")?)?),
        r#ref: slug,
        name: want("name")?,
        description: row.get("description").map(str::to_string),
        squads: count("squads")?,
        reach: count("reach")?,
        pace: above_nothing("pace")?,
        health,
        tells_every: above_nothing("tells_every")?,
        heard_for: above_nothing("heard_for")?,
        outnumbers,
        weakened,
        struck_for: above_nothing("struck_for")?,
    })
}

/// Every squad riding out leaves a side nothing to hold its line with.
fn rides_out_of(outrider: &OutriderRule, army: &ArmyRule) -> Result<(), Fault> {
    match outrider.squads < army.squads {
        true => Ok(()),
        false => Err(Fault::Malformed(
            outrider.r#ref.clone(),
            "squads".into(),
            format!(
                "{} of a side's {} squads leaves it no line",
                outrider.squads, army.squads
            ),
        )),
    }
}

/// The party row.
pub fn read_party(name: &str, row: &Front) -> Result<PartyRule, Fault> {
    let want = |key: &str| -> Result<String, Fault> {
        row.get(key)
            .map(str::to_string)
            .ok_or_else(|| Fault::Missing(name.to_string(), key.to_string()))
    };
    let malformed =
        |key: &str, why: String| Fault::Malformed(name.to_string(), key.to_string(), why);
    let pixels = |key: &str| -> Result<u32, Fault> {
        let said = row
            .int(key)
            .ok_or_else(|| Fault::Missing(name.to_string(), key.to_string()))?;
        u32::try_from(said).map_err(|_| malformed(key, format!("{said} is not a distance")))
    };
    let slug = want("ref")?;
    if slug != name {
        return Err(Fault::Misfiled(name.to_string(), slug));
    }
    let joins_in = pixels("joins_in")?;
    let answers_to = pixels("answers_to")?;
    // A foe on the party is one answered from further, never nearer.
    if answers_to < joins_in {
        return Err(malformed(
            "answers_to",
            format!("{answers_to} is nearer than joins_in, {joins_in}"),
        ));
    }
    let stands_down = row
        .float("stands_down")
        .ok_or_else(|| Fault::Missing(name.to_string(), "stands_down".into()))?;
    if !(stands_down.is_finite() && stands_down >= 0.0) {
        return Err(malformed(
            "stands_down",
            format!("{stands_down} is not a wait"),
        ));
    }
    Ok(PartyRule {
        id: Some(ulid(name, &want("id")?)?),
        r#ref: slug,
        name: want("name")?,
        description: row.get("description").map(str::to_string),
        joins_in,
        answers_to,
        lets_go: pixels("lets_go")?,
        assists_within: pixels("assists_within")?,
        stands_down: stands_down as f32,
    })
}

/// The sight row.
pub fn read_sight(name: &str, row: &Front) -> Result<SightRule, Fault> {
    let want = |key: &str| -> Result<String, Fault> {
        row.get(key)
            .map(str::to_string)
            .ok_or_else(|| Fault::Missing(name.to_string(), key.to_string()))
    };
    let pixels = |key: &str| -> Result<u32, Fault> {
        let said = row
            .int(key)
            .ok_or_else(|| Fault::Missing(name.to_string(), key.to_string()))?;
        u32::try_from(said).map_err(|_| {
            Fault::Malformed(
                name.to_string(),
                key.to_string(),
                format!("{said} is not a distance"),
            )
        })
    };
    let slug = want("ref")?;
    if slug != name {
        return Err(Fault::Misfiled(name.to_string(), slug));
    }
    let reach = pixels("reach")?;
    // A side that sees nothing sends its commander nothing of the enemy, ever.
    if reach == 0 {
        return Err(Fault::Malformed(
            name.to_string(),
            "reach".into(),
            "a side sees nothing".into(),
        ));
    }
    Ok(SightRule {
        id: Some(ulid(name, &want("id")?)?),
        r#ref: slug,
        name: want("name")?,
        description: row.get("description").map(str::to_string),
        reach,
        slack: pixels("slack")?,
    })
}

/// The heart row.
pub fn read_heart(name: &str, row: &Front) -> Result<HeartRule, Fault> {
    let want = |key: &str| -> Result<String, Fault> {
        row.get(key)
            .map(str::to_string)
            .ok_or_else(|| Fault::Missing(name.to_string(), key.to_string()))
    };
    let malformed =
        |key: &str, why: String| Fault::Malformed(name.to_string(), key.to_string(), why);
    let share = |key: &str| -> Result<f32, Fault> {
        let said = row
            .float(key)
            .ok_or_else(|| Fault::Missing(name.to_string(), key.to_string()))?;
        match said.is_finite() && said >= 0.0 {
            true => Ok(said as f32),
            false => Err(malformed(key, format!("{said} is not a share"))),
        }
    };
    let slug = want("ref")?;
    if slug != name {
        return Err(Fault::Misfiled(name.to_string(), slug));
    }
    let breaks = share("breaks")?;
    let rallies = share("rallies")?;
    // Rallying at or under the break would break and rally on the same tick.
    if rallies <= breaks || rallies > 1.0 {
        return Err(malformed(
            "rallies",
            format!("{rallies} is not between the break at {breaks} and a whole heart"),
        ));
    }
    Ok(HeartRule {
        id: Some(ulid(name, &want("id")?)?),
        r#ref: slug,
        name: want("name")?,
        description: row.get("description").map(str::to_string),
        loss: share("loss")?,
        rear: share("rear")?,
        mend: share("mend")?,
        calm: share("calm")?,
        breaks,
        rallies,
        yields: share("yields")?,
        steady: match row.int("steady") {
            Some(steady) if steady > 0 && steady <= i64::from(u32::MAX) => steady as u32,
            Some(steady) => return Err(malformed("steady", format!("{steady} is no will"))),
            None => return Err(Fault::Missing(name.to_string(), "steady".into())),
        },
        above: share("above")?,
        scar: share("scar")?,
        held: match share("held")? {
            held if held <= 1.0 => held,
            held => {
                return Err(malformed(
                    "held",
                    format!("{held} is more than a whole drain"),
                ));
            }
        },
        sight: share("sight")?,
        alarm: share("alarm")?,
    })
}

/// The march row.
pub fn read_march(name: &str, row: &Front) -> Result<MarchRule, Fault> {
    let want = |key: &str| -> Result<String, Fault> {
        row.get(key)
            .map(str::to_string)
            .ok_or_else(|| Fault::Missing(name.to_string(), key.to_string()))
    };
    let malformed =
        |key: &str, why: String| Fault::Malformed(name.to_string(), key.to_string(), why);
    let number = |key: &str| -> Result<f32, Fault> {
        let said = row
            .float(key)
            .ok_or_else(|| Fault::Missing(name.to_string(), key.to_string()))?;
        match said.is_finite() && said > 0.0 {
            true => Ok(said as f32),
            false => Err(malformed(key, format!("{said} is not above nothing"))),
        }
    };
    let pixels = |key: &str| -> Result<u32, Fault> {
        let said = row
            .int(key)
            .ok_or_else(|| Fault::Missing(name.to_string(), key.to_string()))?;
        u32::try_from(said).map_err(|_| malformed(key, format!("{said} is not a distance")))
    };
    let slug = want("ref")?;
    if slug != name {
        return Err(Fault::Misfiled(name.to_string(), slug));
    }
    let pace = number("pace")?;
    // At or past a body's walk, a body that fell behind its place never
    // catches it up.
    if pace >= 1.0 {
        return Err(malformed("pace", format!("{pace} is not under a walk")));
    }
    let ready = number("ready")?;
    if ready > 1.0 {
        return Err(malformed(
            "ready",
            format!("{ready} is more than every body"),
        ));
    }
    Ok(MarchRule {
        id: Some(ulid(name, &want("id")?)?),
        r#ref: slug,
        name: want("name")?,
        description: row.get("description").map(str::to_string),
        pace,
        ready,
        waits: number("waits")?,
        near: pixels("near")?,
        shortest: pixels("shortest")?,
        queue: pixels("queue")?,
    })
}

/// One row as a squad stance.
pub fn read_row(name: &str, row: &Front) -> Result<SquadStanceRule, Fault> {
    let want = |key: &str| -> Result<String, Fault> {
        row.get(key)
            .map(str::to_string)
            .ok_or_else(|| Fault::Missing(name.to_string(), key.to_string()))
    };
    let pixels = |key: &str| -> Result<u32, Fault> {
        let said = row
            .int(key)
            .ok_or_else(|| Fault::Missing(name.to_string(), key.to_string()))?;
        u32::try_from(said).map_err(|_| {
            Fault::Malformed(
                name.to_string(),
                key.to_string(),
                format!("{said} is not a distance"),
            )
        })
    };
    let yes = |key: &str| -> Result<bool, Fault> {
        row.flag(key)
            .ok_or_else(|| Fault::Missing(name.to_string(), key.to_string()))
    };
    let slug = want("ref")?;
    if slug != name {
        return Err(Fault::Misfiled(name.to_string(), slug));
    }
    let notice = pixels("notice")?;
    let leash = pixels("leash")?;
    // A foe noticed past the leash is gone for and dropped on the same tick.
    if notice > leash {
        return Err(Fault::Malformed(
            name.to_string(),
            "notice".into(),
            format!("{notice} is past the leash of {leash}"),
        ));
    }

    Ok(SquadStanceRule {
        id: Some(ulid(name, &want("id")?)?),
        r#ref: slug,
        name: want("name")?,
        description: row.get("description").map(str::to_string),
        kind: coded!(
            SquadStanceKind,
            "SQUAD_STANCE_KIND",
            name,
            "kind",
            &want("kind")?
        )?,
        notice,
        leash,
        lets_go: pixels("lets_go")?,
        tends: yes("tends")?,
        returns: yes("returns")?,
    })
}

/// The runtime finds a stance by its kind, so each kind wants exactly one row.
pub fn check(battles: &BattleRegistry) -> Result<(), Fault> {
    for (at, stance) in battles.stances.iter().enumerate() {
        if let Some(first) = battles.stances[..at]
            .iter()
            .find(|earlier| earlier.kind == stance.kind)
        {
            return Err(Fault::Malformed(
                stance.r#ref.clone(),
                "kind".into(),
                format!("is {}'s already", first.r#ref),
            ));
        }
    }
    if battles.march.is_none() {
        return Err(Fault::Missing("docs/battledb".into(), "a march row".into()));
    }
    if battles.heart.is_none() {
        return Err(Fault::Missing("docs/battledb".into(), "a heart row".into()));
    }
    if battles.sight.is_none() {
        return Err(Fault::Missing("docs/battledb".into(), "a sight row".into()));
    }
    if battles.party.is_none() {
        return Err(Fault::Missing("docs/battledb".into(), "a party row".into()));
    }
    if battles.forecast.is_none() {
        return Err(Fault::Missing(
            "docs/battledb".into(),
            "a forecast row".into(),
        ));
    }
    if battles.beat.is_none() {
        return Err(Fault::Missing("docs/battledb".into(), "a beat row".into()));
    }
    if battles.wedge.is_none() {
        return Err(Fault::Missing("docs/battledb".into(), "a wedge row".into()));
    }
    if battles.outpost.is_none() {
        return Err(Fault::Missing(
            "docs/battledb".into(),
            "an outpost row".into(),
        ));
    }
    let Some(outrider) = &battles.outrider else {
        return Err(Fault::Missing(
            "docs/battledb".into(),
            "an outrider row".into(),
        ));
    };
    let Some(army) = &battles.army else {
        return Err(Fault::Missing("docs/battledb".into(), "an army row".into()));
    };
    rides_out_of(outrider, army)?;
    let Some(line) = &battles.line else {
        return Err(Fault::Missing("docs/battledb".into(), "a line row".into()));
    };
    if battles.column.is_none() {
        return Err(Fault::Missing(
            "docs/battledb".into(),
            "a column row".into(),
        ));
    }
    let Some(drill) = &battles.drill else {
        return Err(Fault::Missing("docs/battledb".into(), "a drill row".into()));
    };
    // A rank is a file either side of its point, and squads with less than a
    // squad's width of clear ground between them read as one crowd.
    if line.across < drill.file * 4 {
        return Err(Fault::Malformed(
            line.r#ref.clone(),
            "across".into(),
            format!(
                "{} runs squads of a {} file together",
                line.across, drill.file
            ),
        ));
    }
    for kind in [
        SquadStanceKind::Aggressive,
        SquadStanceKind::Guarding,
        SquadStanceKind::Defensive,
    ] {
        if !battles.stances.iter().any(|row| row.kind() == kind) {
            return Err(Fault::Missing(
                "docs/battledb".into(),
                kind.as_str_name().to_string(),
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn guarding(rest: &str) -> Front {
        Front::parse(&format!(
            "---\nref: guarding\nid: '01KAAWG5VJ0F2W4Y6QZB3RXN8M'\nname: Guarding\n\
             row: stance\nkind: guarding\nlets_go: 48\ntends: true\nreturns: true\n{rest}---\n"
        ))
    }

    #[test]
    fn a_row_reads_its_kind_and_distances() {
        let rule = read_row("guarding", &guarding("notice: 128\nleash: 160\n")).unwrap();
        assert_eq!(rule.kind(), SquadStanceKind::Guarding);
        assert_eq!((rule.notice, rule.leash, rule.lets_go), (128, 160, 48));
        assert!(rule.tends && rule.returns);
    }

    #[test]
    fn a_notice_past_the_leash_is_refused() {
        assert!(matches!(
            read_row("guarding", &guarding("notice: 200\nleash: 160\n")),
            Err(Fault::Malformed(_, field, _)) if field == "notice"
        ));
    }

    fn march(rest: &str) -> Front {
        Front::parse(&format!(
            "---\nref: march\nid: '01M7NZQGEQBHES2S6MQ5H0X67R'\nname: March\n\
             row: march\nready: 0.6\nwaits: 8\nnear: 32\nshortest: 96\nqueue: 8\n{rest}---\n"
        ))
    }

    #[test]
    fn a_march_reads_its_pace_and_patience() {
        let rule = read_march("march", &march("pace: 0.8\n")).unwrap();
        assert_eq!((rule.pace, rule.ready, rule.waits), (0.8, 0.6, 8.0));
        assert_eq!((rule.near, rule.shortest), (32, 96));
    }

    #[test]
    fn a_march_at_a_walk_is_refused() {
        assert!(matches!(
            read_march("march", &march("pace: 1\n")),
            Err(Fault::Malformed(_, field, _)) if field == "pace"
        ));
    }

    #[test]
    fn a_heart_that_rallies_under_its_break_is_refused() {
        let row = Front::parse(
            "---\nref: heart\nid: '01M7NZQGEQBHES2S6MQ5H0X67R'\nname: Heart\nrow: heart\n\
             loss: 1\nrear: 0.05\nmend: 0.02\ncalm: 5\nbreaks: 0.5\nrallies: 0.4\nyields: 0.25\n\
             steady: 8\nabove: 0.02\nscar: 0.1\nheld: 0.5\nsight: 0.8\nalarm: 0.4\n---\n",
        );
        assert!(matches!(
            read_heart("heart", &row),
            Err(Fault::Malformed(_, field, _)) if field == "rallies"
        ));
    }

    #[test]
    fn a_party_that_answers_nearer_than_it_joins_in_is_refused() {
        let row = Front::parse(
            "---\nref: party\nid: '01M7NZQGEQBHES2S6MQ5H0X67R'\nname: Party\nrow: party\n\
             joins_in: 96\nanswers_to: 50\nlets_go: 48\nassists_within: 240\nstands_down: 2\n---\n",
        );
        assert!(matches!(
            read_party("party", &row),
            Err(Fault::Malformed(_, field, _)) if field == "answers_to"
        ));
    }

    fn single(row: &str, rest: &str) -> Front {
        Front::parse(&format!(
            "---\nref: {row}\nid: '01M7NZQGEQBHES2S6MQ5H0X67R'\nname: {row}\nrow: {row}\n{rest}---\n"
        ))
    }

    #[test]
    fn line_column_and_drill_rows_read_their_distances_and_refuse_nought() {
        let line = read_line("line", &single("line", "across: 112\n")).unwrap();
        let column = read_column("column", &single("column", "along: 64\n")).unwrap();
        let drill = read_drill("drill", &single("drill", "file: 24\ndepth: 22\n")).unwrap();
        assert_eq!(
            (line.across, column.along, drill.file, drill.depth),
            (112, 64, 24, 22)
        );
        assert!(matches!(
            read_drill("drill", &single("drill", "file: 0\ndepth: 22\n")),
            Err(Fault::Malformed(_, field, _)) if field == "file"
        ));
        assert!(matches!(
            read_column("column", &single("column", "along: -4\n")),
            Err(Fault::Malformed(_, field, _)) if field == "along"
        ));
    }

    #[test]
    fn an_army_reads_its_squads_and_generals_and_refuses_an_uneven_share() {
        let army = read_army("army", &single("army", "squads: 6\ngenerals: 3\n")).unwrap();
        assert_eq!((army.squads, army.generals), (6, 3));
        for (rest, field) in [
            ("squads: 6\ngenerals: 4\n", "generals"),
            ("squads: 0\ngenerals: 3\n", "squads"),
            ("squads: 6\ngenerals: 0\n", "generals"),
            ("squads: 130\ngenerals: 2\n", "squads"),
        ] {
            assert!(
                matches!(
                    read_army("army", &single("army", rest)),
                    Err(Fault::Malformed(_, said, _)) if said == field
                ),
                "{rest} was let through"
            );
        }
    }

    #[test]
    fn a_line_that_runs_its_squads_together_is_refused() {
        use prost::Message;
        let mut battles = BattleRegistry::decode(crate::BATTLEDB).unwrap();
        assert!(check(&battles).is_ok());
        if let Some(line) = battles.line.as_mut() {
            line.across = 90;
        }
        assert!(matches!(
            check(&battles),
            Err(Fault::Malformed(_, field, _)) if field == "across"
        ));
    }

    fn wedge(rest: &str) -> Front {
        Front::parse(&format!(
            "---\nref: wedge\nid: '01M7NZQGEQBHES2S6MQ5H0X67R'\nname: Wedge\nrow: wedge\n\
             across: 80\n{rest}---\n"
        ))
    }

    const ODDS: &str = "outnumbers: 2\nweakened: 0.5\n";

    fn outrider(rest: &str) -> Front {
        Front::parse(&format!(
            "---\nref: outrider\nid: '01M7NZQGEQBHES2S6MQ5H0X67R'\nname: Outrider\n\
             row: outrider\nreach: 480\npace: 1.5\ntells_every: 10\nheard_for: 20\n\
             struck_for: 3\n{rest}---\n"
        ))
    }

    #[test]
    fn a_wedge_reads_its_steps_and_one_with_no_step_back_is_refused() {
        let rule = read_wedge("wedge", &wedge("back: 48\n")).unwrap();
        assert_eq!((rule.across, rule.back), (80, 48));
        assert!(matches!(
            read_wedge("wedge", &wedge("back: 0\n")),
            Err(Fault::Malformed(_, field, _)) if field == "back"
        ));
    }

    fn forecast(rest: &str) -> Front {
        Front::parse(&format!(
            "---\nref: forecast\nid: '01M7NZQGEQBHES2S6MQ5H0X67R'\nname: Forecast\n\
             row: forecast\nclear: 5\novercast: 3\nrain: 2\n{rest}---\n"
        ))
    }

    #[test]
    fn a_forecast_reads_its_spell_and_weights() {
        let rule = read_forecast("forecast", &forecast("spell: 360\nfog: 1\n")).unwrap();
        assert_eq!(rule.spell, 360.0);
        assert_eq!(
            (rule.clear, rule.overcast, rule.rain, rule.fog),
            (5.0, 3.0, 2.0, 1.0)
        );
    }

    #[test]
    fn a_weather_that_never_holds_is_refused() {
        assert!(matches!(
            read_forecast("forecast", &forecast("spell: 0\nfog: 1\n")),
            Err(Fault::Malformed(_, field, _)) if field == "spell"
        ));
    }

    #[test]
    fn a_beat_too_short_to_go_round_is_refused() {
        let row = Front::parse(
            "---\nref: beat\nid: '01M7NZQGEQBHES2S6MQ5H0X67R'\nname: Beat\nrow: beat\n\
             stops: 2\nband: 48\nanswers: 1\nlooks: 0.5\nstays: 4\n---\n",
        );
        assert!(matches!(
            read_beat("beat", &row),
            Err(Fault::Malformed(_, field, _)) if field == "stops"
        ));
    }

    #[test]
    fn a_border_nobody_answers_is_refused() {
        let row = Front::parse(
            "---\nref: beat\nid: '01M7NZQGEQBHES2S6MQ5H0X67R'\nname: Beat\nrow: beat\n\
             stops: 12\nband: 48\nanswers: 0\nlooks: 0.5\nstays: 4\n---\n",
        );
        assert!(matches!(
            read_beat("beat", &row),
            Err(Fault::Malformed(_, field, _)) if field == "answers"
        ));
    }

    #[test]
    fn an_outrider_reads_its_reach_pace_and_health() {
        let rule = read_outrider(
            "outrider",
            &outrider(&format!("squads: 1\nhealth: 0.5\n{ODDS}")),
        )
        .unwrap();
        assert_eq!((rule.squads, rule.reach), (1, 480));
        assert_eq!((rule.pace, rule.health), (1.5, 0.5));
        assert_eq!((rule.outnumbers, rule.weakened), (2.0, 0.5));
    }

    #[test]
    fn outriders_that_need_no_edge_or_a_whole_foe_weakened_are_refused() {
        let even = outrider("squads: 1\nhealth: 0.5\noutnumbers: 1\nweakened: 0.5\n");
        assert!(matches!(
            read_outrider("outrider", &even),
            Err(Fault::Malformed(_, field, _)) if field == "outnumbers"
        ));
        let whole = outrider("squads: 1\nhealth: 0.5\noutnumbers: 2\nweakened: 1\n");
        assert!(matches!(
            read_outrider("outrider", &whole),
            Err(Fault::Malformed(_, field, _)) if field == "weakened"
        ));
    }

    #[test]
    fn outriders_that_leave_a_side_no_line_or_outlast_a_soldier_are_refused() {
        let army = ArmyRule {
            squads: 6,
            generals: 3,
            ..Default::default()
        };
        let every = read_outrider(
            "outrider",
            &outrider(&format!("squads: 6\nhealth: 0.5\n{ODDS}")),
        )
        .unwrap();
        assert!(matches!(
            rides_out_of(&every, &army),
            Err(Fault::Malformed(_, field, _)) if field == "squads"
        ));
        let one = read_outrider(
            "outrider",
            &outrider(&format!("squads: 1\nhealth: 0.5\n{ODDS}")),
        )
        .unwrap();
        assert!(rides_out_of(&one, &army).is_ok());
        assert!(matches!(
            read_outrider("outrider", &outrider(&format!("squads: 1\nhealth: 1.5\n{ODDS}"))),
            Err(Fault::Malformed(_, field, _)) if field == "health"
        ));
    }

    fn outpost(rest: &str) -> Front {
        Front::parse(&format!(
            "---\nref: outpost\nid: '01M7V990TQY9BA6BM1DD9N3WZE'\nname: Outpost\n\
             row: outpost\n{rest}---\n"
        ))
    }

    #[test]
    fn an_outpost_reads_its_count_radius_and_time_to_take() {
        let rule = read_outpost("outpost", &outpost("count: 3\nradius: 96\ntakes: 10\n")).unwrap();
        assert_eq!((rule.count, rule.radius, rule.takes), (3, 96, 10.0));
        for (rest, field) in [
            ("count: 1\nradius: 96\ntakes: 10\n", "count"),
            ("count: 200\nradius: 96\ntakes: 10\n", "count"),
            ("count: 3\nradius: 0\ntakes: 10\n", "radius"),
            ("count: 3\nradius: 96\ntakes: 0\n", "takes"),
        ] {
            assert!(
                matches!(
                    read_outpost("outpost", &outpost(rest)),
                    Err(Fault::Malformed(_, said, _)) if said == field
                ),
                "{rest} was let through"
            );
        }
        use prost::Message;
        let battles = BattleRegistry::decode(crate::BATTLEDB).unwrap();
        let shipped = battles
            .outpost
            .expect("the shipped table has no outpost row");
        assert_eq!(
            (shipped.count, shipped.radius, shipped.takes),
            (3, 96, 10.0)
        );
    }

    #[test]
    fn a_stance_with_no_row_is_refused() {
        let rule = read_row("guarding", &guarding("notice: 128\nleash: 160\n")).unwrap();
        let battles = BattleRegistry {
            stances: vec![rule],
            ..Default::default()
        };
        assert!(check(&battles).is_err());
    }

    #[test]
    fn two_rows_of_one_kind_are_refused() {
        let rule = read_row("guarding", &guarding("notice: 128\nleash: 160\n")).unwrap();
        let battles = BattleRegistry {
            stances: vec![rule.clone(), rule],
            ..Default::default()
        };
        assert!(check(&battles).is_err());
    }
}
