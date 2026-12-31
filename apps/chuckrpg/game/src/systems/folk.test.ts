import { readFileSync } from 'node:fs';
import { addComponent, addEntity, createWorld } from 'bitecs';
import { Object3D, PerspectiveCamera, Scene, Vector3 } from 'three';
import { afterEach, expect, it, vi } from 'vitest';
import { FOLK, door, post } from '../folk';
import { Body, Enemy, Folk, In, Side, Struck, type Game } from '../game';
import { HEALTH, learns, saddled, unknown, wound } from '../horse';
import { furnished, goods } from '../household';
import PLANS from '../houses.json';
import { Pack } from '../pack';
import { DEED, saddlebag, stock } from '../saddle';
import { HORSE } from '../shop';
import { HAMLET, footing, founded, type Stand } from '../valley';
import { Wolf } from '../wolf';
import { turns as ways } from '../search';
import { threats, villagers as folk } from './folk';

/** The villagers, with a frame's steps for their ways handed out before each frame as the page does it. */
const villagers = (...of: Parameters<typeof folk>): ReturnType<typeof folk> => {
	const run = folk(...of);
	return (dt, t) => (ways.frame(), run(dt, t));
};

/** A body that walks and does nothing else. */
vi.mock('./foes', async (real) => ({
	...(await real<typeof import('./foes')>()),
	arm: () => [{}, new Object3D()],
	muster: (_: unknown, who: { at: { x: number; z: number } }) => {
		const figure = new Object3D();
		figure.position.set(who.at.x, 0, who.at.z);
		figure.add(Object.assign(new Object3D(), { name: 'head' }));
		const none = () => {};
		let goes: { way: Vector3; pace: number } | null = null;
		const foe = {
			figure, at: figure.position, fallen: null, limbs: [], armed: true, hurt: 0, vigour: 1, struck: 0, hits: 0, blood: {}, seat: null, level: null,
			update: (dt: number) => {
				if (goes) figure.position.addScaledVector(new Vector3(goes.way.x, 0, goes.way.z), goes.pace * dt);
				goes = null;
			},
			walk: (way: Vector3 | null, pace: number) => void (goes = way && { way, pace }),
			face: none, straighten: none, stow: none, heal: none, weaken: none, grab: none, astride: none, whom: () => null, dispose: none,
			get middle() { return figure.position.clone(); },
		};
		return { foe, body: { body: {}, look: null, dress: none, dispose: none }, outline: new Object3D() };
	},
}));

const made: number[] = [];
const forgets = () => {
	for (const e of made.splice(0)) for (const c of [Struck, Body, Side, In, Enemy]) delete c[e];
};
afterEach(forgets);

it('has the village fear the wolves that live, and no dead one', () => {
	const ecs = createWorld();
	const wolf = (x: number, fallen: true | null) => {
		const e = addEntity(ecs);
		made.push(e);
		for (const c of [Struck, Body, Side, In]) addComponent(ecs, e, c);
		Struck[e] = Object.assign(Object.create(Wolf.prototype) as Wolf, { at: new Vector3(x, 0, 0), fallen });
		[Side[e], In[e]] = ['foe', 'valley'];
	};
	wolf(1, null);
	wolf(2, true);
	const game = { ecs, outside: true, realm: { in: false } } as unknown as Game;
	expect(threats(game).map((at) => at.x)).toEqual([1]);
});

