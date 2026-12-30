use poise::serenity_prelude as serenity;

use super::types::*;
use crate::discord::branding;

// ── Colors ──────────────────────────────────────────────────────────

const COLOR_SAFE: u32 = 0x2ECC71; // green
const COLOR_COMBAT: u32 = 0xE67E22; // orange
const COLOR_CRITICAL: u32 = 0xE74C3C; // red
const COLOR_GAME_OVER: u32 = 0x95A5A6; // grey
const COLOR_VICTORY: u32 = 0xF1C40F; // gold
const COLOR_REST: u32 = 0x3498DB; // blue
const COLOR_CITY: u32 = 0x9B59B6; // purple

fn phase_color(session: &SessionState) -> u32 {
    let owner = session.owner_player();
    match &session.phase {
        GamePhase::GameOver(GameOverReason::Victory) => COLOR_VICTORY,
        GamePhase::GameOver(_) => COLOR_GAME_OVER,
        _ if owner.hp <= owner.max_hp / 4 => COLOR_CRITICAL,
        GamePhase::Combat | GamePhase::WaitingForActions => COLOR_COMBAT,
        GamePhase::Trap => COLOR_COMBAT,
        GamePhase::Treasure => COLOR_VICTORY,
        GamePhase::Hallway => COLOR_SAFE,
        GamePhase::Rest => COLOR_REST,
        GamePhase::City => COLOR_CITY,
        _ => COLOR_SAFE,
    }
}

// ── HP bar ──────────────────────────────────────────────────────────

/// Render an HP bar like `♥♥♥♥♡` **32/50**
///
/// Each heart represents `points_per_heart` HP (default 10).
/// ♥ = filled, ♡ = empty.
pub fn hp_bar(current: i32, max: i32, points_per_heart: i32) -> String {
    let current = current.max(0);
    let total_hearts = (max + points_per_heart - 1) / points_per_heart;
    let filled_hearts = current / points_per_heart;
    let empty_hearts = total_hearts - filled_hearts;

    format!(
        "{}{}  **{}/{}**",
        "\u{2665}".repeat(filled_hearts as usize),
        "\u{2661}".repeat(empty_hearts as usize),
        current,
        max
    )
}

/// Render a block progress bar like `♦ [████░░░░░░]` **20/60**
///
/// Useful for expandable resource pools (mana, stamina, XP, etc.)
/// where the total can grow over time.
pub fn progress_bar(label: &str, current: i32, max: i32, width: usize) -> String {
    let current = current.max(0);
    let ratio = if max > 0 {
        current as f32 / max as f32
    } else {
        0.0
    };
    let filled = (ratio * width as f32).round() as usize;
    let empty = width.saturating_sub(filled);

    format!(
        "{} `[{}{}]` **{}/{}**",
        label,
        "\u{2588}".repeat(filled),
        "\u{2591}".repeat(empty),
        current,
        max
    )
}

// ── Intent description ──────────────────────────────────────────────

pub fn intent_description(intent: &Intent) -> String {
    match intent {
        Intent::Attack { dmg } => format!("\u{2660} Attack ({dmg} dmg)"),
        Intent::HeavyAttack { dmg } => {
            format!("\u{2620} Heavy blow ({dmg} dmg)")
        }
        Intent::Defend { armor } => {
            format!("\u{2726} Brace (+{armor} armor)")
        }
        Intent::Charge => "\u{2605} Charging...".to_owned(),
        Intent::Flee => "\u{2663} Retreating...".to_owned(),
        Intent::Debuff {
            effect,
            stacks,
            turns,
        } => {
            format!(
                "\u{2622} Debuff ({:?} x{}, {} turns)",
                effect, stacks, turns
            )
        }
        Intent::AoeAttack { dmg } => format!("\u{1F4A5} AoE Attack ({dmg} dmg)"),
        Intent::HealSelf { amount } => format!("\u{2764} Heal Self (+{amount} HP)"),
    }
}

// ── Effect display ──────────────────────────────────────────────────

fn format_effects(effects: &[EffectInstance]) -> Option<String> {
    if effects.is_empty() {
        return None;
    }
    let parts: Vec<String> = effects
        .iter()
        .map(|e| {
            let label = match e.kind {
                EffectKind::Poison => "\u{2622} Poison",     // ☢
                EffectKind::Burning => "\u{2666} Burning",   // ♦
                EffectKind::Bleed => "\u{2660} Bleed",       // ♠
                EffectKind::Shielded => "\u{2726} Shielded", // ✦
                EffectKind::Weakened => "\u{2727} Weakened", // ✧
                EffectKind::Stunned => "\u{2620} Stunned",   // ☠
                EffectKind::Sharpened => "\u{2742} Sharp",   // ❂
                EffectKind::Thorns => "\u{2748} Thorns",     // ❈
            };
            if e.stacks > 1 {
                format!("{label} x{} ({} turns)", e.stacks, e.turns_left)
            } else {
                format!("{label} ({} turns)", e.turns_left)
            }
        })
        .collect();
    Some(parts.join(", "))
}

// ── Embed builder ───────────────────────────────────────────────────

