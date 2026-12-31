use bevy_dungeon::content::{self, TileVisibility};
use bevy_dungeon::types::{
    self, ClassType, ClassTypeExt, Direction, GameAction, GamePhase, MapPos, RoomType, SessionState,
};
use bevy_dungeon::{PlayerId, dice, logic, skills, start_solo};

use super::dungeon::{Actor, Frame, Status, draw_frame, draw_status, status_height};
use super::map::{self, Cell, Grid, Links};
use super::text::Rng;
use super::text::strip_markup;
use super::{Flow, Game};
use crate::bbs::door::DoorContext;
use crate::bbs::render::{Ink, Screen, truncate, wrap_lines};

const LOG_KEPT: usize = 12;
const MAP_SPAN: i16 = 4;
const INDENT: &str = "    ";
/// Pack descriptions are written for a Discord embed; on a terminal two lines
/// say what the thing is without one item filling the screen.
const DETAIL_LINES: usize = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum View {
    Play,
    Map,
    Items,
    Gear,
    Shop,
    Craft,
}

/// What a key on the board does: hand something to the rules engine, or start
/// a fresh run once this one is over.
#[derive(Debug, Clone)]
enum Act {
    Do(GameAction),
    Restart,
}

/// One line of the pack.
#[derive(Clone)]
struct Carried {
    key: Option<char>,
    label: String,
    detail: Option<String>,
    action: Option<GameAction>,
}

/// One line of the merchant's stall, on either side of the counter.
struct Offer {
    key: Option<char>,
    label: String,
    id: String,
}

/// Hands out single-key labels and stops rather than wrapping past the end of
/// its run, so a long list is partly keyed instead of double-keyed.
struct KeyRun {
    next: Option<char>,
    last: char,
    reserved: &'static [char],
}

/// One side of the stall: each option's hotkey and its rendered label.
#[cfg(test)]
type StallLabels = Vec<(Option<char>, String)>;

impl KeyRun {
    fn digits() -> Self {
        Self {
            next: Some('1'),
            last: '9',
            reserved: &[],
        }
    }

    /// Sell keys. `B` opens and closes the stall and `Q` leaves it, so neither
    /// can also name a row.
    fn letters() -> Self {
        Self {
            next: Some('A'),
            last: 'K',
            reserved: &['B', 'Q'],
        }
    }

    fn next(&mut self) -> Option<char> {
        loop {
            let this = self.next?;
            self.next = if this == self.last {
                None
            } else {
                char::from_u32(this as u32 + 1)
            };
            if !self.reserved.contains(&this) {
                return Some(this);
            }
        }
    }
}

/// One list row: keyed if the caller can act on it, dimmed and indented if it
/// is only there to be read.
fn draw_row(screen: &mut Screen, key: Option<char>, label: &str, detail: Option<&str>) {
    let width = screen.width.saturating_sub(1);
    match key {
        Some(key) => screen.item(key, label),
        None => screen
            .ink(Ink::Dim)
            .line(&format!("{INDENT}{label}"))
            .reset(),
    };
    if let Some(detail) = detail {
        screen.ink(Ink::Dim);
        let lines = wrap_lines(&strip_markup(detail), width - INDENT.len());
        let cut = lines.iter().filter(|l| !l.is_empty()).count() > DETAIL_LINES;
        for (i, line) in lines
            .iter()
            .filter(|l| !l.is_empty())
            .take(DETAIL_LINES)
            .enumerate()
        {
            if cut && i + 1 == DETAIL_LINES {
                let room = width.saturating_sub(INDENT.len() + 3);
                screen.line(&format!("{INDENT}{}...", truncate(line, room)));
            } else {
                screen.line(&format!("{INDENT}{line}"));
            }
        }
        screen.reset();
    }
}

fn slot_name(slot: &bevy_dungeon::types::EquipSlot) -> &'static str {
    use bevy_dungeon::types::EquipSlot;
    match slot {
        EquipSlot::Weapon => "weapon",
        EquipSlot::Armor => "armor",
    }
}

