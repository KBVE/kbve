import { createWorld } from 'bitecs';
import { Object3D, Scene, Texture, Vector3 } from 'three';
import { expect, it, vi } from 'vitest';
import type { Caster, Look } from '../book';
import { before, closed, inside, swings } from '../closing';
import { DOORS, type Leaf } from '../doorways';
import { FOLK } from '../folk';
import { Body, Bulk, Enemy, Folk, In, Side, type Game } from '../game';
import { surface as paints } from '../psx';
import { RaisedWolf } from '../spells/raised-wolf';
import { summonMinion } from '../spells/summon-minion';
import { HAMLET, footing } from '../valley';
import { RADIUS } from '../walker';
import { DT, card, valley, type At } from './valley.fixture';

vi.mock('../golem', async (real) => ({ ...(await real<typeof import('../golem')>()), Golem: class { group = new Object3D(); hewn() {} stand() {} update() {} crumble() {} fist = () => new Vector3(); dispose() {} } }));

const [DAY, NIGHT] = [12, 22.5];
/** So far out of a door, less than nothing within, and so far aside. */
const by = (l: Leaf, out: number, aside = 0): At => {
	const at = { x: l.way.x + l.nx * out + l.nz * aside, z: l.way.z + l.nz * out - l.nx * aside };
	return { ...at, y: footing.ground(at, RADIUS, l.y + 0.3) };
};
const TWO = HAMLET.flatMap((_, i) => {
	const own = DOORS.filter((l) => l.at === i);
	const ways = own.filter((l, k) => own.findIndex((o) => o.way.x === l.way.x && o.way.z === l.way.z) === k);
	return ways.length === 2 && closed(i, NIGHT) ? [ways] : [];
});

const facing = (l: Leaf, out: boolean) => Math.atan2(-l.nx, -l.nz) + (out ? 0 : Math.PI);

it('has houses with two doors to go through', () => expect(TWO.length).toBeGreaterThan(2));

it.each(TWO.flatMap((ways) => [ways, [...ways].reverse()].map((w) => [w[0].at, w] as const)))('has a companion go round house %i at night, and the player stay out', async (i, [door, other]) => {
	const { allies, game, run } = await valley(NIGHT, by(door, 1), [by(other, 1), by(other, 1.6, 0.6)], facing(door, false));
	const were = allies.map(({ foe }) => foe.at.clone());
	// Further off than ways are known, who is stuck is set beside the player.
	const known = Math.hypot(door.way.x - other.way.x, door.way.z - other.way.z) < 16;
	run(25, by(door, -2), () => {
		allies.forEach(({ foe }, n) => {
			expect(inside(i, foe.at), 'a companion within').toBe(false);
			if (known) expect(were[n].distanceTo(foe.at), 'they walk').toBeLessThan(1);
			were[n].copy(foe.at);
		});
		expect(inside(i, game.feet), 'the player within').toBe(false);
	});
	for (const { foe } of allies) expect(foe.at.distanceTo(new Vector3(game.feet.x, game.feet.y, game.feet.z)), 'they get there').toBeLessThan(3.5);
});

it.each(TWO.map((ways) => [ways[0].at, ways] as const))('has a companion at the back of one who stands with it to the door of house %i stay without', async (i, [door]) => {
	const { allies, run } = await valley(NIGHT, by(door, 0.6), [by(door, 2.5, 1), by(door, 3, -1)], facing(door, true));
	run(20, undefined, () => {
		for (const { foe } of allies) expect(inside(i, foe.at)).toBe(false);
	});
});

it.each(TWO.map((ways) => [ways[0].at, ways] as const))('has companions who are in house %i as it shuts come out to the player, who is not let in behind them', async (i, [door]) => {
	const { allies, game, run } = await valley(NIGHT, by(door, 1), [by(door, -1), by(door, -1.7)], facing(door, false));
	for (const { foe } of allies) expect(inside(i, foe.at)).toBe(true);
	run(3, by(door, -2), () => expect(inside(i, game.feet)).toBe(false));
	run(20, by(door, 5));
	for (const { foe } of allies) expect(inside(i, foe.at)).toBe(false);
});