/// Build the main game embed from session state.
///
/// When `with_card` is `true`, player/enemy/room stats are omitted
/// (they're rendered in the attached PNG) and the embed references the
/// card image via `attachment://game_card.png`.
///
/// Pure function — no async, no side effects.
pub fn render_embed(session: &SessionState, with_card: bool) -> serenity::CreateEmbed {
    let title = format!(
        "The Glass Catacombs -- Room {}: {}",
        session.room.index + 1,
        session.room.name
    );

    let description = match &session.phase {
        GamePhase::GameOver(GameOverReason::Victory) => {
            "You have conquered The Glass Catacombs. Glory awaits.".to_owned()
        }
        GamePhase::GameOver(GameOverReason::Defeated) => {
            "Your adventure ends here. The catacombs claim another soul.".to_owned()
        }
        GamePhase::GameOver(GameOverReason::Escaped) => {
            "You escaped the dungeon, living to fight another day.".to_owned()
        }
        GamePhase::GameOver(GameOverReason::Expired) => {
            "Session expired due to inactivity.".to_owned()
        }
        _ => format!("*{}*", session.room.description),
    };

    let mut embed = serenity::CreateEmbed::new()
        .title(title)
        .description(description)
        .color(phase_color(session));

    // Attach game card image when available
    if with_card {
        embed = embed.image("attachment://game_card.png");
    }

    // Game Over stats summary
    if matches!(session.phase, GamePhase::GameOver(_)) {
        let owner = session.owner_player();
        let mut stats = vec![
            format!("Rooms Cleared: {}", owner.lifetime_rooms_cleared),
            format!("Enemies Killed: {}", owner.lifetime_kills),
            format!("Gold Earned: {}", owner.lifetime_gold_earned),
            format!("Bosses Defeated: {}", owner.lifetime_bosses_defeated),
            format!("Final Level: {}", owner.level),
        ];
        if let Some(ref wep) = owner.weapon
            && let Some(gear) = super::content::find_gear(wep)
        {
            stats.push(format!("Weapon: {} {}", gear.emoji, gear.name));
        }
        if let Some(ref arm) = owner.armor_gear
            && let Some(gear) = super::content::find_gear(arm)
        {
            stats.push(format!("Armor: {} {}", gear.emoji, gear.name));
        }
        embed = embed.field("-- Final Stats --", stats.join("\n"), false);
    }

    // Player stats — unified roster in party mode, owner-only in solo
    if session.mode == SessionMode::Party && session.players.len() > 1 {
        for (_, player) in session.roster() {
            let class_badge = format!("{} {}", player.class.emoji(), player.class.label());
            let mut lines = vec![
                format!("{} Lv.{}", class_badge, player.level),
                hp_bar(player.hp, player.max_hp, 10),
                format!("DEF `{}`  Gold `{}`", player.armor, player.gold),
                progress_bar("\u{2726}", player.xp as i32, player.xp_to_next as i32, 8),
            ];
            if let Some(ref wep) = player.weapon
                && let Some(gear) = super::content::find_gear(wep)
            {
                lines.push(format!("Weapon: {} {}", gear.emoji, gear.name));
            }
            if let Some(ref arm) = player.armor_gear
                && let Some(gear) = super::content::find_gear(arm)
            {
                lines.push(format!("Armor: {} {}", gear.emoji, gear.name));
            }
            if let Some(fx) = format_effects(&player.effects) {
                lines.push(format!("Status: {fx}"));
            }
            if !player.alive {
                lines.push("**DEFEATED**".to_owned());
            } else if player.downed {
                lines.push("**DOWNED** \u{2014} crawl back to the city to recover.".to_owned());
            }
            let member_badge = match &player.member_status {
                MemberStatusTag::Member { .. } => " [M]",
                MemberStatusTag::Guest => "",
            };
            embed = embed.field(
                format!("-- {}{} --", player.name, member_badge),
                lines.join("\n"),
                true,
            );
        }
    } else {
        let owner = session.owner_player();
        let class_badge = format!("{} {}", owner.class.emoji(), owner.class.label());
        let mut player_lines = vec![
            format!("{} Lv.{}", class_badge, owner.level),
            hp_bar(owner.hp, owner.max_hp, 10),
            format!("DEF `{}`  Gold `{}`", owner.armor, owner.gold),
            progress_bar("\u{2726}", owner.xp as i32, owner.xp_to_next as i32, 8),
        ];
        if let Some(ref wep) = owner.weapon
            && let Some(gear) = super::content::find_gear(wep)
        {
            player_lines.push(format!("Weapon: {} {}", gear.emoji, gear.name));
        }
        if let Some(ref arm) = owner.armor_gear
            && let Some(gear) = super::content::find_gear(arm)
        {
            player_lines.push(format!("Armor: {} {}", gear.emoji, gear.name));
        }
        if let Some(fx) = format_effects(&owner.effects) {
            player_lines.push(format!("Status: {fx}"));
        }
        if !owner.alive {
            player_lines.push("**DEFEATED**".to_owned());
        } else if owner.downed {
            player_lines.push("**DOWNED** \u{2014} crawl back to the city to recover.".to_owned());
        }
        embed = embed.field(
            format!("-- {} --", owner.name),
            player_lines.join("\n"),
            true,
        );
    }

    // Enemy fields (multi-enemy support)
    for enemy in &session.enemies {
        let enrage_tag = if enemy.enraged { " \u{1F525}" } else { "" };
        let strike_tag = if enemy.first_strike { " \u{26A1}" } else { "" };
        let mut enemy_lines = vec![
            format!(
                "**{}{}{}** (Lv.{})",
                enemy.name, enrage_tag, strike_tag, enemy.level
            ),
            hp_bar(enemy.hp, enemy.max_hp, 10),
            format!("DEF `{}`", enemy.armor),
            intent_description(&enemy.intent),
        ];
        if let Some(fx) = format_effects(&enemy.effects) {
            enemy_lines.push(format!("Status: {fx}"));
        }
        let label = if session.enemies.len() > 1 {
            format!("-- Enemy #{} --", enemy.index + 1)
        } else {
            "-- Enemy --".to_owned()
        };
        embed = embed.field(label, enemy_lines.join("\n"), true);
    }

    // Waiting for actions indicator (party mode)
    if session.phase == GamePhase::WaitingForActions {
        let pending: Vec<String> = session
            .alive_player_ids()
            .iter()
            .filter(|uid| !session.pending_actions.contains_key(uid))
            .filter_map(|uid| session.players.get(uid))
            .map(|p| p.name.clone())
            .collect();
        if !pending.is_empty() {
            embed = embed.field("-- Waiting For --", pending.join(", "), false);
        }
    }

    // Room modifiers + hazards
    let mut room_effects: Vec<String> = session
        .room
        .modifiers
        .iter()
        .map(|m| match m {
            RoomModifier::Fog { accuracy_penalty } => {
                format!("Fog -- accuracy -{:.0}%", accuracy_penalty * 100.0)
            }
            RoomModifier::Blessing { heal_bonus } => {
                format!("Blessing -- +{heal_bonus} heal")
            }
            RoomModifier::Cursed { dmg_multiplier } => {
                format!(
                    "Cursed -- +{:.0}% damage taken",
                    (dmg_multiplier - 1.0) * 100.0
                )
            }
        })
        .collect();
    for hazard in &session.room.hazards {
        match hazard {
            Hazard::Spikes { dmg } => {
                room_effects.push(format!("Spikes -- {dmg} dmg on entry"));
            }
            Hazard::Gas { effect, .. } => {
                room_effects.push(format!("Gas -- applies {effect:?}"));
            }
        }
    }
    if !room_effects.is_empty() {
        embed = embed.field("-- Room Effects --", room_effects.join("\n"), false);
    }

    // Merchant/City stock
    if matches!(session.phase, GamePhase::Merchant | GamePhase::City)
        && !session.room.merchant_stock.is_empty()
    {
        let stock_lines: Vec<String> = session
            .room
            .merchant_stock
            .iter()
            .filter_map(|offer| {
                if offer.is_gear {
                    super::content::find_gear(&offer.item_id).map(|def| {
                        let slot_label = match def.slot {
                            EquipSlot::Weapon => "Weapon",
                            EquipSlot::Armor => "Armor",
                        };
                        format!(
                            "{} {} [{}] -- {} gold",
                            def.emoji, def.name, slot_label, offer.price
                        )
                    })
                } else {
                    super::content::find_item(&offer.item_id)
                        .map(|def| format!("{} -- {} gold", def.name, offer.price))
                }
            })
            .collect();
        let label = if session.phase == GamePhase::City {
            "-- City Shop --"
        } else {
            "-- Merchant --"
        };
        embed = embed.field(label, stock_lines.join("\n"), false);
    }

    // City inn info
    if session.phase == GamePhase::City {
        let inn_cost = 10 + (session.room.index as i32 * 2);
        embed = embed.field(
            "-- Inn --",
            format!("Full heal + clear effects for {} gold", inn_cost),
            false,
        );
    }

    // Story event choices (always shown — matches interactive story buttons)
    if session.phase == GamePhase::Event
        && let Some(ref event) = session.room.story_event
    {
        let choice_lines: Vec<String> = event
            .choices
            .iter()
            .enumerate()
            .map(|(i, c)| format!("{}. **{}** -- {}", i + 1, c.label, c.description))
            .collect();
        embed = embed.field("-- Choices --", choice_lines.join("\n"), false);
    }

    // Adventure log (last 5 entries)
    if !session.log.is_empty() {
        let (label, prefix) = if with_card {
            ("-- Adventure Log --", "> ")
        } else {
            ("-- Log --", "| ")
        };
        let log_display: String = session
            .log
            .iter()
            .rev()
            .take(5)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .map(|s| format!("{prefix}{s}"))
            .collect::<Vec<_>>()
            .join("\n");
        embed = embed.field(label, log_display, false);
    }

    // Party roster — embed field supports markdown links (footer does not)
    let roster_parts: Vec<String> = session
        .roster()
        .iter()
        .enumerate()
        .map(|(i, (_, player))| match &player.member_status {
            MemberStatusTag::Member { username } => {
                format!(
                    "[{}] {} — [kbve.com/@{}](https://kbve.com/@{})",
                    i + 1,
                    player.name,
                    username,
                    username
                )
            }
            MemberStatusTag::Guest => format!("[{}] {} (Guest)", i + 1, player.name),
        })
        .collect();
    embed = embed.field("\u{2014} Party \u{2014}", roster_parts.join("\n"), false);

    // Footer — turn/session only
    embed = embed.footer(serenity::CreateEmbedFooter::new(format!(
        "Turn {}  //  Session {}  //  {}",
        session.turn,
        session.short_id,
        branding::footer_text()
    )));

    embed
}

// ── Component builders ──────────────────────────────────────────────

/// Build the direction navigation buttons row.
/// Each direction is Primary if the current tile has that exit, otherwise disabled Secondary.
/// The Map button toggles the map overlay.
/// Build an unequip select menu from currently equipped weapon/armor.
/// Offer the recipes the player can actually make here.
///
/// The router has always parsed this menu's interactions; nothing ever drew
/// it, so crafting was reachable only by forging a custom id.
fn build_craft_menu(
    session: &SessionState,
    owner: &PlayerState,
    sid: &str,
    rows: &mut Vec<serenity::CreateActionRow>,
) {
    if !matches!(session.phase, GamePhase::Merchant | GamePhase::City) {
        return;
    }

    let options: Vec<serenity::CreateSelectMenuOption> =
        bevy_dungeon::proto_bridge::available_recipes(&owner.inventory, &owner.skills)
            .into_iter()
            .take(25)
            .map(|recipe| {
                let label = if recipe.output_qty > 1 {
                    format!("{} x{}", recipe.output_name, recipe.output_qty)
                } else {
                    recipe.output_name.to_owned()
                };
                let parts: Vec<String> = recipe
                    .ingredients
                    .iter()
                    .map(|(_, name, amount)| format!("{name} x{amount}"))
                    .collect();
                serenity::CreateSelectMenuOption::new(label, recipe.output_ref)
                    .description(truncate_description(&parts.join(", ")))
            })
            .collect();

    if options.is_empty() {
        return;
    }

    let menu = serenity::CreateSelectMenu::new(
        format!("dng|{sid}|craft"),
        serenity::CreateSelectMenuKind::String { options },
    )
    .placeholder("Craft an item...");
    rows.push(serenity::CreateActionRow::SelectMenu(menu));
}

/// Discord rejects a select option description over 100 characters.
fn truncate_description(text: &str) -> String {
    if text.chars().count() <= 100 {
        return text.to_owned();
    }
    let mut out: String = text.chars().take(97).collect();
    out.push_str("...");
    out
}

fn build_unequip_menu(owner: &PlayerState, sid: &str, rows: &mut Vec<serenity::CreateActionRow>) {
    let mut options = Vec::new();

    if let Some(ref weapon_id) = owner.weapon
        && let Some(gear) = super::content::find_gear(weapon_id)
    {
        options.push(serenity::CreateSelectMenuOption::new(
            format!("{} {} [Weapon]", gear.emoji, gear.name),
            "weapon",
        ));
    }

    if let Some(ref armor_id) = owner.armor_gear
        && let Some(gear) = super::content::find_gear(armor_id)
    {
        options.push(serenity::CreateSelectMenuOption::new(
            format!("{} {} [Armor]", gear.emoji, gear.name),
            "armor",
        ));
    }

    if !options.is_empty() {
        let menu = serenity::CreateSelectMenu::new(
            format!("dng|{sid}|unequip"),
            serenity::CreateSelectMenuKind::String { options },
        )
        .placeholder("Unequip gear...");
        rows.push(serenity::CreateActionRow::SelectMenu(menu));
    }
}

fn direction_buttons(session: &SessionState) -> serenity::CreateActionRow {
    let sid = &session.short_id;
    let current_tile = session.map.tiles.get(&session.map.position);
    let exits: Vec<Direction> = current_tile.map(|t| t.exits.clone()).unwrap_or_default();

    let mut buttons: Vec<serenity::CreateButton> = Direction::all()
        .iter()
        .map(|dir| {
            let has_exit = exits.contains(dir);
            serenity::CreateButton::new(format!("dng|{sid}|mv|{}", dir.code()))
                .label(dir.emoji())
                .style(if has_exit {
                    serenity::ButtonStyle::Primary
                } else {
                    serenity::ButtonStyle::Secondary
                })
                .disabled(!has_exit)
        })
        .collect();

    // Map toggle button
    buttons.push(
        serenity::CreateButton::new(format!("dng|{sid}|map"))
            .label("Map")
            .style(serenity::ButtonStyle::Secondary),
    );

    serenity::CreateActionRow::Buttons(buttons)
}