/// A one-line reminder of what a piece of gear is worth wearing for.
fn gear_summary(gear: &bevy_dungeon::types::GearDef) -> String {
    let mut parts = Vec::new();
    if gear.bonus_damage != 0 {
        parts.push(format!("{:+} damage", gear.bonus_damage));
    }
    if gear.bonus_armor != 0 {
        parts.push(format!("{:+} armor", gear.bonus_armor));
    }
    if gear.bonus_hp != 0 {
        parts.push(format!("{:+} HP", gear.bonus_hp));
    }
    if parts.is_empty() {
        "Wearable.".to_owned()
    } else {
        format!("Wear for {}.", parts.join(", "))
    }
}

/// A dungeon run on the board, driven by the same `bevy_dungeon` rules the
/// Discord bot uses. Nothing is persisted yet: the run ends with the call.
pub struct Run {
    state: SessionState,
    actor: PlayerId,
    view: View,
    notice: Option<String>,
    guest: bool,
    rng: Rng,
}

impl Run {
    pub fn new(mut rng: Rng, ctx: &DoorContext) -> Self {
        let actor = PlayerId::new(rng.next_u64() | 1);
        let class = match rng.below(3) {
            0 => ClassType::Warrior,
            1 => ClassType::Rogue,
            _ => ClassType::Cleric,
        };
        let state = dice::seeded(rng.next_u64(), || start_solo(actor, &ctx.handle, class));
        Self {
            state,
            actor,
            view: View::Play,
            notice: None,
            guest: !ctx.authed(),
            rng,
        }
    }

    #[cfg(test)]
    pub fn phase(&self) -> GamePhase {
        self.state.phase.clone()
    }

    #[cfg(test)]
    pub fn hp(&self) -> i32 {
        self.state.player(self.actor).hp
    }

    #[cfg(test)]
    pub fn keys(&self) -> Vec<char> {
        self.actions().into_iter().map(|(k, _, _)| k).collect()
    }

    #[cfg(test)]
    pub fn pack_keys(&self) -> Vec<char> {
        self.items().into_iter().filter_map(|c| c.key).collect()
    }

    #[cfg(test)]
    pub fn wearable_keys(&self) -> Vec<char> {
        self.wearable().into_iter().filter_map(|c| c.key).collect()
    }

    #[cfg(test)]
    pub fn worn_keys(&self) -> Vec<char> {
        self.worn().into_iter().filter_map(|c| c.key).collect()
    }

    #[cfg(test)]
    pub fn worn_labels(&self) -> Vec<String> {
        self.worn().into_iter().map(|c| c.label).collect()
    }

    #[cfg(test)]
    pub fn pack(&self) -> Vec<String> {
        self.items().into_iter().map(|c| c.label).collect()
    }

    #[cfg(test)]
    pub fn stall_labels(&self) -> (StallLabels, StallLabels) {
        let (buy, sell) = self.stall();
        (
            buy.into_iter().map(|o| (o.key, o.label)).collect(),
            sell.into_iter().map(|o| (o.key, o.label)).collect(),
        )
    }

    #[cfg(test)]
    pub fn gold(&self) -> i32 {
        self.state.player(self.actor).gold
    }

    #[cfg(test)]
    pub fn give(&mut self, item_ref: &str, qty: u32) {
        let actor = self.actor;
        types::inv_add_qty(&mut self.state.player_mut(actor).inventory, item_ref, qty);
    }

    #[cfg(test)]
    pub fn recipe_keys(&self) -> Vec<char> {
        self.recipes().into_iter().filter_map(|r| r.key).collect()
    }

    #[cfg(test)]
    pub fn log(&self) -> Vec<String> {
        self.state.log.clone()
    }

    #[cfg(test)]
    pub fn notice(&self) -> Option<&str> {
        self.notice.as_deref()
    }

    /// Hand an action to the rules engine.
    ///
    /// `apply_action` already folds its own log lines into `session.log`, so
    /// the board must not append them a second time — doing so printed every
    /// line twice.
    fn act(&mut self, action: GameAction) {
        let outcome = dice::seeded(self.rng.next_u64(), || {
            logic::apply_action(&mut self.state, action, self.actor)
        });
        match outcome {
            Ok(_) => self.notice = None,
            Err(reason) => self.notice = Some(reason),
        }
        let len = self.state.log.len();
        if len > LOG_KEPT {
            self.state.log.drain(..len - LOG_KEPT);
        }
    }

