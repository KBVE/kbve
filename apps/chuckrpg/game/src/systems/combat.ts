import { Matrix4, Ray, Vector3 } from 'three';
import { fling } from '../blood';
import { part } from '../figures';
import { GIRTH, REACH, contact, type Blade } from '../foe';
import { Body, Bulk, Struck, edge, looked, seen, targets, type Game, type System } from '../game';
import { Slash, aimed } from '../limbs';
import { SWORD, tippedOf } from '../pack';
import { learnsSword, practised } from '../practice';
import { side } from '../side';
import { chip, gash, seared, wound } from '../strike';
import { EDGE } from '../sword';
import type { Target } from '../target';
import { FIRE, KINDLES, LIGHTS, spent } from '../hilt';
import { type Prop, PROPS } from '../props';
import { USES } from '../wear';
import { GONE } from '../tips';
import { words } from '../words';
import { batter } from '../wreck';
import { hidden } from './crowd';
import { wears } from './wear';

/** How long a blow stops the hands, in seconds. */
const STOP = 0.07;
/** The most a staff's blow takes of a limb of flesh, in sword blows: one more and it would come off. */
const BRUISES = 0.95;
/** What a blow takes from a hide, for each of the blade's edge, how long the cut is, and how far it runs down, in metres. */
const HIDE = 1.6;
const OPENS = 0.12;
const RUNS = 0.3;

/** A breakable thing, and the blade's way over it. */
type Knock = [Prop, Blade, Blade];

/** How hard the sword in hand cuts, as a share of the one the player starts with. */
const keen = ({ boons, pack }: Game): number => pack.edge * boons.edge;