it.each([[1, 12], [0, 20], [3, 19.5], [4, 23], [1, 23], [9, 12]])('has villager %i, whom another page let go of at %i, go back to their day', (n, hours) => {
	const who = FOLK[n];
	for (const [stand, left] of [{ x: 15, z: 60 }, door(9).inside].flatMap((at) => [0, 1 / 90].map((left) => [at, left] as const))) {
		let leads = false;
		const of = { folk: new Map(), harm: () => {} };
		const moves = (e: number, i: number) => (i === n && leads ? (Enemy[e].at.set(stand.x, 0, stand.z), 'runs') : null);
		const game = {
			ecs: createWorld(), hours, feet: { x: 20, y: 0, z: 75 }, desk: { asks: false, answers: null, talk: null, caught: null }, figures: { clothe: () => ({ worn: [], covers: new Set() }), clip: () => null }, stage: { camera: new PerspectiveCamera() },
			looks: new Map(), herd: [], astride: new Set(), gore: { forget: () => {} }, flock: { of }, host: { frights: { moves, follows: () => false } }, tapers: { due: () => null, settle: () => {}, follow: () => {}, tend: () => {} },
			eyes: [], outside: true, realm: { in: false }, loans: () => null, fray: { calm: true }, hands: {}, life: { dead: null },
		} as unknown as Game;
		const run = villagers(game, new Scene());
		const steps = (seconds: number) => { for (let t = 0; t < seconds; t += 1 / 30) run(1 / 30, 0); };
		steps(0.5);
		const e = Folk.findIndex((v) => v?.who === who);
		leads = true;
		steps(3);
		leads = false;
		Folk[e].fear!.left = left;
		let most = 0;
		for (let k = 0; k < 90 * 30; k++) {
			const was = Enemy[e].at.clone();
			run(1 / 30, 0);
			if (Folk[e].walk) most = Math.max(most, Enemy[e].at.distanceTo(was));
		}
		const [{ at, fear }, to] = [Folk[e], post(who, hours)];
		expect(fear).toBeUndefined();
		expect(most, 'they walk, and are not put there').toBeLessThan(2);
		expect(Math.hypot(at.x - to.x, at.z - to.z)).toBeLessThan(Math.hypot(stand.x - to.x, stand.z - to.z) / 2 + 1.5);
		Folk.length = Enemy.length = 0;
	}
});

it('has the herder sell another horse for the deed of a dead one, and only for its price', () => {
	const n = FOLK.findIndex((f) => f.row === 'herder');
	const to = post(FOLK[n], 9);
	const pack = new Pack();
	const herd = [0, 1, 2].map((own) => saddled(Math.random, own));
	for (const own of [0, 1, 2]) stock(pack.kept, own);
	const camera = new PerspectiveCamera();
	const desk = { asks: false, answers: null as number | null, caught: null, talk: null as { line: string; choices: [string, string][] } | null };
	const game = {
		ecs: createWorld(), hours: 9, feet: { x: to.x, y: 0, z: to.z + 1.5 }, desk, pack, herd, figures: { clothe: () => ({ worn: [], covers: new Set() }), clip: () => null }, stage: { camera },
		looks: new Map(), astride: new Set(), gore: { forget: () => {} }, flock: { of: { folk: new Map(), harm: () => {} } }, host: { frights: { moves: () => null, follows: () => false } }, tapers: { due: () => null, settle: () => {}, follow: () => {}, tend: () => {} },
		eyes: [], outside: true, realm: { in: false }, loans: () => null, fray: { calm: true }, hands: {}, life: { dead: null }, menu: null, ground: { struck: () => null }, thefts: { wary: new Map() },
	} as unknown as Game;
	const run = villagers(game, new Scene());
	const asks = () => {
		const head = Enemy[Folk.findIndex((v) => v?.who === FOLK[n])].figure.getObjectByName('head')!.getWorldPosition(new Vector3());
		camera.position.set(head.x, head.y, head.z + 1.5);
		camera.lookAt(head);
		camera.updateMatrixWorld(true);
		Object.assign(game.feet, { x: head.x, z: head.z + 1.5 });
		desk.asks = true;
		run(1 / 30, 0);
		return desk.talk!.choices.map(([key]) => key);
	};
	const leaves = () => { desk.asks = true; run(1 / 30, 0); };
	const answers = (key: number) => { desk.answers = key; run(1 / 30, 0); };
	for (let k = 0; k < 10; k++) run(1 / 30, 0);

	expect(asks()).toEqual(['1', 'E']);
	leaves();
	wound(herd[1], HEALTH, { x: 0, z: 1 });
	expect(asks()).toEqual(['1', '2', 'E']);
	answers(2);
	expect(herd[1].down, 'they have no coin').toBeDefined();
	pack.add('coin', HORSE + 5);
	answers(2);
	expect(herd[1].down).toBeUndefined();
	expect(pack.count('coin')).toBe(5);
	expect(Math.hypot(herd[1].x - game.feet.x, herd[1].z - game.feet.z)).toBeLessThan(6);
	expect(desk.talk!.choices.map(([key]) => key)).toEqual(['1', 'E']);
	answers(2);
	expect(pack.count('coin')).toBe(5);

	herd[2].x += 900;
	herd[2].post = { x: herd[2].x, z: herd[2].z };
	pack.add('coin', HORSE);
	answers(2);
	expect(pack.count('coin'), 'lost since they were asked, and not offered').toBe(HORSE + 5);
	leaves();
	expect(asks()).toEqual(['1', '2', 'E']);
	Object.assign(herd[2], { x: game.feet.x, z: game.feet.z });
	answers(2);
	expect([pack.count('coin'), desk.talk], 'found since').toEqual([HORSE + 5, null]);

	wound(herd[1], HEALTH, { x: 0, z: 1 });
	const bag = saddlebag(pack.kept, 1);
	bag.grid.placed.splice(bag.grid.placed.findIndex(({ item }) => item.item_ref === DEED), 1);
	expect(asks(), 'without the deed').toEqual(['1', 'E']);
	Folk.length = Enemy.length = 0;
});