    /// Exits belong to the map tile, not the room description.
    fn exits(&self) -> Vec<Direction> {
        self.state
            .map
            .tiles
            .get(&self.state.map.position)
            .map(|t| t.exits.clone())
            .unwrap_or_default()
    }

    /// What the caller is wearing right now, keyed to take it back off.
    fn worn(&self) -> Vec<Carried> {
        let me = self.state.player(self.actor);
        [
            ('W', "weapon", me.weapon.as_deref()),
            ('A', "armor", me.armor_gear.as_deref()),
        ]
        .into_iter()
        .filter_map(|(key, slot, equipped)| {
            let gear_id = equipped?;
            let gear = content::find_gear(gear_id);
            let name = gear.map(|g| g.name).unwrap_or(gear_id);
            Some(Carried {
                key: Some(key),
                label: format!("{name} ({slot})"),
                detail: gear.map(gear_summary),
                action: Some(GameAction::Unequip(slot.to_owned())),
            })
        })
        .collect()
    }

    /// The two slots as the bench draws them, worn or bare. An empty slot is
    /// still a row: a caller who owns nothing for it should see the gap rather
    /// than wonder whether the board forgot to list it.
    fn slots(&self) -> Vec<(char, &'static str, Option<Carried>)> {
        let worn = self.worn();
        [('W', "weapon"), ('A', "armor")]
            .into_iter()
            .map(|(key, slot)| {
                let row = worn.iter().find(|c| c.key == Some(key)).cloned();
                (key, slot, row)
            })
            .collect()
    }

    /// Carried gear, keyed to put on. Anything already worn is in the slot
    /// above rather than in this list — the engine moved it out of the pack.
    fn wearable(&self) -> Vec<Carried> {
        let mut key = KeyRun::digits();
        types::inv_to_legacy(&self.state.player(self.actor).inventory)
            .into_iter()
            .filter(|stack| stack.qty > 0)
            .filter_map(|stack| {
                let gear = content::find_gear(&stack.item_id)?;
                Some(Carried {
                    key: key.next(),
                    label: format!("{} ({})", gear.name, slot_name(&gear.slot)),
                    detail: Some(gear_summary(gear)),
                    action: Some(GameAction::Equip(gear.id.to_owned())),
                })
            })
            .collect()
    }

    /// What the worn pieces are worth together, so the bench answers "am I
    /// better off in this?" without the caller adding the rows up themselves.
    fn loadout(&self) -> String {
        let (damage, armor, hp) = self.bonuses();
        format!("loadout  {damage:+} damage  {armor:+} armor  {hp:+} HP")
    }

    fn bonuses(&self) -> (i32, i32, i32) {
        let me = self.state.player(self.actor);
        let (mut damage, mut armor, mut hp) = (0, 0, 0);
        for id in [me.weapon.as_deref(), me.armor_gear.as_deref()]
            .into_iter()
            .flatten()
        {
            if let Some(gear) = content::find_gear(id) {
                damage += gear.bonus_damage;
                armor += gear.bonus_armor;
                hp += gear.bonus_hp;
            }
        }
        (damage, armor, hp)
    }

    /// The carried stacks, keyed by what the board can do with each: drink it,
    /// wear it, or neither. Quest pieces and anything with no use effect are
    /// listed without a key rather than offered and then refused.
    fn items(&self) -> Vec<Carried> {
        let mut key = KeyRun::digits();
        types::inv_to_legacy(&self.state.player(self.actor).inventory)
            .into_iter()
            .filter(|stack| stack.qty > 0)
            .map(|stack| {
                let item = content::find_item(&stack.item_id);
                let gear = content::find_gear(&stack.item_id);
                let name = item
                    .map(|d| d.name)
                    .or(gear.map(|g| g.name))
                    .or_else(|| content::material_name(&stack.item_id))
                    .unwrap_or(stack.item_id.as_str());
                let label = if stack.qty > 1 {
                    format!("{name} x{}", stack.qty)
                } else {
                    name.to_owned()
                };

                let usable = logic::can_use_item(&self.state, &stack.item_id, self.actor).is_ok();
                let action = usable.then(|| GameAction::UseItem(stack.item_id.clone(), None));

                Carried {
                    key: action.as_ref().and_then(|_| key.next()),
                    label,
                    detail: item
                        .map(|d| d.description.to_owned())
                        .or_else(|| gear.map(gear_summary))
                        .or_else(|| {
                            content::material_description(&stack.item_id).map(str::to_owned)
                        }),
                    action,
                }
            })
            .collect()
    }