it.each(TWO.map((ways) => [ways[0].at, ways] as const))('has companions wait without for a player who is within house %i and not by the door, and go on with them after', async (i, [door]) => {
	const { allies, game, run } = await valley(NIGHT, by(door, -2.8), [by(door, 2), by(door, 2.5, 1)], facing(door, false));
	expect(inside(i, game.feet)).toBe(true);
	run(3);
	const were = allies.map(({ foe }) => foe.at.clone());
	run(20, undefined, () => allies.forEach(({ foe }, n) => {
		expect(inside(i, foe.at)).toBe(false);
		expect(foe.at.distanceTo(were[n]), 'they stand and wait').toBeLessThan(0.7);
	}));
	run(10, by(door, 9));
	expect(inside(i, game.feet), 'the player is let out').toBe(false);
	for (const { foe } of allies) expect(foe.at.distanceTo(new Vector3(game.feet.x, game.feet.y, game.feet.z))).toBeLessThan(3.5);
});

it.each(TWO.map((ways) => [ways[0].at, ways] as const))('has companions come in at night to a player who goes about within house %i right behind the door', async (i, [door]) => {
	const { allies, game, run } = await valley(NIGHT, by(door, -1.2), [by(door, 6), by(door, 6.5, 1)], facing(door, false));
	for (const { foe } of allies) expect(inside(i, foe.at)).toBe(false);
	// To one who stands still they only come as near as to be spoken to, which may be before the door.
	for (let n = 0; n < 6; n++) run(2, by(door, n % 2 ? -1.1 : -2.2), () => expect([inside(i, game.feet), game.ajar.has(door)]).toEqual([true, true]));
	for (const { foe } of allies) expect(inside(i, foe.at)).toBe(true);
});

it.each(TWO.map((ways) => [ways[0].at, ways] as const))('has companions go in with the player by day at house %i', async (i, [door]) => {
	const { allies, game, run } = await valley(DAY, by(door, 1), [by(door, 2), by(door, 2.5, 1)], facing(door, false));
	run(12, by(door, -2.8));
	expect(inside(i, game.feet)).toBe(true);
	expect(allies.some(({ foe }) => inside(i, foe.at))).toBe(true);
});

it.each([[33, true], [33, false], [46, true], [46, false]])('has companions left within by day come out by door %i after the player on their own feet, with other ways than the player\'s known: %s', async (k, known) => {
	const door = DOORS[k];
	const { allies, game, run } = await valley(DAY, by(door, 2), [by(door, 3), by(door, 3, 1)], facing(door, false));
	if (!known) game.route = () => null;
	const way = [by(door, -1.2), by(door, -4, -0.2), by(door, -7.2, 0.1)];
	for (const p of way) run(3, p);
	allies.forEach(({ foe }, n) => foe.at.copy(by(door, -7.8, n ? 0.7 : -0.5) as never));
	const were = allies.map(({ foe }) => foe.at.clone());
	const walked = () =>
		allies.forEach(({ foe }, n) => {
			expect(were[n].distanceTo(foe.at), 'they walk').toBeLessThan(0.8);
			were[n].copy(foe.at);
		});
	for (const p of way.reverse()) run(2, p, walked);
	run(14, by(door, 7), walked);
	expect(inside(door.at, game.feet), 'the player within').toBe(false);
	for (const { foe } of allies) expect(foe.at.distanceTo(new Vector3(game.feet.x, game.feet.y, game.feet.z)), 'they get there').toBeLessThan(3.5);
});

it.each([[4, 0.3], [4, 0.6], [5.5, 0.3]])('has companions left %d m within by day not go back in by an older way of a player who went %d m to one side and out by the other', async (deep, aside) => {
	const door = DOORS[13];
	const { allies, game, run } = await valley(DAY, by(door, 2), [by(door, 3), by(door, 3, 1)]);
	for (const p of [by(door, -1.2), by(door, -deep, -aside)]) run(3, p);
	allies.forEach(({ foe }, n) => foe.at.copy(by(door, -deep - 0.8, n ? 0.6 : -0.6) as never));
	const were = allies.map(({ foe }) => foe.at.clone());
	const walked = () =>
		allies.forEach(({ foe }, n) => {
			expect(were[n].distanceTo(foe.at), 'they walk').toBeLessThan(0.8);
			were[n].copy(foe.at);
		});
	for (const p of [by(door, -deep, aside), by(door, -1.2)]) run(2, p, walked);
	run(14, by(door, 6), walked);
	for (const { foe } of allies) expect(foe.at.distanceTo(new Vector3(game.feet.x, game.feet.y, game.feet.z)), 'they get there').toBeLessThan(3.5);
});

