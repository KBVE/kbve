import { Vector3 } from 'three';
import { GIRTH } from '../foe';
import { Enemy, Struck, looked, seen, targets, type Game, type System } from '../game';
import { BLADE, COSTS, WARDS, type Met, type Ward } from '../guard';
import { OFF, SWORD } from '../pack';
import { Tile } from '../room';
import { made } from '../shield';
import { chip } from '../strike';
import { PROPS } from '../props';
import { WARDED } from '../wear';
import { batter } from '../wreck';
import { wears } from './wear';
import { words } from '../words';

/** How far a guard that gives way throws the view, in radians. */
const JOLT = [0.07, 0.05, 0.1];
/** When in a shove the shield lands, of the whole; how far off, in metres; and how far round, as a cosine. */
export const LANDS = 0.4;
const REACH = 1.5;
const ROUND = 0.6;
/** How many sword blows of push it has, what it takes of a limb, and how long it puts someone off, in seconds. */
const PUSH = 1.7;
const HARM = 0.2;
const REELS = 0.85;
/** How long the hands are held up by it, in seconds. */
const STOP = 0.07;
/** How far off the chips fly from, in metres. */
const CHIPS = 0.75;

/** What the player would ward off a blow with, if anything. */
export function warding({ hands, pack, shield }: Game): Ward | null {
	if (pack.shield && shield.up) return WARDS[pack.shield];
	return hands.armed && hands.pole !== 'wand' && !pack.shield ? BLADE : null;
}

/** Has a blow that goes `way` meet what the player holds up. Returns what becomes of it, or null if it gets through. */
export function ward(game: Game, way: { x: number; z: number }, cost: number): Met | null {
	const { feet, guard, jolt, me, shards, shield } = game;
	const by = warding(game);
	const [x, z] = [Math.sin(me.yaw), Math.cos(me.yaw)];
	if (!by || !game.blocking || (x * way.x + z * way.z) / (Math.hypot(way.x, way.z) || 1) < by.wide) return null;
	const met = guard.meet(cost, by);
	if (!met) return null;
	shield.struck = 1;
	const iron = !game.pack.shield || made(game.pack.shield).plated !== undefined;
	const at = new Vector3(feet.x - x * CHIPS, feet.y + 1.3, feet.z - z * CHIPS);
	shards.burst(at, new Vector3(-x, 0, -z), met === 'holds' ? 2 : 7, iron ? Tile.steel : Tile.timber);
	if (met !== 'turns' && wears(game, game.pack.shield ? OFF : SWORD, cost * WARDED)) return met;
	if (met === 'breaks') {
		game.blocking = false;
		jolt.set(JOLT[0], JOLT[1], JOLT[2]);
		game.pack.news.push(words('news.guard_broken'));
	}
	return met;
}

/** Keeps the player's guard, and shoves with the shield. */
export function guarding(game: Game): System {
	const { feet, guard, hands, keys, life, pack, shield, warren } = game;
	const { camera } = game.stage;
	const look = new Vector3();

	function land(): void {
		camera.getWorldDirection(look).setY(0).normalize();
		let hits = false;
		for (const e of targets(game)) {
			const on = Struck[e];
			const way = new Vector3(on.at.x - feet.x, 0, on.at.z - feet.z);
			if (on.fallen || way.length() > REACH + (on.post ? 0 : on.size) || way.normalize().dot(look) < ROUND || !seen(game, on.middle)) continue;
			hits = true;
			on.hit(way, PUSH, on.middle);
			const limb = on.limbs.find((l) => l.name === 'chest' && l.health > 0);
			chip(game, on, on.middle, way, 0.5);
			if (limb) on.cut(limb, HARM, way);
			if (!Enemy[e]) continue;
			Enemy[e].reel(REELS);
			game.fray?.turn(e, REELS);
		}
		const prop = hits ? null : looked(game);
		if (prop && PROPS[prop.kind].blows) {
			const on = warren.facing(prop, feet);
			if (Math.hypot(on.x - feet.x, on.z - feet.z) < REACH + GIRTH) {
				hits = true;
				batter(game, prop, new Vector3(on.x, (prop.y ?? 0) + PROPS[prop.kind].h * 0.6, on.z), look.clone());
			}
		}
		if (!hits) return;
		shield.struck = 1;
		wears(game, OFF, COSTS.shove * WARDED);
		game.stopped = STOP;
		game.jolt.x = 0.02;
	}

	return (dt) => {
		const { asks } = shield;
		shield.asks = false;
		if (life.dead !== null) guard.renew();
		const by = warding(game);
		const down = guard.broken > 0;
		if (down) game.blocking = false;
		guard.update(dt, game.blocking && by !== null, by ?? (pack.shield ? WARDS[pack.shield] : BLADE));
		// Whoever still asks for it has it up again.
		if (down && !guard.broken && keys.has('Block') && by) game.blocking = true;

		if (shield.shove && (!pack.shield || !shield.up || down)) shield.shove = null;
		if (asks && !shield.shove && by?.shoves && game.blocking && !hands.move && guard.spend(COSTS.shove, by)) shield.shove = { t: 0, long: by.shoves, landed: false };
		const { shove } = shield;
		if (!shove) return;
		shove.t += (game.stopped > 0 ? dt * 0.1 : dt) / shove.long;
		if (!shove.landed && shove.t >= LANDS) {
			shove.landed = true;
			land();
		}
		if (shove.t >= 1) shield.shove = null;
	};
}