    /// Recipes the player could make here, keyed for the board. The engine
    /// only allows crafting in a city or at a merchant, so the list is empty
    /// anywhere else rather than offered and refused.
    fn recipes(&self) -> Vec<Offer> {
        if !matches!(self.state.phase, GamePhase::Merchant | GamePhase::City) {
            return Vec::new();
        }
        let me = self.state.player(self.actor);
        let mut keys = KeyRun::digits();
        bevy_dungeon::proto_bridge::available_recipes(&me.inventory, &me.skills)
            .into_iter()
            .map(|recipe| {
                let qty = if recipe.output_qty > 1 {
                    format!(" x{}", recipe.output_qty)
                } else {
                    String::new()
                };
                let parts: Vec<String> = recipe
                    .ingredients
                    .iter()
                    .map(|(_, name, amount)| format!("{name} x{amount}"))
                    .collect();
                Offer {
                    key: keys.next(),
                    label: format!("{}{qty} - {}", recipe.output_name, parts.join(", ")),
                    id: recipe.output_ref.to_owned(),
                }
            })
            .collect()
    }

    /// Whether there is a counter to stand at. Buying and selling are legal in
    /// the city and at a merchant, and nowhere else.
    fn trading(&self) -> bool {
        matches!(self.state.phase, GamePhase::Merchant | GamePhase::City)
            && !self.state.room.merchant_stock.is_empty()
    }

    /// What the merchant will trade, split into what the caller can afford to
    /// buy and what they are carrying that is worth selling.
    fn stall(&self) -> (Vec<Offer>, Vec<Offer>) {
        let me = self.state.player(self.actor);
        let mut buy_keys = KeyRun::digits();
        let buy = self
            .state
            .room
            .merchant_stock
            .iter()
            .map(|offer| {
                let name = if offer.is_gear {
                    content::find_gear(&offer.item_id).map(|g| g.name)
                } else {
                    content::find_item(&offer.item_id).map(|d| d.name)
                };
                let affordable = me.gold >= offer.price
                    && (!me.inventory_full() || types::inv_contains(&me.inventory, &offer.item_id));
                Offer {
                    key: affordable.then(|| buy_keys.next()).flatten(),
                    label: format!(
                        "{} - {}g",
                        name.unwrap_or(offer.item_id.as_str()),
                        offer.price
                    ),
                    id: offer.item_id.clone(),
                }
            })
            .collect();

        let mut sell_keys = KeyRun::letters();
        let sell = types::inv_to_legacy(&me.inventory)
            .into_iter()
            .filter(|stack| stack.qty > 0)
            .filter_map(|stack| {
                let price = content::sell_price_for_gear(&stack.item_id)
                    .or_else(|| content::sell_price_for_item(&stack.item_id))?;
                let name = content::find_item(&stack.item_id)
                    .map(|d| d.name)
                    .or_else(|| content::find_gear(&stack.item_id).map(|g| g.name))
                    .unwrap_or(stack.item_id.as_str())
                    .to_owned();
                Some(Offer {
                    key: sell_keys.next(),
                    label: format!("{name} - {price}g"),
                    id: stack.item_id,
                })
            })
            .collect();

        (buy, sell)
    }

