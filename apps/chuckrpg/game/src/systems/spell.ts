import { Mesh, OctahedronGeometry, Vector3 } from 'three';
import type { Coat, Source } from '../blood';
import { Draw, FULL, REACHES, harm } from '../draw';
import { part } from '../figures';
import { Body, Enemy, Struck, bodies, edge, seen, targets, type Game, type System } from '../game';
import { charms, potency } from '../potency';
import type { Target } from '../target';
import { Wolf } from '../wolf';
import { learnsWand, practised } from '../practice';
import { chip, meets } from '../strike';
import { SPELL, scene as shared, surface } from '../psx';
import { blow } from '../sever';
import { type Prop, PROPS } from '../props';
import { feed } from './necromancy';
import { batter } from '../wreck';

/** How high up a spike can burst and still mark bones that lie there, in metres. */
const LOW = 0.25;

/** A spell that bursts at `at`, going `way`, breaks what it hits as `blows` do, and any jug within `splash` metres. */
export function shatter(game: Game, p: Prop | null, at: Vector3, way: Vector3, splash: number, blows: number): void {
	const { warren } = game;
	const flat = way.clone().setY(0).normalize();
	const beside = warren.props(at, 1).filter((q) => q.on && q !== p && Math.hypot(q.x - at.x, q.y! + PROPS[q.kind].h / 2 - at.y, q.z - at.z) < splash + PROPS[q.kind].h / 2);
	for (const q of beside) batter(game, q, new Vector3(q.x, q.y! + 0.1, q.z), flat);
	if (p && PROPS[p.kind].blows) for (let n = blows; n > 0 && warren.standing(p); n--) batter(game, p, at, flat);
}