it('has one left within by a wall go after the player to the door, who went along it without as well', async () => {
	const door = DOORS[33];
	const { game, run } = await valley(DAY, by(door, 2), [by(door, 3)], facing(door, false));
	for (const p of [by(door, -1), by(door, -1, 3), by(door, -1), by(door, 0.55), by(door, 0.55, 3)]) run(3, p);
	const { x, y, z } = by(door, -0.45, 1.6);
	const to = game.after!(new Vector3(x, y, z))!;
	expect(inside(door.at, { x, z })).toBe(true);
	expect(before(door, to).out, 'on their side of the wall').toBeLessThan(0);
});

it.each([[15, -1.2, -0.2], [15, -4.5, 1.5], [9, -2.4, 1.5], [8, -1.8, 1.5]])('has companions who wait by door %i for a player %d m from it stand still', async (k, deep, near) => {
	const door = DOORS[k];
	const { allies, game, run } = await valley(DAY, by(door, deep), [by(door, near), by(door, near + 0.8, 0.5)], facing(door, true));
	Object.assign(game.feet, by(door, deep));
	run(6);
	const were = allies.map(({ foe }) => foe.at.clone());
	const gone = [0, 0];
	run(6, undefined, () => allies.forEach(({ foe }, n) => ((gone[n] += foe.at.distanceTo(were[n])), were[n].copy(foe.at))));
	for (const far of gone) expect(far).toBeLessThan(0.3);
});

const WAYS = DOORS.filter((l, k) => DOORS.findIndex((o) => o.way.x === l.way.x && o.way.z === l.way.z) === k);
const NIGHTLY = WAYS.filter((l) => closed(l.at, NIGHT));
type Step = At & { from: Step | null };
/** Every place in a house that is walked to from behind its doors, by stairs too. */
const reached = (() => {
	const known = new Map<number, Step[]>();
	const S = 0.25;
	return (i: number): Step[] => {
		if (known.has(i)) return known.get(i)!;
		const all: Step[] = WAYS.filter((l) => l.at === i).map((l) => ({ ...by(l, -1.2), from: null }));
		const key = (p: At) => `${Math.round(p.x / S)},${Math.round(p.z / S)},${Math.round(p.y)}`;
		const seen = new Set(all.map(key));
		for (let k = 0; k < all.length; k++)
			for (const [dx, dz] of [[S, 0], [-S, 0], [0, S], [0, -S]]) {
				const p = all[k];
				const to = { x: p.x + dx, y: p.y, z: p.z + dz };
				const put = { ...to };
				footing.collide(to as never, RADIUS, p.y);
				to.y = footing.ground(to, RADIUS, p.y);
				if (Math.hypot(put.x - to.x, put.z - to.z) > 0.12 || Math.abs(to.y - p.y) > 0.45 || !inside(i, to) || seen.has(key(to))) continue;
				seen.add(key(to));
				all.push({ ...to, from: p });
			}
		known.set(i, all);
		return all;
	};
})();
/** Those on its upper floor, without the stairs. */
const upstairs = (i: number) => {
	const top = Math.max(...reached(i).map((p) => p.y));
	return reached(i).filter((p) => top > WAYS.find((l) => l.at === i)!.y + 2.5 && p.y > top - 0.5);
};
const HIGH = HAMLET.flatMap((_, i) => (upstairs(i).length ? [i] : []));