/// Build the action rows (buttons + optional item select) for the game message.
pub fn render_components(session: &SessionState) -> Vec<serenity::CreateActionRow> {
    let sid = &session.short_id;
    let game_over = matches!(session.phase, GamePhase::GameOver(_));
    let in_combat = matches!(
        session.phase,
        GamePhase::Combat | GamePhase::WaitingForActions
    );
    let in_city = session.phase == GamePhase::City;
    let is_exploring_phase = session.phase == GamePhase::Exploring;
    let is_room_phase = matches!(
        session.phase,
        GamePhase::Trap
            | GamePhase::Treasure
            | GamePhase::Hallway
            | GamePhase::Rest
            | GamePhase::Event
            | GamePhase::Merchant
    );
    let exploring = matches!(
        session.phase,
        GamePhase::Exploring
            | GamePhase::Rest
            | GamePhase::Looting
            | GamePhase::Merchant
            | GamePhase::Event
            | GamePhase::City
    );

    let owner = session.owner_player();

    // ── Exploring phase: direction buttons as Row 1 ──────────────
    if is_exploring_phase && !game_over {
        let mut rows = vec![direction_buttons(session)];

        // Item select menu (if toggled)
        if session.show_items {
            let options: Vec<serenity::CreateSelectMenuOption> = owner
                .inventory_as_legacy()
                .iter()
                .filter_map(|s| {
                    super::content::find_item(&s.item_id).map(|def| {
                        let rarity_label = format!("{:?}", def.rarity);
                        serenity::CreateSelectMenuOption::new(
                            format!("{} (x{})", def.name, s.qty),
                            format!("{}|{}", s.item_id, s.qty),
                        )
                        .description(truncate_description(&format!(
                            "[{}] {}",
                            rarity_label, def.description
                        )))
                    })
                })
                .collect();

            if !options.is_empty() {
                let select = serenity::CreateSelectMenu::new(
                    format!("dng|{sid}|useitem|select"),
                    serenity::CreateSelectMenuKind::String { options },
                )
                .placeholder("Select an item...");
                rows.push(serenity::CreateActionRow::SelectMenu(select));
            }
        }

        // Utility buttons row: Items + Inv
        let util_buttons = vec![
            serenity::CreateButton::new(format!("dng|{sid}|item|"))
                .label("Items")
                .style(serenity::ButtonStyle::Secondary)
                .disabled(owner.inventory.slot_count() == 0),
            serenity::CreateButton::new(format!("dng|{sid}|inv"))
                .label("Inv")
                .style(serenity::ButtonStyle::Secondary),
        ];
        rows.push(serenity::CreateActionRow::Buttons(util_buttons));

        // Gear equip select menu
        let legacy_inv = owner.inventory_as_legacy();
        let gear_items: Vec<_> = legacy_inv
            .iter()
            .filter(|s| super::content::find_gear(&s.item_id).is_some())
            .collect();
        if !gear_items.is_empty() {
            let mut options = Vec::new();
            for stack in &gear_items {
                if let Some(gear) = super::content::find_gear(&stack.item_id) {
                    let slot_label = match gear.slot {
                        EquipSlot::Weapon => "Weapon",
                        EquipSlot::Armor => "Armor",
                    };
                    options.push(serenity::CreateSelectMenuOption::new(
                        format!("{} {} [{}]", gear.emoji, gear.name, slot_label),
                        &stack.item_id,
                    ));
                }
            }
            if !options.is_empty() {
                let menu = serenity::CreateSelectMenu::new(
                    format!("dng|{sid}|equip"),
                    serenity::CreateSelectMenuKind::String { options },
                )
                .placeholder("Equip gear...");
                rows.push(serenity::CreateActionRow::SelectMenu(menu));
            }
        }

        // Gear unequip select menu
        build_unequip_menu(owner, sid, &mut rows);

        return rows;
    }

    // ── Primary button row for non-exploring phases ──────────────
    // In room phases (Trap/Treasure/Hallway/Rest/Event/Merchant), label changes to "Continue"
    let explore_label = if is_room_phase { "Continue" } else { "Explore" };

    let buttons = vec![
        serenity::CreateButton::new(format!("dng|{sid}|atk|"))
            .label("Attack")
            .style(serenity::ButtonStyle::Danger)
            .disabled(game_over || !in_combat),
        serenity::CreateButton::new(format!("dng|{sid}|def|"))
            .label("Defend")
            .style(serenity::ButtonStyle::Primary)
            .disabled(game_over || !in_combat),
        serenity::CreateButton::new(format!("dng|{sid}|item|"))
            .label("Items")
            .style(serenity::ButtonStyle::Secondary)
            .disabled(game_over || owner.inventory.slot_count() == 0),
        serenity::CreateButton::new(format!("dng|{sid}|explore|"))
            .label(explore_label)
            .style(serenity::ButtonStyle::Success)
            .disabled(game_over || !exploring),
        serenity::CreateButton::new(format!("dng|{sid}|flee|"))
            .label("Flee")
            .style(serenity::ButtonStyle::Secondary)
            .disabled(game_over || !in_combat),
    ];

    let mut rows = vec![serenity::CreateActionRow::Buttons(buttons)];

    // Multi-enemy target select menu
    if in_combat && session.enemies.len() > 1 && !game_over {
        let target_options: Vec<serenity::CreateSelectMenuOption> = session
            .enemies
            .iter()
            .map(|e| {
                serenity::CreateSelectMenuOption::new(
                    format!("{} (HP {}/{})", e.name, e.hp.max(0), e.max_hp),
                    format!("{}", e.index),
                )
            })
            .collect();

        if !target_options.is_empty() {
            let select = serenity::CreateSelectMenu::new(
                format!("dng|{sid}|atkt|select"),
                serenity::CreateSelectMenuKind::String {
                    options: target_options,
                },
            )
            .placeholder("Target an enemy...");

            rows.push(serenity::CreateActionRow::SelectMenu(select));
        }
    }

    // City rest button + Inv button
    if in_city && !game_over {
        let city_buttons = vec![
            serenity::CreateButton::new(format!("dng|{sid}|rest|"))
                .label("Rest at Inn")
                .style(serenity::ButtonStyle::Success),
            serenity::CreateButton::new(format!("dng|{sid}|inv"))
                .label("Inv")
                .style(serenity::ButtonStyle::Secondary),
        ];
        rows.push(serenity::CreateActionRow::Buttons(city_buttons));
    } else if !game_over {
        // Inv button for non-city, non-exploring phases
        let inv_button = serenity::CreateButton::new(format!("dng|{sid}|inv"))
            .label("Inv")
            .style(serenity::ButtonStyle::Secondary);
        rows.push(serenity::CreateActionRow::Buttons(vec![inv_button]));
    }

    // City hospital — revive dead party members
    if in_city && !game_over && session.mode == SessionMode::Party {
        let dead_members: Vec<(PlayerId, &PlayerState)> = session
            .roster()
            .into_iter()
            .filter(|(_, p)| !p.alive)
            .collect();

        if !dead_members.is_empty() {
            let depth = session.map.position.depth();
            let cost = 25 + (depth * 5) as i32;
            let options: Vec<serenity::CreateSelectMenuOption> = dead_members
                .iter()
                .take(25) // Discord max 25 select options
                .map(|(uid, p)| {
                    serenity::CreateSelectMenuOption::new(
                        format!("Revive {} ({} gold)", p.name, cost),
                        format!("{}", uid.get()),
                    )
                })
                .collect();

            if !options.is_empty() {
                let select = serenity::CreateSelectMenu::new(
                    format!("dng|{sid}|revive"),
                    serenity::CreateSelectMenuKind::String { options },
                )
                .placeholder(format!("Revive at Hospital (cost: {} gold)", cost));
                rows.push(serenity::CreateActionRow::SelectMenu(select));
            }
        }
    }

    // Item select menu (only shown when toggled)
    if session.show_items && !game_over {
        let multi_enemy_combat = in_combat && session.enemies.len() > 1;

        if multi_enemy_combat {
            // Multi-enemy targeted item menu: damage items get one option per alive enemy,
            // non-damage items use the regular untargeted action.
            let mut targeted_options: Vec<serenity::CreateSelectMenuOption> = Vec::new();
            let mut untargeted_options: Vec<serenity::CreateSelectMenuOption> = Vec::new();

            for stack in owner.inventory_as_legacy().iter() {
                if let Some(def) = super::content::find_item(&stack.item_id) {
                    let is_damage = matches!(def.use_effect, Some(UseEffect::DamageEnemy { .. }));
                    if is_damage {
                        // One option per alive enemy
                        for enemy in &session.enemies {
                            targeted_options.push(
                                serenity::CreateSelectMenuOption::new(
                                    format!("{} -> {} (x{})", def.name, enemy.name, stack.qty),
                                    format!("{}|{}", stack.item_id, enemy.index),
                                )
                                .description(truncate_description(
                                    &format!("[{:?}] {}", def.rarity, def.description),
                                )),
                            );
                        }
                    } else {
                        let rarity_label = format!("{:?}", def.rarity);
                        untargeted_options.push(
                            serenity::CreateSelectMenuOption::new(
                                format!("{} (x{})", def.name, stack.qty),
                                format!("{}|{}", stack.item_id, stack.qty),
                            )
                            .description(truncate_description(
                                &format!("[{}] {}", rarity_label, def.description),
                            )),
                        );
                    }
                }
            }

            // Targeted items use useitem_t action
            if !targeted_options.is_empty() {
                let select = serenity::CreateSelectMenu::new(
                    format!("dng|{sid}|useitem_t|select"),
                    serenity::CreateSelectMenuKind::String {
                        options: targeted_options,
                    },
                )
                .placeholder("Use item on target...");
                rows.push(serenity::CreateActionRow::SelectMenu(select));
            }

            // Non-damage items use regular useitem action
            if !untargeted_options.is_empty() {
                let select = serenity::CreateSelectMenu::new(
                    format!("dng|{sid}|useitem|select"),
                    serenity::CreateSelectMenuKind::String {
                        options: untargeted_options,
                    },
                )
                .placeholder("Use item...");
                rows.push(serenity::CreateActionRow::SelectMenu(select));
            }
        } else {
            // Single enemy or non-combat: standard item menu
            let options: Vec<serenity::CreateSelectMenuOption> = owner
                .inventory_as_legacy()
                .iter()
                .filter_map(|s| {
                    super::content::find_item(&s.item_id).map(|def| {
                        let rarity_label = format!("{:?}", def.rarity);
                        serenity::CreateSelectMenuOption::new(
                            format!("{} (x{})", def.name, s.qty),
                            format!("{}|{}", s.item_id, s.qty),
                        )
                        .description(truncate_description(&format!(
                            "[{}] {}",
                            rarity_label, def.description
                        )))
                    })
                })
                .collect();

            if !options.is_empty() {
                let select = serenity::CreateSelectMenu::new(
                    format!("dng|{sid}|useitem|select"),
                    serenity::CreateSelectMenuKind::String { options },
                )
                .placeholder("Select an item...");

                rows.push(serenity::CreateActionRow::SelectMenu(select));
            }
        }
    }

    // Gear equip select menu
    let legacy_inv_main = owner.inventory_as_legacy();
    let gear_items: Vec<_> = legacy_inv_main
        .iter()
        .filter(|s| super::content::find_gear(&s.item_id).is_some())
        .collect();
    if !gear_items.is_empty() && !game_over {
        let mut options = Vec::new();
        for stack in &gear_items {
            if let Some(gear) = super::content::find_gear(&stack.item_id) {
                let slot_label = match gear.slot {
                    EquipSlot::Weapon => "Weapon",
                    EquipSlot::Armor => "Armor",
                };
                options.push(serenity::CreateSelectMenuOption::new(
                    format!("{} {} [{}]", gear.emoji, gear.name, slot_label),
                    &stack.item_id,
                ));
            }
        }
        if !options.is_empty() {
            let menu = serenity::CreateSelectMenu::new(
                format!("dng|{sid}|equip"),
                serenity::CreateSelectMenuKind::String { options },
            )
            .placeholder("Equip gear...");
            rows.push(serenity::CreateActionRow::SelectMenu(menu));
        }
    }

    // Gear unequip select menu
    if !game_over {
        build_unequip_menu(owner, sid, &mut rows);
    }

    // Cleric heal target menu (show if any party Cleric has heals remaining)
    let is_combat_phase =
        session.phase == GamePhase::Combat || session.phase == GamePhase::WaitingForActions;
    let has_cleric_with_heals = session
        .players
        .values()
        .any(|p| p.class == ClassType::Cleric && p.alive && p.heals_used_this_combat < 1);
    if is_combat_phase && has_cleric_with_heals {
        let heal_targets: Vec<_> = session
            .roster()
            .iter()
            .filter(|(_, p)| p.alive)
            .map(|(uid, p)| (*uid, p.name.clone(), p.hp, p.max_hp))
            .collect();
        if !heal_targets.is_empty() {
            let options: Vec<_> = heal_targets
                .iter()
                .map(|(uid, name, hp, max_hp)| {
                    serenity::CreateSelectMenuOption::new(
                        format!("Heal {} (HP {}/{})", name, hp, max_hp),
                        format!("{}", uid.get()),
                    )
                })
                .collect();
            let menu = serenity::CreateSelectMenu::new(
                format!("dng|{sid}|heal"),
                serenity::CreateSelectMenuKind::String { options },
            )
            .placeholder("Heal ally (Cleric)...");
            rows.push(serenity::CreateActionRow::SelectMenu(menu));
        }
    }

    // Merchant/City buy select menu
    if matches!(session.phase, GamePhase::Merchant | GamePhase::City) && !game_over {
        let buy_options: Vec<serenity::CreateSelectMenuOption> = session
            .room
            .merchant_stock
            .iter()
            .filter_map(|offer| {
                if offer.is_gear {
                    super::content::find_gear(&offer.item_id).map(|def| {
                        let slot_label = match def.slot {
                            EquipSlot::Weapon => "Weapon",
                            EquipSlot::Armor => "Armor",
                        };
                        serenity::CreateSelectMenuOption::new(
                            format!(
                                "{} {} [{}] -- {} gold",
                                def.emoji, def.name, slot_label, offer.price
                            ),
                            offer.item_id.clone(),
                        )
                        .description(format!(
                            "[{:?}] +{}dmg +{}def +{}hp",
                            def.rarity, def.bonus_damage, def.bonus_armor, def.bonus_hp
                        ))
                    })
                } else {
                    super::content::find_item(&offer.item_id).map(|def| {
                        serenity::CreateSelectMenuOption::new(
                            format!("{} -- {} gold", def.name, offer.price),
                            offer.item_id.clone(),
                        )
                        .description(truncate_description(&format!(
                            "[{:?}] {}",
                            def.rarity, def.description
                        )))
                    })
                }
            })
            .collect();

        if !buy_options.is_empty() {
            let select = serenity::CreateSelectMenu::new(
                format!("dng|{sid}|buy|select"),
                serenity::CreateSelectMenuKind::String {
                    options: buy_options,
                },
            )
            .placeholder("Buy an item...");

            rows.push(serenity::CreateActionRow::SelectMenu(select));
        }
    }

    // Sell select menu at merchant/city
    if matches!(session.phase, GamePhase::Merchant | GamePhase::City) && !game_over {
        let sell_options: Vec<serenity::CreateSelectMenuOption> = owner
            .inventory_as_legacy()
            .iter()
            .filter_map(|s| {
                let (name, sell_price) = if let Some(gear) = super::content::find_gear(&s.item_id) {
                    let price = super::content::sell_price_for_gear(&s.item_id)?;
                    (format!("{} {} (x{})", gear.emoji, gear.name, s.qty), price)
                } else {
                    let def = super::content::find_item(&s.item_id)?;
                    let price = super::content::sell_price_for_item(&s.item_id)?;
                    (format!("{} (x{})", def.name, s.qty), price)
                };
                Some(serenity::CreateSelectMenuOption::new(
                    format!("{} -- {} gold", name, sell_price),
                    s.item_id.clone(),
                ))
            })
            .collect();

        if !sell_options.is_empty() {
            let select = serenity::CreateSelectMenu::new(
                format!("dng|{sid}|sell|select"),
                serenity::CreateSelectMenuKind::String {
                    options: sell_options,
                },
            )
            .placeholder("Sell an item...");
            rows.push(serenity::CreateActionRow::SelectMenu(select));
        }
    }

    // Gift select menu (Party mode, non-combat phases)
    if session.mode == SessionMode::Party && !game_over && !in_combat && rows.len() < 5 {
        let mut gift_options: Vec<serenity::CreateSelectMenuOption> = Vec::new();
        let party_targets: Vec<(PlayerId, String)> = session
            .roster()
            .iter()
            .filter(|(uid, p)| p.alive && *uid != session.owner)
            .map(|(uid, p)| (*uid, p.name.clone()))
            .collect();

        if !party_targets.is_empty() {
            for stack in owner.inventory_as_legacy().iter() {
                let item_name = super::content::find_item(&stack.item_id)
                    .map(|d| d.name)
                    .or_else(|| super::content::find_gear(&stack.item_id).map(|d| d.name))
                    .unwrap_or(&stack.item_id);
                for (uid, target_name) in &party_targets {
                    gift_options.push(
                        serenity::CreateSelectMenuOption::new(
                            format!("{} -> {}", item_name, target_name),
                            format!("{}|{}", stack.item_id, uid.get()),
                        )
                        .description(truncate_description(&format!(
                            "Gift 1x {} (you have {})",
                            item_name, stack.qty
                        ))),
                    );
                }
            }

            if !gift_options.is_empty() {
                // Discord limits select menus to 25 options
                gift_options.truncate(25);
                let select = serenity::CreateSelectMenu::new(
                    format!("dng|{sid}|gift"),
                    serenity::CreateSelectMenuKind::String {
                        options: gift_options,
                    },
                )
                .placeholder("Gift an item to a party member...");
                rows.push(serenity::CreateActionRow::SelectMenu(select));
            }
        }
    }

    // Story choice buttons
    if session.phase == GamePhase::Event
        && !game_over
        && let Some(ref event) = session.room.story_event
    {
        let story_buttons: Vec<serenity::CreateButton> = event
            .choices
            .iter()
            .enumerate()
            .map(|(i, choice)| {
                serenity::CreateButton::new(format!("dng|{sid}|story|{i}"))
                    .label(&choice.label)
                    .style(serenity::ButtonStyle::Primary)
            })
            .collect();

        if !story_buttons.is_empty() {
            rows.push(serenity::CreateActionRow::Buttons(story_buttons));
        }
    }

    // Crafting menu — city and merchant rooms only, matching the engine gate.
    if !game_over && rows.len() < 5 {
        build_craft_menu(session, owner, sid, &mut rows);
    }

    // Room choice buttons (Trap, Treasure, Rest, Hallway)
    if !game_over {
        // Each entry carries the choice index it maps to, because a gathering
        // room hides nodes the player cannot work yet and a positional index
        // would then point at the wrong seam.
        let simple = |labels: Vec<(&str, serenity::ButtonStyle)>| {
            Some(
                labels
                    .into_iter()
                    .enumerate()
                    .map(|(i, (label, style))| (i as u8, label.to_owned(), style))
                    .collect::<Vec<_>>(),
            )
        };
        let room_choices: Option<Vec<(u8, String, serenity::ButtonStyle)>> = match session.phase {
            GamePhase::Trap => simple(vec![
                ("Disarm", serenity::ButtonStyle::Primary),
                ("Brace", serenity::ButtonStyle::Secondary),
            ]),
            GamePhase::Treasure => simple(vec![
                ("Open Carefully", serenity::ButtonStyle::Primary),
                ("Force Open", serenity::ButtonStyle::Danger),
            ]),
            GamePhase::Rest if session.room.room_type == RoomType::RestShrine => simple(vec![
                ("Rest", serenity::ButtonStyle::Success),
                ("Meditate", serenity::ButtonStyle::Primary),
            ]),
            GamePhase::Hallway => simple(vec![
                ("Move Quickly", serenity::ButtonStyle::Success),
                ("Search", serenity::ButtonStyle::Primary),
            ]),
            GamePhase::Gathering => {
                let skills = &session.player(session.owner).skills;
                Some(
                    session
                        .room
                        .resource_nodes
                        .iter()
                        .enumerate()
                        .filter(|(_, node)| {
                            node.remaining > 0
                                && bevy_dungeon::skills::can_gather(skills, &node.item_ref)
                        })
                        .take(5)
                        .map(|(i, node)| {
                            (
                                i as u8,
                                format!("{} ({})", node.name, node.remaining),
                                serenity::ButtonStyle::Primary,
                            )
                        })
                        .collect::<Vec<_>>(),
                )
            }
            _ => None,
        };

        if let Some(choices) = room_choices {
            let choice_buttons: Vec<serenity::CreateButton> = choices
                .iter()
                .map(|(index, label, style)| {
                    serenity::CreateButton::new(format!("dng|{sid}|room|{index}"))
                        .label(label)
                        .style(*style)
                })
                .collect();
            if !choice_buttons.is_empty() {
                rows.push(serenity::CreateActionRow::Buttons(choice_buttons));
            }
        }
    }

    // City phase — direction buttons as the LAST row (max 5 rows total)
    // Skip on turn 0 (game start) so players interact with the city first
    if in_city && !game_over && session.turn > 0 && rows.len() < 5 {
        rows.push(direction_buttons(session));
    }

    if rows.len() > 5 {
        tracing::warn!(
            short_id = %session.short_id,
            party_size = session.players.len(),
            row_count = rows.len(),
            "render_components produced > 5 rows; truncating to Discord limit"
        );
        rows.truncate(5);
    }

    rows
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::time::Instant;

    const OWNER: PlayerId = PlayerId::new(1);

    /// A session standing at a workable stone node.
    /// A city session holding the makings of a campfire kit.
    fn crafting_session() -> SessionState {
        let mut session = test_session();
        session.phase = GamePhase::City;
        session.room.room_type = RoomType::UndergroundCity;
        let player = session.players.get_mut(&OWNER).unwrap();
        player.inventory = bevy_dungeon::types::inv_from_pairs(&[("log", 3), ("stone", 1)]);
        session
    }

    #[test]
    fn a_city_offers_the_recipes_the_player_can_make() {
        let with_materials = render_components(&crafting_session()).len();

        let mut empty_handed = crafting_session();
        empty_handed.players.get_mut(&OWNER).unwrap().inventory =
            bevy_dungeon::types::inv_from_pairs(&[]);
        let without = render_components(&empty_handed).len();

        assert!(
            with_materials > without,
            "carrying ingredients should add a craft menu ({with_materials} vs {without})"
        );
    }

    #[test]
    fn crafting_is_not_offered_out_in_the_dungeon() {
        let mut session = crafting_session();
        let in_city = render_components(&session).len();
        session.phase = GamePhase::Exploring;
        session.room.room_type = RoomType::Combat;

        let exploring = render_components(&session).len();

        assert_ne!(
            in_city, exploring,
            "the craft menu must not follow the player out of the city"
        );
    }

    fn gathering_session() -> SessionState {
        let mut session = test_session();
        let mut node = bevy_dungeon::proto_bridge::gather_nodes()
            .iter()
            .find(|n| n.item_ref == "stone")
            .expect("professiondb must describe a stone node")
            .clone();
        node.remaining = 3;
        session.room.room_type = RoomType::Resource;
        session.room.resource_nodes = vec![node];
        session.phase = GamePhase::Gathering;
        session
    }

    #[test]
    fn gathering_room_renders_a_button_per_workable_node() {
        let session = gathering_session();

        let rows = render_components(&session);

        assert!(
            !rows.is_empty(),
            "a gathering room must offer something to press"
        );
    }

    #[test]
    fn gathering_room_hides_nodes_the_player_cannot_work() {
        let mut session = gathering_session();
        let mut iron = bevy_dungeon::proto_bridge::gather_nodes()
            .iter()
            .find(|n| n.item_ref == "iron-ore")
            .expect("professiondb must describe an iron node")
            .clone();
        iron.remaining = 3;
        session.room.resource_nodes = vec![iron];

        // The only node needs mining 15 and the player is untrained, so the
        // room must not offer a button that the engine would refuse.
        let before = render_components(&gathering_session()).len();
        let after = render_components(&session).len();

        assert!(
            after < before,
            "an unworkable node should not be offered ({after} rows vs {before})"
        );
    }

    fn test_session() -> SessionState {
        let (id, short_id) = new_short_sid();
        let mut players = HashMap::new();
        players.insert(OWNER, PlayerState::default());

        SessionState {
            id,
            short_id,
            owner: OWNER,
            party: Vec::new(),
            dialogue_memory: Default::default(),
            mode: SessionMode::Solo,
            phase: GamePhase::Exploring,
            created_at: Instant::now(),
            last_action_at: Instant::now(),
            turn: 0,
            players,
            enemies: Vec::new(),
            room: super::super::content::generate_room(0),
            log: Vec::new(),
            show_items: false,
            pending_actions: HashMap::new(),
            map: test_map_default(),
            show_map: false,
            show_inventory: false,
            pending_destination: None,
            enemies_had_first_strike: false,
            quest_journal: QuestJournal::default(),
            active_dialogue: None,
            pursuers: Vec::new(),
        }
    }

    #[test]
    fn hp_bar_full() {
        let bar = hp_bar(50, 50, 10);
        assert!(bar.contains("50/50"));
        assert!(bar.contains("\u{2665}\u{2665}\u{2665}\u{2665}\u{2665}"));
        assert!(!bar.contains("\u{2661}"));
    }

    #[test]
    fn hp_bar_empty() {
        let bar = hp_bar(0, 50, 10);
        assert!(bar.contains("0/50"));
        assert!(bar.contains("\u{2661}\u{2661}\u{2661}\u{2661}\u{2661}"));
        assert!(!bar.contains("\u{2665}"));
    }

    #[test]
    fn hp_bar_half() {
        let bar = hp_bar(25, 50, 10);
        assert!(bar.contains("25/50"));
        assert!(bar.contains("\u{2665}\u{2665}"));
        assert!(bar.contains("\u{2661}\u{2661}\u{2661}"));
    }

    #[test]
    fn hp_bar_negative_clamped() {
        let bar = hp_bar(-5, 50, 10);
        assert!(bar.contains("0/50"));
        assert!(!bar.contains("\u{2665}"));
    }

    #[test]
    fn intent_descriptions() {
        let atk = intent_description(&Intent::Attack { dmg: 5 });
        assert!(atk.contains("5 dmg"));
        assert!(atk.contains("\u{2660}"));
        let charge = intent_description(&Intent::Charge);
        assert!(charge.contains("Charging"));
        assert!(charge.contains("\u{2605}"));
    }

    #[test]
    fn format_effects_empty() {
        assert!(format_effects(&[]).is_none());
    }

    #[test]
    fn format_effects_single() {
        let effects = vec![EffectInstance {
            kind: EffectKind::Poison,
            stacks: 1,
            turns_left: 3,
        }];
        let result = format_effects(&effects).unwrap();
        assert!(result.contains("\u{2622} Poison"));
        assert!(result.contains("3 turns"));
    }

    #[test]
    fn render_embed_exploring() {
        let session = test_session();
        let _embed = render_embed(&session, false);
    }

    #[test]
    fn render_embed_combat() {
        let mut session = test_session();
        session.phase = GamePhase::Combat;
        session.enemies = vec![super::super::content::spawn_enemy(0)];
        let _embed = render_embed(&session, false);
    }

    #[test]
    fn render_embed_game_over() {
        let mut session = test_session();
        session.phase = GamePhase::GameOver(GameOverReason::Victory);
        let _embed = render_embed(&session, false);
    }

    #[test]
    fn render_components_exploring() {
        let session = test_session();
        let components = render_components(&session);
        assert_eq!(components.len(), 2); // direction row + utility row (Items + Inv)
    }

    #[test]
    fn render_components_with_items() {
        let mut session = test_session();
        session.show_items = true;
        session.player_mut(OWNER).inventory = super::super::content::starting_inventory();
        let components = render_components(&session);
        assert!(components.len() >= 3); // direction row + utility row + item select menu
    }

    #[test]
    fn render_components_game_over_disabled() {
        let mut session = test_session();
        session.phase = GamePhase::GameOver(GameOverReason::Defeated);
        let components = render_components(&session);
        assert_eq!(components.len(), 1);
    }

    #[test]
    fn phase_color_exploring_is_green() {
        let session = test_session();
        assert_eq!(phase_color(&session), COLOR_SAFE);
    }

    #[test]
    fn phase_color_combat_is_orange() {
        let mut session = test_session();
        session.phase = GamePhase::Combat;
        assert_eq!(phase_color(&session), COLOR_COMBAT);
    }

    #[test]
    fn phase_color_critical_is_red() {
        let mut session = test_session();
        session.player_mut(OWNER).hp = 5;
        assert_eq!(phase_color(&session), COLOR_CRITICAL);
    }

    #[test]
    fn phase_color_victory_is_gold() {
        let mut session = test_session();
        session.phase = GamePhase::GameOver(GameOverReason::Victory);
        assert_eq!(phase_color(&session), COLOR_VICTORY);
    }

    #[test]
    fn phase_color_rest_is_blue() {
        let mut session = test_session();
        session.phase = GamePhase::Rest;
        assert_eq!(phase_color(&session), COLOR_REST);
    }

    #[test]
    fn phase_color_city_is_purple() {
        let mut session = test_session();
        session.phase = GamePhase::City;
        assert_eq!(phase_color(&session), COLOR_CITY);
    }

    #[test]
    fn render_components_never_exceeds_discord_row_limit() {
        let mut session = test_session();
        session.mode = SessionMode::Party;
        session.phase = GamePhase::Combat;
        session.enemies = (0..3)
            .map(|i| EnemyState {
                name: format!("Goblin {i}"),
                level: 1,
                hp: 10,
                max_hp: 10,
                armor: 0,
                intent: Intent::Attack { dmg: 3 },
                effects: Vec::new(),
                charged: false,
                loot_table_id: "",
                npc_ref: "",
                enraged: false,
                index: i,
                first_strike: false,
                personality: Personality::Feral,
            })
            .collect();
        for slot_id in 2u64..=4u64 {
            let uid = PlayerId::new(slot_id);
            session.party.push(uid);
            let p = PlayerState {
                class: if slot_id == 2 {
                    ClassType::Cleric
                } else {
                    ClassType::Warrior
                },
                ..Default::default()
            };
            session.players.insert(uid, p);
        }
        session.show_items = true;
        let owner_player = session.player_mut(OWNER);
        owner_player.weapon = Some("worn-longsword".to_owned());
        owner_player.armor_gear = Some("battered-chainmail".to_owned());
        owner_player.inventory = super::super::content::starting_inventory();

        let components = render_components(&session);
        assert!(
            components.len() <= 5,
            "render produced {} rows; Discord allows max 5",
            components.len()
        );
    }

    #[test]
    fn render_components_city_has_rest_button() {
        let mut session = test_session();
        session.phase = GamePhase::City;
        session.room.merchant_stock = super::super::content::generate_merchant_stock(3);
        let components = render_components(&session);
        // Button row + rest button row + buy select menu
        assert!(components.len() >= 2);
    }

    #[test]
    fn render_components_combat_no_direction_buttons() {
        let mut session = test_session();
        session.phase = GamePhase::Combat;
        session.enemies = vec![EnemyState {
            name: "Goblin".to_owned(),
            level: 1,
            hp: 10,
            max_hp: 10,
            armor: 0,
            intent: Intent::Attack { dmg: 3 },
            effects: Vec::new(),
            charged: false,
            loot_table_id: "",
            npc_ref: "",
            enraged: false,
            index: 0,
            first_strike: false,
            personality: Personality::Feral,
        }];
        let components = render_components(&session);
        // First row should be combat buttons (Attack/Defend/Items/Explore/Flee), not direction buttons
        assert!(!components.is_empty());
        // Direction button custom IDs contain "mv|" — verify none are present
        let all_json = format!("{:?}", components);
        assert!(
            !all_json.contains("|mv|"),
            "combat phase should not contain direction buttons"
        );
    }

    #[test]
    fn render_components_city_no_direction_at_start() {
        let mut session = test_session();
        session.phase = GamePhase::City;
        session.turn = 0; // game start
        let components = render_components(&session);
        let all_json = format!("{:?}", components);
        assert!(
            !all_json.contains("|mv|"),
            "city phase at turn 0 should not show direction buttons"
        );
    }

    #[test]
    fn render_components_city_has_direction_after_exploring() {
        let mut session = test_session();
        session.phase = GamePhase::City;
        session.turn = 5; // player has explored
        let components = render_components(&session);
        let all_json = format!("{:?}", components);
        assert!(
            all_json.contains("|mv|"),
            "city phase after turn 0 should show direction buttons"
        );
    }

    // ── HP bar edge cases ─────────────────────────────────────────

    #[test]
    fn hp_bar_max_zero() {
        // max_hp = 0 should not panic (division by zero guard)
        let bar = hp_bar(0, 0, 10);
        assert!(bar.contains("0/0"));
    }

    #[test]
    fn hp_bar_current_exceeds_max() {
        // Known limitation: current > max causes filled_hearts > total_hearts.
        // This is a caller bug (should never happen in practice).
        // Verify it panics due to negative usize rather than silently corrupting.
        let result = std::panic::catch_unwind(|| hp_bar(60, 50, 10));
        assert!(
            result.is_err(),
            "hp_bar with current > max should panic (capacity overflow)"
        );
    }

    #[test]
    fn hp_bar_large_values() {
        let bar = hp_bar(1000, 1000, 10);
        assert!(bar.contains("1000/1000"));
    }

    #[test]
    fn hp_bar_one_point_per_heart() {
        let bar = hp_bar(3, 5, 1);
        assert!(bar.contains("3/5"));
        // 3 filled, 2 empty
        assert!(bar.contains("\u{2665}\u{2665}\u{2665}"));
        assert!(bar.contains("\u{2661}\u{2661}"));
    }

    // ── Progress bar edge cases ───────────────────────────────────

    #[test]
    fn progress_bar_max_zero() {
        // max = 0 should not panic (ratio defaults to 0.0)
        let bar = progress_bar("XP", 0, 0, 10);
        assert!(bar.contains("0/0"));
    }

    #[test]
    fn progress_bar_current_exceeds_max() {
        // current > max should clamp ratio, not overflow
        let bar = progress_bar("XP", 150, 100, 10);
        assert!(bar.contains("150/100"));
    }

    #[test]
    fn progress_bar_width_zero() {
        let bar = progress_bar("XP", 50, 100, 0);
        assert!(bar.contains("50/100"));
    }

    #[test]
    fn progress_bar_full() {
        let bar = progress_bar("XP", 100, 100, 10);
        assert!(bar.contains("100/100"));
    }

    // ── Intent description — all variants ─────────────────────────

    #[test]
    fn intent_description_heavy_attack() {
        let desc = intent_description(&Intent::HeavyAttack { dmg: 10 });
        assert!(desc.contains("10 dmg"));
        assert!(desc.contains("Heavy"));
    }

    #[test]
    fn intent_description_defend() {
        let desc = intent_description(&Intent::Defend { armor: 5 });
        assert!(desc.contains("+5 armor"));
        assert!(desc.contains("Brace"));
    }

    #[test]
    fn intent_description_flee() {
        let desc = intent_description(&Intent::Flee);
        assert!(desc.contains("Retreating"));
    }

    #[test]
    fn intent_description_debuff() {
        let desc = intent_description(&Intent::Debuff {
            effect: EffectKind::Poison,
            stacks: 2,
            turns: 3,
        });
        assert!(desc.contains("Poison"));
        assert!(desc.contains("x2"));
        assert!(desc.contains("3 turns"));
    }

    #[test]
    fn intent_description_aoe_attack() {
        let desc = intent_description(&Intent::AoeAttack { dmg: 8 });
        assert!(desc.contains("8 dmg"));
        assert!(desc.contains("AoE"));
    }

    #[test]
    fn intent_description_heal_self() {
        let desc = intent_description(&Intent::HealSelf { amount: 15 });
        assert!(desc.contains("+15 HP"));
        assert!(desc.contains("Heal"));
    }

    // ── Format effects edge cases ─────────────────────────────────

    #[test]
    fn format_effects_multi_stacked() {
        let effects = vec![
            EffectInstance {
                kind: EffectKind::Poison,
                stacks: 2,
                turns_left: 3,
            },
            EffectInstance {
                kind: EffectKind::Burning,
                stacks: 1,
                turns_left: 2,
            },
            EffectInstance {
                kind: EffectKind::Sharpened,
                stacks: 1,
                turns_left: 1,
            },
        ];
        let result = format_effects(&effects).unwrap();
        assert!(result.contains("Poison"));
        assert!(result.contains("x2"));
        assert!(result.contains("Burning"));
        assert!(result.contains("Sharp"));
        // Effects are comma-separated
        assert_eq!(result.matches(',').count(), 2);
    }

    #[test]
    fn format_effects_all_kinds() {
        // Verify every EffectKind has a label without panicking
        let all_kinds = vec![
            EffectInstance {
                kind: EffectKind::Poison,
                stacks: 1,
                turns_left: 1,
            },
            EffectInstance {
                kind: EffectKind::Burning,
                stacks: 1,
                turns_left: 1,
            },
            EffectInstance {
                kind: EffectKind::Bleed,
                stacks: 1,
                turns_left: 1,
            },
            EffectInstance {
                kind: EffectKind::Shielded,
                stacks: 1,
                turns_left: 1,
            },
            EffectInstance {
                kind: EffectKind::Weakened,
                stacks: 1,
                turns_left: 1,
            },
            EffectInstance {
                kind: EffectKind::Stunned,
                stacks: 1,
                turns_left: 1,
            },
            EffectInstance {
                kind: EffectKind::Sharpened,
                stacks: 1,
                turns_left: 1,
            },
            EffectInstance {
                kind: EffectKind::Thorns,
                stacks: 1,
                turns_left: 1,
            },
        ];
        let result = format_effects(&all_kinds).unwrap();
        assert!(result.contains("Poison"));
        assert!(result.contains("Burning"));
        assert!(result.contains("Bleed"));
        assert!(result.contains("Shielded"));
        assert!(result.contains("Weakened"));
        assert!(result.contains("Stunned"));
        assert!(result.contains("Sharp"));
        assert!(result.contains("Thorns"));
    }

    #[test]
    fn format_effects_single_stack_no_x_prefix() {
        let effects = vec![EffectInstance {
            kind: EffectKind::Poison,
            stacks: 1,
            turns_left: 3,
        }];
        let result = format_effects(&effects).unwrap();
        // stacks=1 should NOT show "x1"
        assert!(!result.contains("x1"));
        assert!(result.contains("3 turns"));
    }

    // ── Render embed — phase coverage ─────────────────────────────

    #[test]
    fn render_embed_merchant() {
        let mut session = test_session();
        session.phase = GamePhase::Merchant;
        session.room.merchant_stock = super::super::content::generate_merchant_stock(3);
        let _embed = render_embed(&session, false);
    }

    #[test]
    fn render_embed_city() {
        let mut session = test_session();
        session.phase = GamePhase::City;
        session.room.merchant_stock = super::super::content::generate_merchant_stock(3);
        let _embed = render_embed(&session, false);
    }

    #[test]
    fn render_embed_event() {
        let mut session = test_session();
        session.phase = GamePhase::Event;
        session.room.story_event = Some(StoryEvent {
            prompt: "A glowing orb floats before you.".to_owned(),
            choices: vec![
                StoryChoice {
                    label: "Touch it".to_owned(),
                    description: "Reach out.".to_owned(),
                },
                StoryChoice {
                    label: "Avoid it".to_owned(),
                    description: "Step back.".to_owned(),
                },
            ],
        });
        let _embed = render_embed(&session, false);
    }

    #[test]
    fn render_embed_waiting_for_actions() {
        let member = PlayerId::new(2);
        let mut session = test_session();
        session.mode = SessionMode::Party;
        session.party = vec![member];
        session.players.insert(
            member,
            PlayerState {
                name: "Bob".to_owned(),
                ..PlayerState::default()
            },
        );
        session.phase = GamePhase::WaitingForActions;
        session.enemies = vec![super::super::content::spawn_enemy(0)];
        let _embed = render_embed(&session, false);
    }

    #[test]
    fn render_embed_game_over_escaped() {
        let mut session = test_session();
        session.phase = GamePhase::GameOver(GameOverReason::Escaped);
        let _embed = render_embed(&session, false);
    }

    #[test]
    fn render_embed_game_over_expired() {
        let mut session = test_session();
        session.phase = GamePhase::GameOver(GameOverReason::Expired);
        let _embed = render_embed(&session, false);
    }

    #[test]
    fn render_embed_game_over_defeated() {
        let mut session = test_session();
        session.phase = GamePhase::GameOver(GameOverReason::Defeated);
        let _embed = render_embed(&session, false);
    }

    #[test]
    fn render_embed_with_card_flag() {
        let session = test_session();
        // Both paths should not panic
        let _without = render_embed(&session, false);
        let _with = render_embed(&session, true);
    }

    #[test]
    fn render_embed_party_mode_multiple_players() {
        let member = PlayerId::new(2);
        let mut session = test_session();
        session.mode = SessionMode::Party;
        session.party = vec![member];
        session.players.insert(
            member,
            PlayerState {
                name: "Bob".to_owned(),
                class: ClassType::Rogue,
                member_status: MemberStatusTag::Member {
                    username: "bob123".to_owned(),
                },
                ..PlayerState::default()
            },
        );
        let _embed = render_embed(&session, false);
    }

    #[test]
    fn render_embed_with_effects_on_player() {
        let mut session = test_session();
        session.player_mut(OWNER).effects.push(EffectInstance {
            kind: EffectKind::Poison,
            stacks: 2,
            turns_left: 3,
        });
        session.player_mut(OWNER).effects.push(EffectInstance {
            kind: EffectKind::Sharpened,
            stacks: 1,
            turns_left: 2,
        });
        let _embed = render_embed(&session, false);
    }

    #[test]
    fn render_embed_dead_player() {
        let mut session = test_session();
        session.player_mut(OWNER).alive = false;
        session.player_mut(OWNER).hp = 0;
        session.phase = GamePhase::GameOver(GameOverReason::Defeated);
        let _embed = render_embed(&session, false);
    }

    #[test]
    fn render_embed_with_log_entries() {
        let mut session = test_session();
        for i in 0..10 {
            session.log.push(format!("Log entry {}", i));
        }
        // Should only display last 5
        let _embed = render_embed(&session, false);
    }

    #[test]
    fn render_embed_room_modifiers() {
        let mut session = test_session();
        session.room.modifiers = vec![
            RoomModifier::Fog {
                accuracy_penalty: 0.15,
            },
            RoomModifier::Cursed {
                dmg_multiplier: 1.25,
            },
        ];
        let _embed = render_embed(&session, false);
    }

    #[test]
    fn render_embed_room_hazards() {
        let mut session = test_session();
        session.room.hazards = vec![
            Hazard::Spikes { dmg: 5 },
            Hazard::Gas {
                effect: EffectKind::Poison,
                stacks: 1,
                turns: 2,
            },
        ];
        let _embed = render_embed(&session, false);
    }

    // ── Render components — phase coverage ────────────────────────

    #[test]
    fn render_components_merchant_has_buy_menu() {
        let mut session = test_session();
        session.phase = GamePhase::Merchant;
        session.room.merchant_stock = super::super::content::generate_merchant_stock(3);
        let components = render_components(&session);
        let all_json = format!("{:?}", components);
        assert!(all_json.contains("|buy|"), "merchant should have buy menu");
    }

    #[test]
    fn render_components_event_has_story_buttons() {
        let mut session = test_session();
        session.phase = GamePhase::Event;
        session.room.story_event = Some(StoryEvent {
            prompt: "A fork in the path.".to_owned(),
            choices: vec![
                StoryChoice {
                    label: "Left".to_owned(),
                    description: "Go left.".to_owned(),
                },
                StoryChoice {
                    label: "Right".to_owned(),
                    description: "Go right.".to_owned(),
                },
            ],
        });
        let components = render_components(&session);
        let all_json = format!("{:?}", components);
        assert!(
            all_json.contains("|story|"),
            "event should have story buttons"
        );
    }

    #[test]
    fn render_components_trap_has_room_choices() {
        let mut session = test_session();
        session.phase = GamePhase::Trap;
        let components = render_components(&session);
        let all_json = format!("{:?}", components);
        assert!(
            all_json.contains("|room|"),
            "trap should have room choice buttons"
        );
    }

    #[test]
    fn render_components_rest_shrine_has_choices() {
        let mut session = test_session();
        session.phase = GamePhase::Rest;
        session.room.room_type = RoomType::RestShrine;
        let components = render_components(&session);
        let all_json = format!("{:?}", components);
        assert!(
            all_json.contains("|room|"),
            "rest shrine should have choice buttons"
        );
    }

    #[test]
    fn render_components_multi_enemy_has_target_select() {
        let mut session = test_session();
        session.phase = GamePhase::Combat;
        session.enemies = vec![
            EnemyState {
                name: "Slime A".to_owned(),
                level: 1,
                hp: 10,
                max_hp: 10,
                armor: 0,
                intent: Intent::Attack { dmg: 3 },
                effects: Vec::new(),
                charged: false,
                loot_table_id: "",
                npc_ref: "",
                enraged: false,
                index: 0,
                first_strike: false,
                personality: Personality::Feral,
            },
            EnemyState {
                name: "Slime B".to_owned(),
                level: 1,
                hp: 10,
                max_hp: 10,
                armor: 0,
                intent: Intent::Attack { dmg: 3 },
                effects: Vec::new(),
                charged: false,
                loot_table_id: "",
                npc_ref: "",
                enraged: false,
                index: 1,
                first_strike: false,
                personality: Personality::Feral,
            },
        ];
        let components = render_components(&session);
        let all_json = format!("{:?}", components);
        assert!(
            all_json.contains("|atkt|"),
            "multi-enemy combat should have target select"
        );
    }

    // ── Phase color additional coverage ───────────────────────────

    #[test]
    fn phase_color_trap_is_combat() {
        let mut session = test_session();
        session.phase = GamePhase::Trap;
        assert_eq!(phase_color(&session), COLOR_COMBAT);
    }

    #[test]
    fn phase_color_treasure_is_gold() {
        let mut session = test_session();
        session.phase = GamePhase::Treasure;
        assert_eq!(phase_color(&session), COLOR_VICTORY);
    }

    #[test]
    fn phase_color_hallway_is_green() {
        let mut session = test_session();
        session.phase = GamePhase::Hallway;
        assert_eq!(phase_color(&session), COLOR_SAFE);
    }

    #[test]
    fn phase_color_waiting_for_actions_is_combat() {
        let mut session = test_session();
        session.phase = GamePhase::WaitingForActions;
        assert_eq!(phase_color(&session), COLOR_COMBAT);
    }

    #[test]
    fn phase_color_game_over_defeated_is_grey() {
        let mut session = test_session();
        session.phase = GamePhase::GameOver(GameOverReason::Defeated);
        assert_eq!(phase_color(&session), COLOR_GAME_OVER);
    }

    #[test]
    fn phase_color_game_over_escaped_is_grey() {
        let mut session = test_session();
        session.phase = GamePhase::GameOver(GameOverReason::Escaped);
        assert_eq!(phase_color(&session), COLOR_GAME_OVER);
    }

    // ── Inventory button tests ──────────────────────────────────────

    #[test]
    fn render_components_exploring_has_inv_button() {
        let session = test_session();
        let components = render_components(&session);
        let all_json = format!("{:?}", components);
        assert!(
            all_json.contains("|inv"),
            "exploring should have Inv button"
        );
    }

    #[test]
    fn render_components_combat_has_inv_button() {
        let mut session = test_session();
        session.phase = GamePhase::Combat;
        session.enemies = vec![EnemyState {
            name: "Slime".to_owned(),
            level: 1,
            hp: 20,
            max_hp: 20,
            armor: 0,
            intent: Intent::Attack { dmg: 5 },
            effects: Vec::new(),
            charged: false,
            loot_table_id: "slime",
            npc_ref: "",
            enraged: false,
            index: 0,
            first_strike: false,
            personality: Personality::Feral,
        }];
        let components = render_components(&session);
        let all_json = format!("{:?}", components);
        assert!(all_json.contains("|inv"), "combat should have Inv button");
    }

    #[test]
    fn render_components_city_has_inv_button() {
        let mut session = test_session();
        session.phase = GamePhase::City;
        let components = render_components(&session);
        let all_json = format!("{:?}", components);
        assert!(all_json.contains("|inv"), "city should have Inv button");
    }

    #[test]
    fn render_components_merchant_has_inv_button() {
        let mut session = test_session();
        session.phase = GamePhase::Merchant;
        session.room.merchant_stock = vec![MerchantOffer {
            item_id: "potion".to_owned(),
            price: 10,
            is_gear: false,
        }];
        let components = render_components(&session);
        let all_json = format!("{:?}", components);
        assert!(all_json.contains("|inv"), "merchant should have Inv button");
    }

    #[test]
    fn render_components_game_over_no_inv_button() {
        let mut session = test_session();
        session.phase = GamePhase::GameOver(GameOverReason::Defeated);
        let components = render_components(&session);
        let all_json = format!("{:?}", components);
        assert!(
            !all_json.contains("|inv"),
            "game over should NOT have Inv button"
        );
    }

    // ── Roster / embed field format tests ───────────────────────────

    /// Build roster parts the same way render_embed does, for testing.
    fn build_roster_parts(session: &SessionState) -> Vec<String> {
        session
            .roster()
            .iter()
            .enumerate()
            .map(|(i, (_, player))| match &player.member_status {
                MemberStatusTag::Member { username } => {
                    format!(
                        "[{}] {} — [kbve.com/@{}](https://kbve.com/@{})",
                        i + 1,
                        player.name,
                        username,
                        username
                    )
                }
                MemberStatusTag::Guest => format!("[{}] {} (Guest)", i + 1, player.name),
            })
            .collect()
    }

    #[test]
    fn roster_field_member_has_clickable_link() {
        let mut session = test_session();
        session.player_mut(OWNER).name = "Fudster".to_owned();
        session.player_mut(OWNER).member_status = MemberStatusTag::Member {
            username: "fudster".to_owned(),
        };

        let parts = build_roster_parts(&session);
        assert_eq!(parts.len(), 1);
        assert!(
            parts[0].contains("[kbve.com/@fudster](https://kbve.com/@fudster)"),
            "member should have markdown link, got: {}",
            parts[0]
        );
        assert!(parts[0].starts_with("[1]"), "should start with [1]");
        assert!(parts[0].contains("Fudster"), "should contain player name");
    }

    #[test]
    fn roster_field_guest_no_link() {
        let mut session = test_session();
        session.player_mut(OWNER).name = "RandomGuy".to_owned();
        session.player_mut(OWNER).member_status = MemberStatusTag::Guest;

        let parts = build_roster_parts(&session);
        assert_eq!(parts.len(), 1);
        assert!(
            parts[0].contains("(Guest)"),
            "guest should show (Guest), got: {}",
            parts[0]
        );
        assert!(
            !parts[0].contains("kbve.com"),
            "guest should not have kbve link"
        );
    }

    #[test]
    fn roster_field_party_ordering_and_mixed_status() {
        let mut session = test_session();
        session.player_mut(OWNER).name = "Leader".to_owned();
        session.player_mut(OWNER).member_status = MemberStatusTag::Member {
            username: "leader".to_owned(),
        };

        // Add party member (guest)
        let p2 = PlayerId::new(2);
        let player2 = PlayerState {
            name: "GuestBob".to_owned(),
            member_status: MemberStatusTag::Guest,
            ..Default::default()
        };
        session.players.insert(p2, player2);
        session.party.push(p2);

        // Add party member (member)
        let p3 = PlayerId::new(3);
        let mut player3 = PlayerState {
            name: "MemberAlice".to_owned(),
            ..Default::default()
        };
        player3.member_status = MemberStatusTag::Member {
            username: "alice".to_owned(),
        };
        session.players.insert(p3, player3);
        session.party.push(p3);

        let parts = build_roster_parts(&session);
        assert_eq!(parts.len(), 3);

        // Owner is always [1]
        assert!(parts[0].starts_with("[1]"));
        assert!(parts[0].contains("Leader"));
        assert!(parts[0].contains("kbve.com/@leader"));

        // Second player is [2] guest
        assert!(parts[1].starts_with("[2]"));
        assert!(parts[1].contains("GuestBob"));
        assert!(parts[1].contains("(Guest)"));

        // Third player is [3] member
        assert!(parts[2].starts_with("[3]"));
        assert!(parts[2].contains("MemberAlice"));
        assert!(parts[2].contains("kbve.com/@alice"));
    }

    // ── Gift select menu tests ──────────────────────────────────────

    fn party_session_for_gift() -> SessionState {
        let member = PlayerId::new(2);
        let mut session = test_session();
        session.mode = SessionMode::Party;
        session.party = vec![member];
        session.players.insert(
            member,
            PlayerState {
                name: "Bob".to_owned(),
                ..PlayerState::default()
            },
        );
        session.player_mut(OWNER).inventory = inv_from_pairs(&[("potion", 3)]);
        session
    }

    #[test]
    fn gift_menu_shown_in_party_looting() {
        let mut session = party_session_for_gift();
        session.phase = GamePhase::Looting;
        let components = render_components(&session);
        let all_json = format!("{:?}", components);
        assert!(
            all_json.contains("|gift"),
            "party looting should show gift menu"
        );
    }

    #[test]
    fn gift_menu_not_shown_in_exploring_early_return() {
        // Exploring has an early return path before the gift menu section
        let mut session = party_session_for_gift();
        session.phase = GamePhase::Exploring;
        let components = render_components(&session);
        let all_json = format!("{:?}", components);
        // Gift menu is in the non-exploring code path, so exploring won't have it
        assert!(
            !all_json.contains("|gift"),
            "exploring early-return path should not include gift menu"
        );
    }

    #[test]
    fn gift_menu_shown_in_party_city() {
        let mut session = party_session_for_gift();
        session.phase = GamePhase::City;
        let components = render_components(&session);
        let all_json = format!("{:?}", components);
        assert!(
            all_json.contains("|gift"),
            "party city should show gift menu"
        );
    }

    #[test]
    fn gift_menu_hidden_in_solo_mode() {
        let mut session = party_session_for_gift();
        session.mode = SessionMode::Solo;
        session.phase = GamePhase::Exploring;
        let components = render_components(&session);
        let all_json = format!("{:?}", components);
        assert!(
            !all_json.contains("|gift"),
            "solo mode should NOT show gift menu"
        );
    }

    #[test]
    fn gift_menu_hidden_during_combat() {
        let mut session = party_session_for_gift();
        session.phase = GamePhase::Combat;
        session.enemies = vec![EnemyState {
            name: "Slime".to_owned(),
            level: 1,
            hp: 10,
            max_hp: 10,
            armor: 0,
            intent: Intent::Attack { dmg: 3 },
            effects: Vec::new(),
            charged: false,
            loot_table_id: "",
            npc_ref: "",
            enraged: false,
            index: 0,
            first_strike: false,
            personality: Personality::Feral,
        }];
        let components = render_components(&session);
        let all_json = format!("{:?}", components);
        assert!(
            !all_json.contains("|gift"),
            "combat should NOT show gift menu"
        );
    }

    #[test]
    fn gift_menu_hidden_during_game_over() {
        let mut session = party_session_for_gift();
        session.phase = GamePhase::GameOver(GameOverReason::Defeated);
        let components = render_components(&session);
        let all_json = format!("{:?}", components);
        assert!(
            !all_json.contains("|gift"),
            "game over should NOT show gift menu"
        );
    }

    #[test]
    fn gift_menu_hidden_when_no_items() {
        let mut session = party_session_for_gift();
        session.phase = GamePhase::Exploring;
        session.player_mut(OWNER).inventory.clear();
        let components = render_components(&session);
        let all_json = format!("{:?}", components);
        assert!(
            !all_json.contains("|gift"),
            "empty inventory should NOT show gift menu"
        );
    }

    #[test]
    fn gift_menu_hidden_when_no_other_alive_party_members() {
        let mut session = party_session_for_gift();
        session.phase = GamePhase::Exploring;
        let member = PlayerId::new(2);
        session.player_mut(member).alive = false;
        let components = render_components(&session);
        let all_json = format!("{:?}", components);
        assert!(
            !all_json.contains("|gift"),
            "no alive party members should NOT show gift menu"
        );
    }

    #[test]
    fn gift_menu_contains_item_and_target() {
        let mut session = party_session_for_gift();
        session.phase = GamePhase::City;
        let components = render_components(&session);
        let all_json = format!("{:?}", components);
        // Value format is "item_id|target_uid"
        let member_id = PlayerId::new(2).get();
        let expected_value = format!("potion|{}", member_id);
        assert!(
            all_json.contains(&expected_value),
            "gift option should contain item_id|target_uid, expected: {}, got: {}",
            expected_value,
            all_json
        );
    }

    #[test]
    fn gift_menu_shown_in_merchant_phase() {
        let mut session = party_session_for_gift();
        session.phase = GamePhase::Merchant;
        let components = render_components(&session);
        let all_json = format!("{:?}", components);
        assert!(
            all_json.contains("|gift"),
            "party merchant should show gift menu"
        );
    }

    #[test]
    fn gift_menu_shown_in_rest_phase() {
        let mut session = party_session_for_gift();
        session.phase = GamePhase::Rest;
        let components = render_components(&session);
        let all_json = format!("{:?}", components);
        assert!(
            all_json.contains("|gift"),
            "party rest should show gift menu"
        );
    }
}
