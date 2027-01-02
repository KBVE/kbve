import { query } from 'bitecs';
import { Vector3 } from 'three';
import { Beast } from '../beast';
import { Bulk, Enemy, Hide, In, Side, Struck, here, seen, type Game, type System } from '../game';
import { suffered } from '../hurts';
import { BARS, Tallies, bar, drain, type Bar, type Whose } from '../tallies';
import { Wolf } from '../wolf';
import { Spider } from '../spider';

/** How far off a bar is seen, in metres, for how long after a hurt or a look, how long it takes to go, and how often it is asked whether a wall is before it, in seconds. */
const FAR = 18;
const STAYS = 6;
const GOES = 0.35;
const ASKS = 0.2;
/** How high over the ground they are on a bar is, in metres, and how far under the ceiling one that hangs there has it. */
const OVER = { person: 2.05, wolf: 1.25, spider: 0.6 };

interface Shown {
	of: object;
	bar: Bar;
	/** For how much longer it is shown, and until it is asked again whether it is in view. */
	stays: number;
	asks: number;
	clear: boolean;
}

/** Shows what everyone near loses as numbers off the wound, and what foes have left as a bar over them, once they are hurt or looked at. */
export function tallies(game: Game): System {
	const { feet, stage } = game;
	const all = new Tallies();
	all.ready(stage.renderer);
	const shown = new Map<number, Shown>();
	/** What each had left when last looked at: another player's blow is only known by that. */
	const had = new WeakMap<object, number>();
	const eye = new Vector3();
	let place = here(game);
	stage.under = (renderer) => {
		if (game.awake && !game.map && game.life.dead === null) all.draw(renderer, stage.camera, game.brow);
	};

	return (dt) => {
		const hurts = suffered();
		if (place !== here(game) || game.realm.in) {
			place = here(game);
			shown.clear();
			return all.clear();
		}
		const near: number[] = [];
		const struck = new Set(hurts.map((h) => h.of));
		const whose = new Map<object, Whose>();
		for (const e of new Set([...query(game.ecs, [Struck, In]), ...query(game.ecs, [Enemy, In]), ...query(game.ecs, [Hide, Bulk, In]), ...game.minions.map((m) => m.e)])) {
			if (In[e] !== place) continue;
			const at = Enemy[e]?.at ?? Struck[e]?.at ?? Bulk[e]?.at;
			if (!at || Math.hypot(at.x - feet.x, at.z - feet.z) > FAR) continue;
			const who = Struck[e] ?? Enemy[e];
			const of = game.minions.find((m) => m.e === e) ?? who ?? Hide[e];
			if (struck.has(of)) whose.set(of, Side[e] === 'foe' ? 'foe' : 'friend');
			// What lies in a great hall has its own at the top, and friends are in globes.
			if (!who || Side[e] !== 'foe' || who instanceof Beast) continue;
			let s = shown.get(e);
			if (s && s.of !== who) s = undefined;
			const was = had.get(who) ?? (struck.has(who) ? 1 : who.left);
			had.set(who, who.left);
			const hurt = struck.has(who) || who.left < was - 1e-3;
			const wants = who.left > 0 && (game.sights === e || (hurt && was > 0));
			if (!s) {
				if (!wants && !(hurt && was > 0)) continue;
				shown.set(e, (s = { of: who, bar: bar(who.left), stays: who.left > 0 ? 0 : GOES * 2, asks: 0, clear: false }));
				if (hurt) [s.bar.was, s.bar.since] = [was, 0];
			}
			if (who.left <= 0) s.stays = Math.min(s.stays, GOES * 2);
			else if (wants) s.stays = STAYS;
			drain(s.bar, who.left, dt);
			s.bar.at.set(who.at.x, who instanceof Spider ? Math.min(who.at.y + OVER.spider, (who.roof ?? Infinity) - OVER.spider) : who.at.y + (who instanceof Wolf ? OVER.wolf : OVER.person), who.at.z);
			near.push(e);
		}
		for (const [e, s] of shown) {
			s.stays -= dt;
			if (s.stays <= 0 || !near.includes(e)) {
				shown.delete(e);
				continue;
			}
			s.bar.much = Math.min(1, s.stays / GOES);
			if ((s.asks -= dt) <= 0) {
				s.asks = ASKS;
				s.clear = seen(game, eye.copy(s.bar.at).setY(s.bar.at.y - 0.4), true);
			}
		}
		for (const h of hurts) {
			const side = whose.get(h.of);
			if (side && seen(game, h.at, true)) all.add(h, side);
		}
		all.update(dt);
		const far = (b: Bar) => b.at.distanceToSquared(feet);
		all.bars = [...shown.values()].filter((s) => s.clear).map((s) => s.bar);
		if (all.bars.length > BARS) all.bars.sort((a, b) => far(a) - far(b)).length = BARS;
	};
}