/** What a frame may come to, where the whole of one way is up to ten times that. */
const MOST = 45_000;
/** How often a frame asks how far apart things are or which square one is in, which is what looking for a way comes to. */
function work(does: () => void): number {
	let n = 0;
	const was = { hypot: Math.hypot, floor: Math.floor };
	Math.hypot = (...of) => (n++, was.hypot(...of));
	Math.floor = (of) => (n++, was.floor(of));
	try {
		does();
	} finally {
		Object.assign(Math, was);
	}
	return n;
}

const online = { flock: { of: { folk: new Map(), harm: () => {} } }, host: { frights: { moves: () => null, follows: () => false } } };
const village = (hours: number, how: string) => {
	HAMLET.forEach(({ house }, i) => founded(i, furnished(JSON.parse(readFileSync(new URL(`../stands/${house}.json`, import.meta.url), 'utf8')) as Stand, goods(PLANS[house as keyof typeof PLANS]))));
	return {
		ecs: createWorld(), hours, feet: { x: 20, y: 0, z: 75 }, desk: { asks: false, answers: null, talk: null, caught: null }, figures: { clothe: () => ({ worn: [], covers: new Set() }), clip: () => null }, stage: { camera: new PerspectiveCamera() },
		looks: new Map(), herd: [], astride: new Set(), lies: {}, flock: null, host: null, tapers: { due: () => null, settle: () => {}, follow: () => {}, tend: () => {} },
		eyes: [], outside: true, realm: { in: false }, loans: () => null, fray: { calm: true }, hands: {}, life: { dead: null }, ...(how === 'online' && online),
	} as unknown as Game;
};