/** What the sword does to whatever it crosses. */
export function combat(game: Game): System {
	const { blade, feet, hands, legs, mine, own, soaked, steel, warren } = game;
	const { camera, renderer } = game.stage;
	game.coats.push([steel, blade], [mine, part(own, 'arms')]);
	game.later.push(game.spray.mesh);
	const ray = new Ray();
	const look = new Vector3();
	const sees = (at: Vector3) => seen(game, at);
	/** What of a target a swing is aimed at: the middle of it, or of the part looked at on one too big for that. */
	const heart = ({ middle, post, size, limbs }: Target) => {
		const limb = post || size < 2 ? null : aimed(camera.position, look, limbs);
		return limb ? limb.a.clone().lerp(limb.b, 0.5) : middle;
	};
	hands.side = () => side(camera.position, camera.getWorldDirection(look), targets(game).map((e) => heart(Struck[e])));
	let before: Blade | null = null;
	/** Where the blade last was in a swing, and the frame before. */
	let last: [Blade, Blade] | null = null;
	/** A swing, the breakable thing it is aimed at, and what it does to each foe: it lands once on each. */
	let swing: { move: object; aim: Prop | null; on: Map<number, Slash>; hides: Set<number>; landed: boolean; knocked: boolean; brushed: Knock | null; hot: number; spent: boolean } | null = null;

	/** What a cut landing at `at` leaves on the blade, the player and the room. A staff opens nothing. */
	function bleed(at: Vector3, way: Vector3, now: Blade): void {
		if (hands.pole) return;
		const from = at.clone().sub(camera.position).normalize();
		// The part of the edge seen over the wound, in the sword's own axes.
		const met = new Vector3();
		ray.set(camera.position, from).distanceSqToSegment(now.base, now.tip, undefined, met);
		const k = met.distanceTo(now.base) / now.tip.distanceTo(now.base);
		const y = EDGE[0] + (EDGE[1] - EDGE[0]) * Math.min(0.85, Math.max(0.35, k));
		steel.paint(renderer, blade, { at: new Vector3(0, y, 0), along: new Vector3(0, 0.16, 0), size: 0.026, drip: 0.15, flecks: 0.3 }, new Matrix4().copy(blade.matrixWorld).invert());

		const fist = blade.getWorldPosition(new Vector3());
		mine.paint(renderer, part(own, 'arms'), { at: fist, along: new Vector3(0, 0, 0.05), size: 0, drip: 0, flecks: 0.26 });
		const waist = legs.figure.position.clone().addScaledVector(from.clone().setY(0).normalize(), 0.15).setY(feet.y + 0.9);
		mine.paint(renderer, part(legs.figure, 'legs'), { at: waist, along: new Vector3(0, 0.05, 0), size: 0, drip: 0, flecks: 0.4 });
		game.spray.start(at, way);
	}

	/** Takes a slash on over a foe, from where the blade was last frame, through every limb it crosses. `over` is when it goes no further. */
	function cut(e: number, slash: Slash, from: Blade, to: Blade, over = false): void {
		const foe = Struck[e];
		const { seams } = Body[e];
		const at = slash.landed || !foe.post ? null : contact(camera.position, from, to, foe.at, sees);
		const past = foe.post && !slash.landed && (over || !at);
		const first = !slash.landed;
		const across = to.tip.clone().sub(from.tip).normalize();
		const away = foe.middle.sub(camera.position).setY(0).normalize();
		const blunt = !!hands.pole;
		const cuts = past ? slash.settle() : slash.through(camera.position, camera.getWorldDirection(look), from, to, foe.limbs, sees);
		if (!cuts.length) return;
		// A cut goes across; some of it always drives them away from the player.
		const way = across.clone().add(away).normalize();
		const on = at ?? cuts[0]?.at;
		if (first && on) {
			game.stopped = STOP;
			foe.hit(way, 1, on);
			wears(game, SWORD, foe.bleeds || blunt ? USES.flesh : USES.bone);
			if (!foe.fallen && !blunt) learnsSword(game, game.pack.edge);
			if (foe.bleeds) bleed(on, way, to);
			if (cuts[0]) game.wounds?.(e, cuts[0].limb);
			if (!foe.fallen) game.rage.lands();
			const tipped = blunt ? null : tippedOf(game.pack.worn.by_slot[SWORD]);
			if (tipped && cuts[0] && !foe.fallen && (foe.bleeds || tipped.of !== 'poison')) {
				const { of, left } = tipped;
				game.taints?.(e, of, cuts[0].limb, on, away);
				game.pack.tips(of, left - 1);
				if (left === 1) game.pack.news.push(words(GONE[of]));
			}
		}
		const hot = swing?.hot ?? 0;
		if (swing && !swing.spent) {
			swing.spent = true;
			// The first blow has all of it, and the next what that leaves.
			game.heat.blade = spent(hot);
		}
		if (hot > LIGHTS && cuts[0]) game.burning.kindle(foe, cuts[0].limb, KINDLES * hot, seared(cuts[0].limb, cuts[0].at, across, camera.position));
		const hard = blunt ? 1 : practised(game, 'swordsmanship');
		for (const c of cuts) {
			if (seams.lost(foe.gone, c.limb.name)) continue;
			// Before the limb goes, so that the piece has the cut on it too.
			if (!blunt) wound(game, foe, c.limb, c.at, across, camera.position);
			else chip(game, foe, c.at, across, 1.5);
			const harm = c.harm * (keen(game) + FIRE * hot) * hard;
			// Flesh is only bruised by a staff, and stays whole.
			if (foe.cut(c.limb, blunt && foe.bleeds ? Math.min(BRUISES, harm) : harm, across) !== 'off' || (blunt && foe.bleeds)) continue;
			game.stopped = STOP * 1.8;
			game.gore.sever(foe, Body[e], seams.at(c.limb.name, c.limb.along(c.at), foe.gone), across.clone().multiplyScalar(1.8).addScaledVector(away, 0.8).setY(1.4 + Math.random() * 0.6));
		}
	}

	/** The blade meeting what is struck through its Hide, once a swing, but never what the player sits on. */
	function hew(from: Blade, to: Blade): void {
		if (!swing) return;
		for (const [a, b] of [[to.base, to.tip], [from.tip, to.tip]]) {
			const met = hidden(game, a, b);
			if (!met || swing.hides.has(met.e) || Bulk[met.e].under) continue;
			swing.hides.add(met.e);
			game.stopped = STOP;
			const across = to.tip.clone().sub(from.tip).normalize();
			const seen = met.at.clone().sub(camera.position).normalize();
			wears(game, SWORD, USES.flesh);
			learnsSword(game, game.pack.edge);
			if (gash(game, met.e, met.at, seen, HIDE * keen(game) * practised(game, 'swordsmanship'), across.multiplyScalar(OPENS / 2), RUNS)) bleed(met.at, seen.clone().setY(0).normalize(), to);
		}
	}

	/** The breakable things the blade is seen to cross, and which of all in reach is looked at most squarely: `eyed`, if there is one. */
	function crossed(from: Blade, to: Blade, eyed: Prop | null): { met: Knock[]; aim: Prop | null } {
		camera.getWorldDirection(look).setY(0).normalize();
		let [aim, least]: [Prop | null, number] = [null, Infinity];
		const met: Knock[] = [];
		for (const p of game.outside ? [] : warren.props(feet, 3)) {
			if (!PROPS[p.kind].blows || warren.swung(p) || (p.on && p !== eyed)) continue;
			const on = warren.facing(p, feet);
			const [x, z] = [on.x - feet.x, on.z - feet.z];
			const girth = Math.max(GIRTH, PROPS[p.kind].w / 2 + 0.06);
			if (contact(camera.position, from, to, { x: on.x, y: p.on ? 0 : (p.y ?? 0), z: on.z }, undefined, girth)) met.push([p, from, to]);
			const far = Math.hypot(x, z);
			if (x * look.x + z * look.z < 0 || far > REACH + girth) continue;
			const off = Math.max(0, Math.abs(x * look.z - z * look.x) - PROPS[p.kind].w / 2) * 4 + far;
			if (p === eyed) [aim, least] = [p, -1];
			else if (off < least) [aim, least] = [p, off];
		}
		return { met, aim };
	}

	function knock([p, from, to]: Knock): void {
		const on = warren.facing(p, feet);
		game.stopped = STOP;
		const way = new Vector3(on.x - feet.x, 0, on.z - feet.z).normalize();
		const { h, w } = PROPS[p.kind];
		// Where along it the blade was seen to come down, as near as its own height allows.
		const line = to.base.clone().lerp(to.tip, 0.6).sub(camera.position).normalize();
		const far = Math.max(0.3, Math.hypot(on.x - camera.position.x, on.z - camera.position.z) - w / 2);
		const high = camera.position.y + (line.y * far) / Math.max(0.2, Math.hypot(line.x, line.z));
		const foot = p.y ?? 0;
		wears(game, SWORD, USES.wood);
		batter(game, p, new Vector3(on.x, foot + Math.min(h * 0.8, Math.max(h * 0.3, high - foot)), on.z), way, to.tip.clone().sub(from.tip));
	}

	return (dt) => {
		if (game.crossed) before = last = null;
		game.spray.update(dt);
		soaked.update(renderer);
		const live = hands.cutting;
		const now = live ? edge(game) : null;
		if (live !== (swing?.move ?? null)) {
			if (swing && last) for (const [e, slash] of swing.on) if (Struck[e]) cut(e, slash, ...last, true);
			// What it only brushed takes the blow if what was looked at never did.
			if (swing?.aim && last && !swing.knocked && looked(game) === swing.aim) knock([swing.aim, ...last]);
			else if (swing?.brushed && !swing.landed && !swing.knocked) knock(swing.brushed);
			last = null;
			swing = live && { move: live, aim: looked(game), on: new Map(), hides: new Set(), landed: false, knocked: false, brushed: null, hot: game.heat.blade, spent: false };
		}
		if (now && before) fling(renderer, steel, before, now, dt, game.spray, sees);
		if (swing && now && before) {
			for (const foe of targets(game)) {
				// The dead by a barrel do not save it.
				if (swing.aim && Struck[foe].fallen) continue;
				if (!swing.on.has(foe)) swing.on.set(foe, new Slash(live!));
				cut(foe, swing.on.get(foe)!, before, now);
			}
			hew(before, now);
			last = [before, now];
			swing.landed = swing.hides.size > 0 || [...swing.on].some(([e, s]) => (Struck[e]?.fallen ? s.landed : s.met));
			if (!swing.knocked && (swing.aim || !swing.landed)) {
				const { met, aim } = crossed(before, now, swing.aim);
				const hit = met.find(([p]) => p === aim);
				if (hit) knock(hit);
				swing.knocked = !!hit;
				swing.brushed ??= met[0] ?? null;
			}
		}
		before = now;
	};
}