    /// Every action the current phase will actually accept, keyed for the
    /// board. Drawing and input both read this, so the menu can never offer a
    /// move the engine is going to refuse.
    fn actions(&self) -> Vec<(char, String, Act)> {
        let mut out: Vec<(char, String, Act)> = Vec::new();

        match self.state.phase {
            GamePhase::Combat | GamePhase::WaitingForActions => {
                out.push(('A', "Attack".to_string(), Act::Do(GameAction::Attack)));
                out.push(('D', "Defend".to_string(), Act::Do(GameAction::Defend)));
                out.push(('F', "Flee".to_string(), Act::Do(GameAction::Flee)));
            }
            GamePhase::GameOver(_) => {}
            GamePhase::Trap => {
                out.push((
                    '1',
                    "Disarm".to_string(),
                    Act::Do(GameAction::RoomChoice(0)),
                ));
                out.push(('2', "Brace".to_string(), Act::Do(GameAction::RoomChoice(1))));
            }
            GamePhase::Treasure => {
                out.push((
                    '1',
                    "Open carefully".to_string(),
                    Act::Do(GameAction::RoomChoice(0)),
                ));
                out.push((
                    '2',
                    "Force open".to_string(),
                    Act::Do(GameAction::RoomChoice(1)),
                ));
            }
            GamePhase::Hallway => {
                out.push((
                    '1',
                    "Move quickly".to_string(),
                    Act::Do(GameAction::RoomChoice(0)),
                ));
                out.push((
                    '2',
                    "Search".to_string(),
                    Act::Do(GameAction::RoomChoice(1)),
                ));
            }
            GamePhase::Rest if self.state.room.room_type == RoomType::RestShrine => {
                out.push(('1', "Rest".to_string(), Act::Do(GameAction::RoomChoice(0))));
                out.push((
                    '2',
                    "Meditate".to_string(),
                    Act::Do(GameAction::RoomChoice(1)),
                ));
            }
            GamePhase::Gathering => {
                let me = self.state.player(self.actor);
                for (i, node) in self.state.room.resource_nodes.iter().enumerate().take(9) {
                    if node.remaining == 0 || !skills::can_gather(&me.skills, &node.item_ref) {
                        continue;
                    }
                    let key = char::from_digit(i as u32 + 1, 10).unwrap_or('1');
                    out.push((
                        key,
                        format!("Work {} ({} left)", node.name, node.remaining),
                        Act::Do(GameAction::RoomChoice(i as u8)),
                    ));
                }
            }
            GamePhase::Event => {
                if let Some(event) = &self.state.room.story_event {
                    for (i, choice) in event.choices.iter().enumerate().take(9) {
                        let key = char::from_digit(i as u32 + 1, 10).unwrap_or('1');
                        out.push((
                            key,
                            choice.label.clone(),
                            Act::Do(GameAction::StoryChoice(i)),
                        ));
                    }
                }
            }
            _ => {}
        }

        if matches!(self.state.phase, GamePhase::Exploring | GamePhase::City) {
            for dir in self.exits() {
                let key = match dir {
                    Direction::North => 'N',
                    Direction::South => 'S',
                    Direction::East => 'E',
                    Direction::West => 'W',
                };
                out.push((
                    key,
                    format!("Go {}", dir.label()),
                    Act::Do(GameAction::Move(dir)),
                ));
            }
        }

        if self.state.phase == GamePhase::City {
            let cost = logic::inn_cost(&self.state);
            if self.state.player(self.actor).gold >= cost {
                out.push(('R', format!("Rest ({cost}g)"), Act::Do(GameAction::Rest)));
            }
        }

        match self.state.phase {
            GamePhase::GameOver(_) => out.push(('N', "New run".to_string(), Act::Restart)),
            GamePhase::Exploring => {
                out.push(('C', "Search".to_string(), Act::Do(GameAction::Explore)))
            }
            _ if out.is_empty() => {
                out.push(('C', "Continue".to_string(), Act::Do(GameAction::Explore)))
            }
            _ => {}
        }

        out
    }

    /// What the engine last said, for views that do not draw the log. Without
    /// this a purchase or a craft looks like it did nothing at all.
    fn draw_last_log(&self, screen: &mut Screen) {
        let Some(entry) = self.state.log.last() else {
            return;
        };
        let width = screen.width.saturating_sub(1);
        screen.nl().ink(Ink::Body);
        for line in wrap_lines(&strip_markup(entry), width) {
            screen.line(&line);
        }
        screen.reset();
    }