it.each(NIGHTLY.map((l) => [DOORS.indexOf(l), l.at, l] as const))('has nobody fetched through the wall by door %i of house %i, whose player goes out by it', async (_, i, door) => {
	const { allies, game, run } = await valley(NIGHT, by(door, 6), [by(door, 6), by(door, 6, 1)]);
	const were = allies.map(({ foe }) => foe.at.clone());
	const walked = () =>
		allies.forEach(({ foe }, n) => {
			if (!inside(i, were[n])) expect(inside(i, foe.at) && were[n].distanceTo(foe.at) > 1, 'fetched').toBe(false);
			were[n].copy(foe.at);
		});
	Object.assign(game.feet, by(door, -1.8));
	// Something holds them where they are, while the leaf stands open.
	const stuck = [by(door, 9), by(door, 9, 1)];
	const holds = () => (walked(), allies.forEach(({ foe }, n) => foe.at.copy(stuck[n] as never) && were[n].copy(foe.at)));
	holds();
	run(12, undefined, () => (expect(game.ajar.has(door)).toBe(true), holds()));
	run(1, by(door, 0.5), holds);
	run(12, by(door, -1.8), walked);
	run(5, by(door, 3), walked);
	expect(inside(i, game.feet)).toBe(false);
});

it('has houses with an upper floor, one that shuts among them', () => {
	expect([HIGH, HIGH.filter((i) => closed(i, NIGHT))]).toEqual([[1, 3, 4], [3, 4]]);
});
it('has no leaf swing for anyone on the floor above it, and each for whoever is near it on its own', () => {
	for (const l of WAYS) {
		for (const p of HIGH.includes(l.at) ? upstairs(l.at) : []) expect([swings(l, p, NIGHT, true), swings(l, p, DAY, false)], `${DOORS.indexOf(l)}`).toEqual([false, false]);
		for (let out = -2.4; out <= 2.4; out += 0.3)
			for (let aside = -1.2; aside <= 1.2; aside += 0.3) {
				if (Math.hypot(out, aside) > 2.5) continue;
				const p = by(l, out, aside);
				const near = { x: p.x, z: p.z };
				expect(swings(l, { ...p, y: footing.ground(p, RADIUS, p.y) }, DAY, true), `${DOORS.indexOf(l)}: ${out}, ${aside}, ${p.y - l.y}`).toBe(swings(l, near, DAY, true));
			}
	}
});
it.each(HIGH.filter((i) => closed(i, NIGHT)))('has a player upstairs in house %i open no door and have nobody fetched', async (i) => {
	for (const door of NIGHTLY.filter((l) => l.at === i)) {
		const up = upstairs(i).sort((a, b) => Math.hypot(a.x - door.way.x, a.z - door.way.z) - Math.hypot(b.x - door.way.x, b.z - door.way.z))[0];
		const { allies, game, run } = await valley(NIGHT, by(door, 6), [by(door, 6), by(door, 6, 1)]);
		Object.assign(game.feet, { x: up.x, y: up.y, z: up.z });
		run(3);
		run(12, by(door, 3), () => {
			expect(game.ajar.has(door), 'a leaf below').toBe(false);
			for (const { foe } of allies) expect(inside(i, foe.at), 'a companion within').toBe(false);
		});
		for (const c of [Body, Bulk, Enemy, Folk, In, Side]) c.length = 0;
	}
});
it.each(HIGH)('has companions of a player upstairs in house %i by day leave them the stairs', async (i) => {
	const top = upstairs(i).at(-1)!;
	const down: Step[] = [];
	for (let p: Step | null = top; p; p = p.from) down.push(p);
	const head = down.find((p) => p.y < top.y - 0.1)!;
	const { allies, game, run } = await valley(DAY, down.at(-1)!, [head, { ...down[down.indexOf(head) + 1] }]);
	Object.assign(game.feet, { x: top.x, y: top.y, z: top.z });
	run(1);
	allies.forEach(({ foe }, n) => foe.at.copy(down[down.indexOf(head) + n] as never));
	for (const p of down.filter((_, k) => k % 2 === 0)) for (let t = 0; t < 3 && Math.hypot(p.x - game.feet.x, p.z - game.feet.z) > 0.2; t += DT) run(DT, p);
	expect(game.feet.y, 'the player is down').toBeLessThan(top.y - 2);
});

it('has one who stands in a doorway give way to the player who goes out by it', async () => {
	for (const door of NIGHTLY) {
		const { game, run } = await valley(NIGHT, by(door, -1.5), [by(door, -0.4), by(door, 0.3)]);
		run(4, by(door, 3));
		expect(inside(door.at, game.feet), `door ${DOORS.indexOf(door)}`).toBe(false);
		for (const c of [Body, Bulk, Enemy, Folk, In, Side]) c.length = 0;
	}
});