it.each([17, 21].flatMap((hours) => [60, 30].flatMap((rate) => ['alone', 'online'].map((how) => [hours, rate, how] as const))))('has all who are frightened as others set out at %i run at once at %i frames a second, %s, and none toward the wolf', (hours, rate, how) => {
	const game = village(hours - 0.01, how);
	const run = villagers(game, new Scene());
	const frame = () => run(1 / rate, 0);
	for (let k = 0; k < 8 * rate; k++) frame();
	game.hours = hours;
	frame();
	if (hours === 21) for (let k = 0; k < rate; k++) frame();
	const bodies = () => Folk.flatMap((v, e) => (v && Enemy[e] ? [e] : []));
	const seeking = () => Folk.filter((v) => v?.walk?.seeks).length;
	expect(seeking(), 'who look for their way').toBeGreaterThan(0);
	const out = bodies().filter((e) => Folk[e].house === undefined && !Folk[e].who.fights);
	const by = (e: number) => out.filter((o) => Enemy[o].at.distanceTo(Enemy[e].at) < 12).length;
	const mid = Enemy[out.sort((a, b) => by(b) - by(a))[0]].at;
	const wolf = addEntity(game.ecs);
	made.push(wolf);
	for (const c of [Struck, Body, Side, In]) addComponent(game.ecs, wolf, c);
	const at = new Vector3(mid.x + 5, 0, mid.z + 3);
	Struck[wolf] = Object.assign(Object.create(Wolf.prototype) as Wolf, { at, fallen: null });
	[Side[wolf], In[wolf]] = ['foe', 'valley'];
	const began = new Map<number, { frames: number; moved: number | null; from: Vector3; within: boolean }>();
	const far = (a: Vector3) => Math.hypot(a.x - at.x, a.z - at.z);
	for (let k = 0; k < 8 * rate; k++) {
		const was = new Map(bodies().map((e) => [e, Enemy[e].at.clone()]));
		expect(work(frame), `frame ${k}`).toBeLessThan(MOST);
		for (const e of was.keys()) if (Enemy[e] && Folk[e].house === undefined) footing.collide(Enemy[e].at, 0.3);
		for (const [e, from] of was) {
			const { fear, walk, house } = Folk[e];
			if (!began.has(e) && fear && !fear.fights && walk) began.set(e, { frames: 0, moved: null, from, within: house !== undefined });
			const one = began.get(e);
			if (!one) continue;
			one.frames++;
			if (one.moved === null && Enemy[e].at.distanceTo(from) > 1e-3) one.moved = one.frames;
			if (one.frames === rate && !one.within) expect(far(Enemy[e].at), `${Folk[e].who.id} after a second`).toBeGreaterThanOrEqual(far(one.from));
		}
	}
	expect(began.size).toBeGreaterThan(1);
	for (const [e, { moved }] of began) expect(moved, Folk[e].who.id).toBeLessThanOrEqual(2);
	Folk.length = Enemy.length = 0;
});

it.each(['alone', 'online'])('has no frame look far for a way when many set out at once, %s, and all of them soon on it', (how) => {
	const game = village(6.99, how);
	const run = villagers(game, new Scene());
	for (let k = 0; k < 60; k++) run(1 / 60, 0);
	const setOut = new Set<number>();
	for (const hours of [7, 9, 12, 13, 17, 20, 21]) {
		// No further at a time than the clock itself goes, or they are put there.
		for (; game.hours < hours; game.hours += 0.01) run(0, 0);
		let frames = 0;
		const seeks = () => Folk.flatMap((v, e) => (v?.walk?.seeks ? [e] : []));
		do {
			for (const e of seeks()) setOut.add(e);
			expect(work(() => run(1 / 60, 0)), `at ${hours}, frame ${frames}`).toBeLessThan(MOST);
		} while (seeks().length && ++frames < 1000);
		expect(frames, `at ${hours}`).toBeLessThan(400);
	}
	expect(setOut.size).toBeGreaterThan(12);
	Folk.length = Enemy.length = 0;
});