    /// Whatever the engine last refused, in the caller's width.
    fn draw_notice(&self, screen: &mut Screen) {
        let Some(notice) = &self.notice else {
            return;
        };
        let width = screen.width.saturating_sub(1);
        screen.nl().ink(Ink::Warn);
        for line in wrap_lines(&strip_markup(notice), width) {
            screen.line(&line);
        }
        screen.reset();
    }

    fn status(&self) -> Status {
        let me = self.state.player(self.actor);
        Status {
            name: me.name.clone(),
            class: me.class.label().to_string(),
            level: me.level,
            hp: me.hp,
            max_hp: me.max_hp,
            xp: me.xp,
            xp_to_next: me.xp_to_next,
            gold: me.gold,
            depth: self.state.map.position.depth() as i32,
        }
    }

    fn sheet(&self) -> Vec<(String, String)> {
        let me = self.state.player(self.actor);
        let (damage, armor, hp) = self.bonuses();
        let worn = |id: Option<&str>| {
            id.and_then(content::find_gear)
                .map(|g| g.name.to_string())
                .unwrap_or_else(|| "-".to_string())
        };
        vec![
            (
                "damage".into(),
                format!("{:+}", damage + me.base_damage_bonus),
            ),
            ("armor".into(), format!("{}", me.armor + armor)),
            ("bonus".into(), format!("{hp:+} HP")),
            ("weapon".into(), worn(me.weapon.as_deref())),
            ("wearing".into(), worn(me.armor_gear.as_deref())),
            ("kills".into(), me.lifetime_kills.to_string()),
        ]
    }

    fn frame(&self) -> Frame {
        let enemies = self
            .state
            .enemies
            .iter()
            .filter(|e| e.hp > 0)
            .map(|e| Actor {
                name: e.name.clone(),
                level: e.level,
                hp: e.hp,
                max_hp: e.max_hp,
            })
            .collect();

        let actions = self
            .actions()
            .into_iter()
            .map(|(key, label, _)| (key, label))
            .collect();
        let mut menu = vec![('M', "Map".to_string())];
        if !self.items().is_empty() {
            menu.push(('I', "Pack".to_string()));
        }
        if !self.wearable().is_empty() || !self.worn().is_empty() {
            menu.push(('G', "Gear".to_string()));
        }
        if self.trading() {
            menu.push(('B', "Trade".to_string()));
        }
        if !self.recipes().is_empty() {
            menu.push(('K', "Craft".to_string()));
        }

        let footer = if self.guest {
            "guest run - progress is not saved"
        } else {
            "progress is not saved yet"
        };

        Frame {
            status: self.status(),
            sheet: self.sheet(),
            room_name: self.state.room.name.clone(),
            room_text: self.state.room.description.clone(),
            enemies,
            log: self.state.log.clone(),
            actions,
            menu,
            footer: footer.to_string(),
            exit: Some(('Q', "Exit game".to_string())),
            notice: self.notice.clone(),
        }
    }

    fn here(&self) -> map::Here {
        let pos = self.state.map.position;
        let tile = self.state.map.tiles.get(&pos);
        let kind = match tile.map(|t| &t.room_type) {
            Some(RoomType::Combat) => "battleground",
            Some(RoomType::Treasure) => "treasure room",
            Some(RoomType::Trap) => "trapped room",
            Some(RoomType::RestShrine) => "shrine",
            Some(RoomType::Merchant) => "merchant",
            Some(RoomType::Boss) => "boss lair",
            Some(RoomType::Story) => "strange room",
            Some(RoomType::Hallway) => "hallway",
            Some(RoomType::Resource) => "gathering spot",
            Some(RoomType::UndergroundCity) => "the city",
            None => "unknown",
        };
        let exits = tile
            .map(|t| {
                [
                    Direction::North,
                    Direction::East,
                    Direction::South,
                    Direction::West,
                ]
                .into_iter()
                .filter(|d| t.exits.contains(d))
                .map(|d| &d.label()[..1])
                .collect::<Vec<_>>()
                .join(" ")
            })
            .unwrap_or_default();
        map::Here {
            name: self.state.room.name.clone(),
            kind,
            exits,
            cleared: tile.is_some_and(|t| t.cleared),
        }
    }