it('has a leaf that swings for one who only goes with a player let nobody in, and one that swings for a villager or another player', async () => {
	const [[door]] = TWO;
	const { frame, game, stands, swung } = await valley(NIGHT, by(door, 3), []);
	const mine = stands('ally');
	const theirs = new Vector3();
	const leaf = () => (frame(), game.ajar.has(door));
	const puts = (at: Vector3, to: At) => at.set(to.x, to.y, to.z);
	expect(leaf()).toBe(false);
	puts(mine.foe.at, by(door, -0.8));
	expect([leaf(), swung(door) > 0]).toEqual([false, true]);
	puts(mine.foe.at, by(door, 8));
	game.fellows = [puts(theirs, by(door, -0.8))];
	game.trains = [theirs];
	expect(leaf()).toBe(false);
	game.trains = [];
	expect(leaf()).toBe(true);
	game.fellows = [];
	for (let t = 0; t < 2; t += DT) frame();
	expect(leaf()).toBe(false);
	const { e, foe } = stands();
	Folk[e] = { who: FOLK[0], at: foe.at } as never;
	puts(foe.at, by(door, 1));
	expect(leaf()).toBe(true);
});

/** What the player has raised, moved by `step`, with the player at one place. */
const raised = (feet: At, hours: number) =>
	({ feet: new Vector3(feet.x, feet.y, feet.z), me: { yaw: 0 }, hours, ajar: new Set(), outside: true, crossed: false, ground: footing, ecs: createWorld(), realm: { in: false }, life: { dead: null }, minions: [], hounds: [], stage: { world: new Scene() }, wolves: { scene: new Scene() }, walls: new Texture(card), stuff: { uniforms: { uDeepest: { value: 1 }, uRelief: { value: new Texture() } } }, route: null, fray: null, jolt: new Vector3(), pack: { news: [] } }) as unknown as Game;

it.each([['wolf', NIGHT], ['golem', NIGHT], ['wolf', DAY], ['golem', DAY]] as const)('has a %s at %d be let in by the door as its player is', (kind, hours) => {
	const [[door]] = TWO;
	const game = raised(by(door, 6), hours);
	let step: () => void;
	const way = new Vector3(door.nx, 0, door.nz);
	let at: Vector3;
	if (kind === 'wolf') {
		const e = 1;
		[In[e], at] = ['valley', new Vector3()];
		const hound = { up: true, fallen: false, does: 'idle', done: true, figure: new Object3D(), goes() {} };
		const wolf: RaisedWolf = Object.assign(Object.create(RaisedWolf.prototype) as object, { game, at, e, hound, howled: true, does: 'idle', begun: 0, stuck: 0, rests: 0, yaw: 0, coming: false, was: new Vector3(NaN), van: { place: () => null, keeps: () => 0 } }) as never;
		step = () => wolf.update(DT);
	} else {
		const look = summonMinion.look(game) as unknown as Look & { looses(by: Caster): void; at: Vector3 };
		const cast = { own: true, foot: game.feet as unknown as Vector3, way, hand: new Vector3(), power: 1 } as Caster;
		look.looses(cast);
		at = look.at;
		step = () => void look.show(DT, 0, cast, 0, 1);
	}
	const run = (seconds: number, each = () => {}) => {
		for (let t = 0; t < seconds; t += DT) (step(), each());
	};
	run(1);
	if (hours === NIGHT) {
		const [far, room] = [by(door, 34), by(door, -1.8)];
		at.set(far.x, far.y, far.z);
		Object.assign(game.feet, room);
		game.ajar.add(door);
		way.negate();
		run(1, () => expect(inside(door.at, at), 'fetched through the wall').toBe(false));
		game.ajar.delete(door);
		way.negate();
	}
	const start = by(door, 0.9);
	at.set(start.x, start.y, start.z);
	run(DT);
	const deep = by(door, -4.2);
	Object.assign(game.feet, deep);
	let out = Infinity;
	run(12, () => (out = Math.min(out, before(door, at).out)));
	if (hours === DAY) return void expect(out).toBeLessThan(-0.5);
	expect(out, 'it waits').toBeGreaterThan(0);
	const back = by(door, 6);
	Object.assign(game.feet, back);
	run(8);
	expect(Math.hypot(at.x - back.x, at.z - back.z)).toBeLessThan(4.5);
});