/** How often each of those who flee turns by more than a right angle in twelve seconds, with a wolf set down at `x`, `z` that stays there or goes for the nearest. */
function turns(hours: number, x: number, z: number, hunts: boolean, rate = 60): Map<string, number> {
	const game = village(hours - 0.01, 'alone');
	const run = villagers(game, new Scene());
	const frame = () => run(1 / rate, 0);
	for (let k = 0; k < 4 * rate; k++) frame();
	game.hours = hours;
	frame();
	const wolf = addEntity(game.ecs);
	made.push(wolf);
	for (const c of [Struck, Body, Side, In]) addComponent(game.ecs, wolf, c);
	const at = new Vector3(x, 0, z);
	Struck[wolf] = Object.assign(Object.create(Wolf.prototype) as Wolf, { at, fallen: null });
	[Side[wolf], In[wolf]] = ['foe', 'valley'];
	const [all, goes] = [new Map<string, number>(), new Map<number, Vector3>()];
	for (let k = 0; k < 12 * rate; k++) {
		const was = new Map(Folk.flatMap((v, e) => (v && Enemy[e] ? [[e, Enemy[e].at.clone()] as const] : [])));
		frame();
		let near: Vector3 | null = null;
		for (const [e, from] of was) {
			if (!Enemy[e]) continue;
			if (Folk[e].house === undefined) footing.collide(Enemy[e].at, 0.3);
			if (Folk[e].house === undefined && (!near || at.distanceTo(Enemy[e].at) < at.distanceTo(near))) near = Enemy[e].at;
			const { fear, house, who } = Folk[e];
			const way = Enemy[e].at.clone().sub(from).setY(0);
			if (!fear || fear.fights || house !== undefined || way.length() < 1e-3) continue;
			const had = goes.get(e);
			if (had && had.dot(way) < 0) all.set(who.id, (all.get(who.id) ?? 0) + 1);
			else if (!all.has(who.id)) all.set(who.id, 0);
			goes.set(e, way);
		}
		if (hunts && near && at.distanceTo(near) > 1) at.add((near as Vector3).clone().sub(at).setY(0).setLength(4.5 / rate));
	}
	Folk.length = Enemy.length = 0;
	forgets();
	return all;
}

/** Places 0.23 m apart, twelve by eight about the middle: every other one of them, or every eighth. Which way each runs hangs on where the wolf is set down, so no one place says much. */
const AROUND = Array.from({ length: 96 }, (_, k) => [k % 12, Math.floor(k / 12)]);
const HALF = AROUND.filter(([p, q]) => (p + q) % 2 === 1);
const EIGHTH = AROUND.filter(([p, q]) => q % 2 === 1 && (p + q) % 4 === 2);
/** At how many of the places anyone may turn seven times or more, and how often they may at the middle one. No place is to have as many as seven (#708). */
it.each([
	[21, 0, 94, true, 'fresh', HALF, 6, 5],
	[21, 0, 94, true, 'learnt', EIGHTH, 2, 5],
	[21, 9, 95, true, 'fresh', EIGHTH, 6, 7],
	[21, 9, 95, true, 'learnt', EIGHTH, 6, 7],
	[21, 0, 100, true, 'fresh', EIGHTH, 3, 5],
	[19, 0, 94, false, 'fresh', EIGHTH, 1, 3],
] as const)('has few who flee at %i from a wolf about %i, %i turn to and fro (it hunts: %s, ground: %s)', (hours, x, z, hunts, ground, places, many, middle) => {
	let fled = 0;
	unknown();
	const learning = learns({ x: 20, z: 75 });
	for (let k = ground === 'learnt' ? 20_000 : 0; k > 0; k--) learning.next();
	const most = places
		.map(([p, q]) => {
			if (ground === 'fresh') unknown();
			const all = [...turns(hours, x + (p - 5.5) * 0.23, z + (q - 3.5) * 0.23, hunts, 30).values()];
			fled += all.length;
			return Math.max(...all);
		})
		.sort((a, b) => a - b);
	const half = most.length / 2;
	expect(most.filter((n) => n >= 7).length, `seven or more of ${most}`).toBeLessThanOrEqual(many);
	expect((most[half - 1] + most[half]) / 2, `the middle of ${most}`).toBeLessThanOrEqual(middle);
	expect(most[most.length - 1], `the worst of ${most}`).toBeLessThan(30);
	expect(fled).toBeGreaterThan(most.length * 2);
}, 120_000);