    fn grid(&self, span_x: i16, span_y: i16) -> Grid {
        let here = self.state.map.position;
        let mut grid = Grid::new((span_x * 2 + 1) as usize, (span_y * 2 + 1) as usize);

        for dy in -span_y..=span_y {
            for dx in -span_x..=span_x {
                let pos = MapPos {
                    x: here.x + dx,
                    y: here.y + dy,
                };
                let Some(tile) = self.state.map.tiles.get(&pos) else {
                    continue;
                };
                let visibility = content::tile_visibility(&self.state.map, pos);
                if visibility == TileVisibility::Hidden && pos != here {
                    continue;
                }

                let cell = if pos == here {
                    Cell::Current
                } else if visibility == TileVisibility::Discovered {
                    Cell::Discovered
                } else {
                    match tile.room_type {
                        RoomType::Boss => Cell::Boss,
                        RoomType::Merchant => Cell::Shop,
                        RoomType::RestShrine => Cell::Shrine,
                        RoomType::UndergroundCity => Cell::Exit,
                        _ if tile.cleared => Cell::Cleared,
                        _ => Cell::Visited,
                    }
                };

                let links = if visibility == TileVisibility::Discovered {
                    Links::NONE
                } else {
                    Links {
                        north: tile.exits.contains(&Direction::North),
                        south: tile.exits.contains(&Direction::South),
                        east: tile.exits.contains(&Direction::East),
                        west: tile.exits.contains(&Direction::West),
                    }
                };

                grid.set((dx + span_x) as usize, (dy + span_y) as usize, cell, links);
            }
        }
        grid
    }
}

impl Game for Run {
    fn title(&self) -> &str {
        "DUNGEONS"
    }

    fn draw(&self, screen: &mut Screen) {
        if self.view != View::Play {
            draw_status(screen, &self.status());
        }

        match self.view {
            View::Map => {
                let status = status_height(&self.status(), screen.width);
                let (sx, sy) = map::spans(screen, status, MAP_SPAN);
                map::draw_view(screen, &self.grid(sx, sy), &self.here());
                screen.rule();
                screen.keys(&[('Q', "Back")]);
            }
            View::Items => {
                let items = self.items();
                screen.nl().ink(Ink::Accent).line("PACK").reset();
                if items.is_empty() {
                    screen.ink(Ink::Dim).line("nothing carried").reset();
                }
                for carried in &items {
                    draw_row(
                        screen,
                        carried.key,
                        &carried.label,
                        carried.detail.as_deref(),
                    );
                }
                if !self.wearable().is_empty() {
                    screen
                        .ink(Ink::Dim)
                        .line("gear is worn from the bench - [G]")
                        .reset();
                }
                self.draw_notice(screen);
                screen.rule();
                screen.keys(&[('Q', "Back")]);
            }
            View::Gear => {
                let wearable = self.wearable();
                screen
                    .nl()
                    .ink(Ink::Dim)
                    .line(&self.loadout())
                    .ink(Ink::Accent)
                    .line("WORN")
                    .reset();
                for (key, slot, row) in self.slots() {
                    match row {
                        Some(carried) => {
                            draw_row(screen, Some(key), &carried.label, carried.detail.as_deref())
                        }
                        None => draw_row(screen, None, &format!("no {slot}"), None),
                    }
                }
                screen.nl().ink(Ink::Accent).line("CARRIED GEAR").reset();
                if wearable.is_empty() {
                    screen.ink(Ink::Dim).line("nothing to put on").reset();
                }
                for carried in &wearable {
                    draw_row(
                        screen,
                        carried.key,
                        &carried.label,
                        carried.detail.as_deref(),
                    );
                }
                self.draw_last_log(screen);
                self.draw_notice(screen);
                screen.rule();
                screen.keys(&[('Q', "Back")]);
            }
            View::Craft => {
                let recipes = self.recipes();
                screen.nl().ink(Ink::Accent).line("WORKBENCH").reset();
                if recipes.is_empty() {
                    screen
                        .ink(Ink::Dim)
                        .line("nothing you can make from what you carry")
                        .reset();
                }
                for recipe in &recipes {
                    draw_row(screen, recipe.key, &recipe.label, None);
                }
                self.draw_last_log(screen);
                self.draw_notice(screen);
                screen.rule();
                screen.keys(&[('Q', "Back")]);
            }
            View::Shop => {
                let (buy, sell) = self.stall();
                screen.nl().ink(Ink::Accent).line("FOR SALE").reset();
                if buy.is_empty() {
                    screen.ink(Ink::Dim).line("the stall is bare").reset();
                }
                for offer in &buy {
                    draw_row(screen, offer.key, &offer.label, None);
                }

                if !sell.is_empty() {
                    screen.nl().ink(Ink::Accent).line("THEY WILL BUY").reset();
                    for offer in &sell {
                        draw_row(screen, offer.key, &offer.label, None);
                    }
                }

                self.draw_last_log(screen);
                self.draw_notice(screen);
                screen.rule();
                screen.keys(&[('Q', "Back")]);
            }
            View::Play => draw_frame(screen, &self.frame()),
        }
        screen.prompt("command> ");
    }