/** Blood Spike: while it is held blood comes to the hand, and let go it is thrown at what is looked at. */
export function spell(game: Game): System & { draw: Draw; palm: () => Vector3; tip: () => Vector3; aim: (from: Vector3) => Vector3 } {
	const { feet, hands, mine, rod, soaked, steel } = game;
	const { camera, renderer, spread, world } = game.stage;
	const spark = new Mesh(new OctahedronGeometry(0.05), surface({ tint: 0xc01810, glow: 1 }));
	// Off the left palm, which faces its grip's +X.
	spark.position.x = 0.07;
	hands.left.grip.add(spark);

	/** What it is drawing on: stains, cuts, and the player's own coats. */
	const drained = new Set<object>();
	const [look, at] = [new Vector3(), new Vector3()];
	const sees = (p: Vector3) => seen(game, p);

	/** Blood that is on something rather than lying: it comes off from where `from` says. */
	function worn(coat: Coat, from: () => Vector3): Source | null {
		if (drained.has(coat) || coat.load <= 0 || from().distanceTo(camera.position) > REACHES || !sees(from())) return null;
		drained.add(coat);
		return { at: () => (coat.load > 0 ? from() : null), take: (v) => coat.take(renderer, v) };
	}
	/** A little nearer the eye and higher: a cut that is lain on is in the floor itself. */
	const over = (at: Vector3) => at.lerp(camera.position, Math.min(0.5, 0.08 / at.distanceTo(camera.position))).setY(at.y + 0.05);

	/** Whoever has blood on them that can be drawn: people, and the beasts of the woods. */
	const bleeding = (): Target[] => [...bodies(game).map((e) => Enemy[e]), ...targets(game).flatMap((e) => (Struck[e] instanceof Wolf ? [Struck[e]] : []))];

	/** The nearest cut there is blood in, on a body or on what has come off one. */
	function cut(): Source | null {
		const all = bleeding().flatMap(({ blood }) => blood.marks.filter((m) => m.left > 0 && !drained.has(m)).map((m) => ({ m, from: blood.source(renderer, m) })));
		const near = all.flatMap(({ m, from }) => {
			const at = from.at();
			return at ? [{ m, from, far: at.distanceTo(camera.position), seen: over(at) }] : [];
		});
		const first = near.filter((n) => n.far < REACHES).sort((a, b) => a.far - b.far).find((n) => sees(n.seen));
		if (!first) return null;
		drained.add(first.m);
		return first.from;
	}
	/** How much blood there is in reach. */
	const about = () =>
		bleeding().reduce((sum, { middle, blood }) => sum + (middle.distanceTo(camera.position) < REACHES ? blood.load : 0), 0) +
		game.stains.about(camera.position, REACHES) +
		// The bones of the dungeon lie where the valley does.
		(game.outside ? 0 : soaked.near(camera.position, REACHES).reduce((sum, { coat }) => sum + coat.load, 0));
	const pool = () => game.stains.pool(camera.position, REACHES, drained, sees);
	/** The nearest bones lying about with blood on them. */
	function pile(): Source | null {
		if (game.outside) return null;
		for (const { coat, at } of soaked.near(camera.position, REACHES)) {
			const from = worn(coat, () => at.clone().setY(at.y + 0.1));
			if (from) return from;
		}
		return null;
	}
	let turn = 0;
	const draw = new Draw(
		() =>
			(hands.armed && !hands.pole ? worn(steel, () => edge(game).base.lerp(edge(game).tip, 0.6)) : null) ??
			// Pools hold the most, so many small cuts are not to keep them waiting.
			(turn++ % 3 === 0 ? (cut() ?? pool()) : (pool() ?? cut())) ??
			pile() ??
			worn(mine, () => camera.position.clone().setY(feet.y + 0.8)),
		() => game.spray,
	);
	world.add(draw.streams, draw.ball, draw.beads);
	game.self.push(draw.streams, draw.ball, draw.beads);
	game.later.push(draw.streams, draw.ball, draw.beads);

	/** What the hands have in their own space, where it is seen in the room. */
	const out = (p: Vector3) => p.set(p.x * spread, p.y * spread, p.z).applyMatrix4(camera.matrixWorld);
	/** Where the staff's crystal is, or the wand's. */
	const tip = () => out(rod.tip());

	/** Over the left palm, where the player sees it, or at the crystal of their staff. */
	function palm(): Vector3 {
		if (hands.staffed) return tip();
		const p = spark.getWorldPosition(new Vector3());
		p.x *= spread;
		p.x += 0.02;
		p.y = p.y * spread + 0.2;
		p.z -= 0.12;
		// Held further out and back as it lengthens, or the eye would look along it and see only its end.
		p.x -= 0.16 * draw.drawn;
		p.z += 0.1 * draw.drawn;
		return p.applyMatrix4(camera.matrixWorld);
	}

	/** From where the spell is to what is looked at. The hand is off to one side, so what that is has to be found. */
	function aim(from: Vector3): Vector3 {
		const { position } = camera;
		const to = camera.getWorldDirection(look).multiplyScalar(9).add(position).clone();
		to.copy(game.struck(position, to)?.at ?? to);
		to.copy(meets(game, position, to, 0.02)?.on.at ?? to);
		return to.sub(from);
	}

	/** How strong the hand it was thrown from made it. */
	let strong = 1;
	function cast(dt: number): void {
		const hand = palm();
		if (draw.calling) strong = potency(hands.staffed ? game.pack.staff : null, 'blood-spike', charms(game.pack));
		const from = draw.volume > 0 ? draw.centre : camera.position;
		if (game.spell === 'blood-spike' && hands.holding && hands.move?.name === 'cast') {
			if (!draw.calling) drained.clear();
			draw.call(hand, aim(from), draw.calling ? 0 : about());
		} else if (draw.calling) draw.release(aim(from));
		let met = null as ReturnType<typeof meets>;
		let stands = null as Prop | null;
		const hit = draw.update(dt, hand, (from, to, r) => {
			const wall = game.struck(from, to);
			met = meets(game, from, wall?.at ?? to, r);
			stands = wall?.of ?? null;
			if (!met) return wall;
			// What it does not need to take a limb off goes on through.
			const { name, health } = met.on.limb;
			const [worth, need] = [harm(draw.volume) * strong, Math.max(1, health)];
			// One who is down drinks it.
			if (Struck[met.e].kind === 'skeleton' && Struck[met.e].fallen) return { at: met.on.at, normal: from.clone().sub(to).normalize(), keep: 0 };
			const off = blow(name, health, worth) === 'off';
			return { at: met.on.at, normal: from.clone().sub(to).normalize(), keep: off ? draw.volume * Math.max(0, 1 - need / worth) * 0.8 : 0 };
		});
		const inside = !game.outside;
		if (hit && !met && inside) shatter(game, stands, hit.at, hit.way, 0.15 + 0.2 * Math.cbrt(hit.volume / FULL), Math.max(1, Math.round(harm(hit.volume))));
		// Its drops fly on past what it came down on.
		if (hit && !met && inside && hit.at.y < LOW) soaked.land(hit.at, hit.way, 0.2 * Math.cbrt(hit.volume / FULL));
		if (hit && inside && (!met || Struck[met.e].fallen)) feed(game, hit.at, hit.volume);
		if (!hit || !met) return;
		const { e, on } = met;
		const foe = Struck[e];
		if (foe.fallen && foe.kind === 'skeleton') return;
		const worth = harm(hit.volume) * strong * practised(game, 'wandcraft');
		if (!foe.fallen) learnsWand(game, harm(hit.volume));
		const wide = Math.cbrt(hit.volume / FULL);
		foe.blood.paint(renderer, part(foe.figure, 'body'), { at: on.at, from: hit.way, along: new Vector3(0, 0.04, 0), size: 0.04 + 0.08 * wide, drip: 0.35, flecks: 0.2 + 0.3 * wide, on: on.limb.bone });
		if (!foe.bleeds) chip(game, foe, on.at, hit.way, 2 * wide);
		foe.hit(hit.way, 0.6 + worth * 0.35, on.at);
		if (foe.cut(on.limb, worth, hit.way) === 'off') game.gore.sever(foe, Body[e], Body[e].seams.at(on.limb.name, on.limb.along(on.at), foe.gone), hit.way.clone().multiplyScalar(1.5 + worth * 0.7).setY(1.6));
	}

	const system: System = (dt, now) => {
		cast(dt);
		const lit = game.spell === 'blood-spike' && hands.move?.name === 'cast' && hands.charge > 0.01 && draw.volume <= 0;
		spark.visible = lit && !hands.staffed;
		spark.scale.setScalar(hands.charge);
		spark.rotation.y = now * 6;
		// Out in the valley its lamp is the furthest fire's until there is a spark to light.
		if ((game.outside || game.spell !== 'blood-spike') && !lit) return void (game.outside || shared.uLampColors.value[SPELL].setScalar(0));
		if (hands.staffed) at.copy(tip());
		else spark.getWorldPosition(at).applyMatrix4(camera.matrixWorld);
		shared.uLamps.value[SPELL].set(at.x, at.y, at.z, 5);
		shared.uLampColors.value[SPELL].set(0.55, 0.1, 0.08).multiplyScalar(hands.charge);
	};
	return Object.assign(system, { draw, palm, tip, aim });
}