    fn at_stake(&self) -> bool {
        !matches!(self.state.phase, GamePhase::GameOver(_))
    }

    fn on_key(&mut self, key: char) -> Flow {
        if self.view == View::Map {
            if matches!(key, 'Q' | 'M') {
                self.view = View::Play;
            }
            return Flow::Continue;
        }

        if self.view == View::Items {
            match key {
                'Q' | 'I' => {
                    self.view = View::Play;
                    self.notice = None;
                }
                _ => {
                    if let Some(action) = self
                        .items()
                        .into_iter()
                        .find(|c| c.key == Some(key))
                        .and_then(|c| c.action)
                    {
                        self.act(action);
                    }
                }
            }
            return Flow::Continue;
        }

        if self.view == View::Gear {
            match key {
                'Q' | 'G' => {
                    self.view = View::Play;
                    self.notice = None;
                }
                _ => {
                    if let Some(action) = self
                        .worn()
                        .into_iter()
                        .chain(self.wearable())
                        .find(|c| c.key == Some(key))
                        .and_then(|c| c.action)
                    {
                        self.act(action);
                    }
                }
            }
            return Flow::Continue;
        }

        if self.view == View::Craft {
            match key {
                'Q' | 'K' => {
                    self.view = View::Play;
                    self.notice = None;
                }
                _ => {
                    if let Some(recipe) = self.recipes().into_iter().find(|r| r.key == Some(key)) {
                        self.act(GameAction::Craft(recipe.id));
                    }
                }
            }
            return Flow::Continue;
        }

        if self.view == View::Shop {
            match key {
                'Q' | 'B' => {
                    self.view = View::Play;
                    self.notice = None;
                }
                _ => {
                    let (buy, sell) = self.stall();
                    if let Some(offer) = buy.into_iter().find(|o| o.key == Some(key)) {
                        self.act(GameAction::Buy(offer.id));
                    } else if let Some(offer) = sell.into_iter().find(|o| o.key == Some(key)) {
                        self.act(GameAction::Sell(offer.id));
                    }
                }
            }
            return Flow::Continue;
        }

        match key {
            'Q' => return Flow::Exit,
            'M' => self.view = View::Map,
            'K' if !self.recipes().is_empty() => {
                self.view = View::Craft;
                self.notice = None;
            }
            'B' if self.trading() => {
                self.view = View::Shop;
                self.notice = None;
            }
            'I' => {
                self.view = View::Items;
                self.notice = None;
            }
            'G' => {
                self.view = View::Gear;
                self.notice = None;
            }
            _ => {
                let bound = self
                    .actions()
                    .into_iter()
                    .find(|(k, _, _)| *k == key)
                    .map(|(_, _, act)| act);
                match bound {
                    Some(Act::Do(action)) => self.act(action),
                    Some(Act::Restart) => {
                        let me = self.state.player(self.actor);
                        let (name, class) = (me.name.clone(), me.class);
                        self.state = dice::seeded(self.rng.next_u64(), || {
                            start_solo(self.actor, &name, class)
                        });
                        self.notice = None;
                    }
                    None => {}
                }
            }
        }
        Flow::Continue
    }
}
