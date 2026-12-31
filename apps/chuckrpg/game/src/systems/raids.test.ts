import { addComponent, addEntity, createWorld } from 'bitecs';
import { Object3D, PerspectiveCamera, Scene, Vector3 } from 'three';
import { afterEach, expect, it, vi } from 'vitest';
import { Body, Enemy, Folk, In, Side, Struck, type Game } from '../game';
import { Chase } from '../chase';
import { GIRTH, clear, clearance, seekPath, unhoused, type Horse } from '../horse';
import { SETS_OUT, chance } from '../raid';
import { Round, SEEKS, Turns, turns, whole, type Search, type Seek } from '../search';
import { rig } from '../rig.fixture';
import { GAITS, mounted, ride as rides } from '../ride';
import { STEEPEST, tread } from '../slope';
import { HAMLET, footing, ground } from '../valley';
import { REROUTES, Wolf } from '../wolf';
import { villagers } from './folk';
import { raids } from './raids';

/** How many steps of looking for ways this frame has done, of any caller. */
const did = vi.hoisted(() => ({ steps: 0 }));
vi.mock('../horse', async (real) => {
	const horse = await real<typeof import('../horse')>();
	function* seekPath(...of: Parameters<typeof horse.seekPath>): Search<ReturnType<typeof horse.path>> {
		for (const search = horse.seekPath(...of); ; yield) {
			const { done, value } = search.next();
			did.steps++;
			if (done) return value;
		}
	}
	return { ...horse, seekPath, path: (...of: Parameters<typeof horse.path>) => whole(seekPath(...of)) };
});

/** Bodies that walk, are kept out of walls, and do nothing else. */
vi.mock('./foes', async (real) => {
	const none = () => {};
	const body = ({ x, z }: { x: number; z: number }) => {
		const figure = new Object3D();
		figure.position.set(x, 0, z);
		figure.add(Object.assign(new Object3D(), { name: 'head' }));
		return {
			figure, at: figure.position, fallen: null, limbs: [], armed: true, hurt: 0, vigour: 1, struck: 0, hits: 0, by: null, blood: {}, seat: null, level: null, way: null as Vector3 | null,
			walk(way: Vector3 | null, pace: number) { this.way = way && way.clone().multiplyScalar(pace); },
			update: none, straighten: none, raise: none, face: none, stow: none, heal: none, weaken: none, grab: none, astride: none, whom: () => null, dispose: none,
			get middle() { return figure.position.clone(); },
		};
	};
	const homes: string[] = [];
	return {
		...(await real<typeof import('./foes')>()),
		arm: () => [{}, new Object3D()], home: (e: number) => homes[e] ?? '', send: (_: Game, e: number) => void (In[e] = 'valley'),
		remove: (_: Game, e: number) => {
			const { x, z } = Enemy[e].at;
			delete Enemy[e];
			return { id: homes[e], kind: 'bandit', at: { x, z }, yaw: 0, gone: 0 };
		},
		muster: (_: unknown, who: { at: { x: number; z: number } }) => ({ foe: body(who.at), body: { body: {}, look: null, dress: none, dispose: none }, outline: new Object3D() }),
		dwells: (game: Game, who: { id: string; at: { x: number; z: number } }) => {
			const e = addEntity(game.ecs);
			[homes[e], Enemy[e]] = [who.id, body(who.at) as never];
			return e;
		},
	};
});
afterEach(() => void (Folk.length = Enemy.length = In.length = Struck.length = Side.length = 0));

const setup = (hours: number) => ({
	ecs: createWorld(), hours, feet: new Vector3(20, 0, 75), marches: new Set(), pack: { news: [] }, gore: { near: () => null }, desk: { asks: false, answers: null, talk: null, caught: null }, figures: { clothe: () => ({ worn: [], covers: new Set() }), clip: () => null }, stage: { camera: new PerspectiveCamera(), world: new Scene() },
	looks: new Map(), herd: [], astride: new Set(), lies: {}, flock: null, host: null, tapers: { due: () => null, settle: () => {}, follow: () => {}, tend: () => {} },
	eyes: [], outside: true, realm: { in: false }, loans: () => null, fray: { calm: true }, hands: {}, life: { dead: null },
}) as unknown as Game;

/** The houses with something on every side of them to go round, and a place 12 m off either side of each. */
const across = HAMLET.flatMap(({ block: { x, z } }) => [0, 1, 2, 3].map((k) => {
	const [dx, dz] = [Math.sin(k * 0.8) * 12, Math.cos(k * 0.8) * 12];
	return [{ x: x - dx, z: z - dz }, { x: x + dx, z: z + dz }] as const;
})).filter(([a, b]) => clearance(a) > 1 && clearance(b) > 1);

it.each([['a raider or a wolf', Infinity], ['a rider', STEEPEST]] as const)('%s who has to go round a house soon knows how', (_, steepest) => {
	const all = new Turns();
	const round = new Round((from, to) => seekPath(from, to, steepest), 1, all);
	const waits = across.filter(([a, b]) => !clear(a, b, steepest)).map(([a, b]) => {
		round.drop();
		round.look(a, b, 0);
		let frames = 0;
		for (; round.seeks; frames++) all.frame(), round.look(a, b, 0);
		return frames;
	});
	expect(waits.length).toBeGreaterThan(20);
	expect(Math.max(...waits)).toBeLessThan(30);
});

const roundTo = () => {
	const all = new Turns();
	const asked: { x: number; z: number }[] = [];
	const round = new Round(function* (_, to) {
		asked.push(to);
		for (let k = 0; k < 90; k++) yield;
		return [to];
	}, 1, all);
	const frame = (to: { x: number; z: number }) => (all.frame(), round.look({ x: 0, z: 0 }, to, 1 / 60));
	return { asked, round, frame };
};

it('ends the search for a goal that is given up, and drops the way to it', () => {
	const { asked, round, frame } = roundTo();
	for (let k = 0; k < 40; k++) frame({ x: 10, z: 0 });
	expect(round.way?.at(-1)).toMatchObject({ x: 10 });
	for (let k = 0; k < 29; k++) frame({ x: -10, z: 0 });
	expect(asked.map(({ x }) => x)).toEqual([10, -10]);
	expect(round.way, 'the way to the old one is gone at once').toBeNull();
	for (let k = 0; k < 3; k++) frame({ x: -10, z: 0 });
	expect(round.way?.at(-1)).toMatchObject({ x: -10 });
});

it('lets the search end for one who runs, and for goals that change each frame', () => {
	for (const goal of [(k: number) => ({ x: 10 + k * 0.2, z: 0 }), (k: number) => ({ x: k % 2 ? 10 : -10, z: 0 })]) {
		const { asked, round, frame } = roundTo();
		let found = 0;
		for (let k = 0; k < 300; k++) {
			const had = round.way;
			frame(goal(k));
			found += Number(!!round.way && round.way !== had);
		}
		expect(found).toBeGreaterThan(3);
		expect(asked.length).toBeLessThan(13);
	}
});

const PACK = { x: 4, z: 98 };
/** Everyone at once: a raid that is struck at, a pack in the village, two riders after one who gallops, and people who flee. */
async function crowded(rate: number, seconds: number, seed = 7) {
	const random = vi.spyOn(Math, 'random').mockImplementation(() => (seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0) / 2 ** 32);
	const wolves = await rig('wolf');
	const dt = 1 / rate;
	const game = setup(48 + SETS_OUT[0] - 0.01);
	const [folk, raid] = [villagers(game, new Scene()), raids(game, new Scene())];
	const frames = { raider: 0, wolf: 0, rider: 0, villager: 0, frightened: 0 };
	const times = { raider: 0, wolf: 0, rider: 0, villager: 0, frightened: 0 };
	const told = { most: 0, stood: 0, struck: 0, fled: 0, buried: 0, steps: 0 };
	let who: keyof typeof frames = 'villager';
	const counted = new WeakSet<Seek>();
	const { asks } = turns;
	const spy = vi.spyOn(turns, 'asks').mockImplementation(function (this: Turns, seek, presses, afar) {
		const of = this as unknown as { now: number };
		if (!counted.has(seek)) {
			counted.add(seek);
			if (seek.since === null) times[who]++;
			const { search } = seek;
			const next = search.next.bind(search);
			search.next = (...a: []) => (told.steps++, next(...a));
		}
		asks.call(this, seek, presses, afar);
		if (who !== 'villager') frames[who] = Math.max(frames[who], of.now - seek.since!);
	});
	const pack = [0, 1, 2, 3].map((k) => {
		const wolf = new Wolf(wolves.body(), wolves.clips, { x: PACK.x + k * 2, z: PACK.z }, 0, { ground: (x, z) => ground({ x, z }), clear, clearance, round: new Round(seekPath, REROUTES) });
		const e = addEntity(game.ecs);
		for (const c of [Struck, Body, Side, In]) addComponent(game.ecs, e, c);
		[Struck[e], Side[e], In[e]] = [wolf, 'foe', 'valley'];
		return wolf;
	});
	const lead = { x: 0, z: 40 };
	const by = { ...mounted(0), speed: GAITS.Gallop };
	const riders = [0, 1].map((k) => ({ h: { x: 6 + k * 3, z: 20, own: k, yaw: 0 } as Horse, r: mounted(0), chase: new Chase() }));
	const [waits, still] = [new Map<number, number>(), new Map<number, number>()];
	for (let k = 0; k < rate * seconds; k++) {
		if (k === 1) game.hours = 48 + SETS_OUT[0] + chance(2) * (SETS_OUT[1] - SETS_OUT[0]) + 0.01;
		did.steps = told.steps = 0;
		turns.frame();
		who = 'rider';
		[lead.x, lead.z] = [Math.sin(k * dt * 0.25) * 30, 75 + Math.cos(k * dt * 0.25) * 45];
		const horse = { ...lead, yaw: Math.atan2(Math.cos(k * dt * 0.25) * 30, -Math.sin(k * dt * 0.25) * 45) } as Horse;
		for (const { h, r, chase } of riders) {
			rides(r, dt, chase.reins(h, r, horse, by, dt));
			h.yaw = r.yaw;
			if (!tread(h, r.yaw, r.speed * dt)) r.speed = 0;
			footing.collide(h, GIRTH);
			unhoused(h, GIRTH);
		}
		who = 'villager';
		const was = new Map(Folk.flatMap((v, e) => (v && Enemy[e] ? [[e, Enemy[e].at.clone()] as const] : [])));
		for (const e of was.keys()) (Enemy[e] as unknown as { way: Vector3 | null }).way = null;
		folk(dt, 0);
		for (const [e, v] of Folk.entries()) {
			if (!v) continue;
			const from = was.get(e);
			const body = Enemy[e] as unknown as { at: Vector3; way: Vector3 | null } | undefined;
			if (body?.way) body.at.addScaledVector(body.way, dt);
			if (body && v.house === undefined) (Enemy[e].level ?? footing).collide(body.at, 0.3);
			const waited = v.walk?.seeks ? (waits.get(e) ?? 0) + 1 : 0;
			waits.set(e, waited);
			const kind = v.fear && !v.fear.fights ? 'frightened' : 'villager';
			frames[kind] = Math.max(frames[kind], waited);
			if (waited === 1) times[kind]++;
			const by = Math.min(...pack.map((w) => Math.hypot(w.at.x - v.at.x, w.at.z - v.at.z)));
			const flees = !!v.fear && !v.fear.fights && !!v.walk && v.house === undefined && by < 18;
			const stands = flees && !!from && !!body && body.at.distanceTo(from) < 0.3 * dt;
			still.set(e, stands ? (still.get(e) ?? 0) + 1 : 0);
			told.fled += Number(flees);
			told.stood = Math.max(told.stood, still.get(e)!);
		}
		who = 'wolf';
		// Now on this side of a house and now on that.
		const side = Math.floor((k * dt) / 3) % 2 ? 9 : -9;
		const prey = [{ at: new Vector3(PACK.x + side, 0, 90), who: null as number | null }, ...Folk.flatMap((v, e) => (v && v.house === undefined && Enemy[e] ? [{ at: Enemy[e].at, who: e as number | null }] : []))];
		for (const p of prey) p.at.y = ground(p.at);
		for (const w of pack) w.update(dt, prey);
		who = 'raider';
		raid(dt, 0);
		for (const e of game.marches) {
			const b = Enemy[e] as unknown as { at: Vector3; way: Vector3 | null; hits: number };
			if (!waits.has(-e - 1)) waits.set(-e - 1, 0), (told.buried += Number(clearance(b.at) <= 0));
			if (b.way) b.at.addScaledVector(b.way, dt);
			footing.collide(b.at, 0.3);
			if (k % (4 * rate) !== 4 * rate - 1) continue;
			const from = across.flat().filter((p) => Math.hypot(p.x - b.at.x, p.z - b.at.z) > 26 && Math.hypot(p.x - b.at.x, p.z - b.at.z) < 45 && !clear(b.at, p));
			if (!from.length) continue;
			const p = from[(k * 7) % from.length];
			[game.feet.x, game.feet.z] = [p.x, p.z];
			b.hits++;
			told.struck++;
		}
		told.most = Math.max(told.most, told.steps, did.steps);
	}
	spy.mockRestore();
	random.mockRestore();
	return { frames, times, ...told };
}

it.each([60, 30])('has nobody starve when all look for ways at once at %i frames a second, with three steps a frame at the most', async (rate) => {
	const { frames, times, most, stood, struck, fled, buried } = await crowded(rate, 40);
	expect(most, 'steps in one frame').toBeLessThanOrEqual(SEEKS);
	expect(struck).toBeGreaterThan(5);
	expect(buried, 'raiders who appeared within something').toBe(0);
	expect(fled, 'frames of people who fled').toBeGreaterThan(100);
	expect(stood / rate, 'seconds one stood with wolves on every side').toBeLessThan(1.5);
	for (const [kind, n] of Object.entries(times)) expect(n, kind).toBeGreaterThan(1);
	for (const [kind, n] of Object.entries(frames)) expect(n / rate, `seconds a ${kind} waited`).toBeLessThan(8);
}, 120_000);

it('has raiders look for their ways with the villagers, a few steps a frame, and none of them stand for long', () => {
	const game = setup(48 + SETS_OUT[0] - 0.01);
	const [folk, raid] = [villagers(game, new Scene()), raids(game, new Scene())];
	const dt = 1 / 60;
	const still = new Map<number, number>();
	let [longest, struck, most] = [0, 0, 0];
	for (let k = 0; k < 60 * 80; k++) {
		if (k === 1) game.hours = 48 + SETS_OUT[0] + chance(2) * (SETS_OUT[1] - SETS_OUT[0]) + 0.01;
		did.steps = 0;
		turns.frame();
		folk(dt, 0);
		raid(dt, 0);
		most = Math.max(most, did.steps);
		for (const e of game.marches) {
			const b = Enemy[e] as unknown as { at: Vector3; way: Vector3 | null; hits: number };
			const was = b.at.clone();
			if (b.way) b.at.addScaledVector(b.way, dt);
			footing.collide(b.at, 0.3);
			const stands = !!b.way && b.at.distanceTo(was) < 0.2 * dt;
			still.set(e, stands ? (still.get(e) ?? 0) + 1 : 0);
			longest = Math.max(longest, still.get(e)!);
			if (k % 240 !== 239) continue;
			// Struck from behind some house or other, too far off to be fought.
			const from = across.flat().filter((p) => Math.hypot(p.x - b.at.x, p.z - b.at.z) > 26 && Math.hypot(p.x - b.at.x, p.z - b.at.z) < 45 && !clear(b.at, p));
			if (!from.length) continue;
			const p = from[(k * 7) % from.length];
			[game.feet.x, game.feet.z] = [p.x, p.z];
			b.hits++;
			struck++;
		}
	}
	expect(most, 'steps in one frame').toBeLessThanOrEqual(SEEKS);
	expect(longest, 'frames that one stood').toBeLessThan(4);
	expect(struck).toBeGreaterThan(10);
});

it('has a raider nobody sees go round houses, and gives it a body outside of them at once', () => {
	const game = setup(48 + SETS_OUT[0] - 0.01);
	const raid = raids(game, new Scene());
	const tick = () => (turns.frame(), raid(1 / 60, 0));
	const stand = (x: number, z: number) => ([game.feet.x, game.feet.z] = [x, z]);
	tick();
	game.hours = 48 + SETS_OUT[0] + chance(2) * (SETS_OUT[1] - SETS_OUT[0]) + 0.01;
	for (let k = 0; k < 6000 && !game.marches.size; k++) tick();
	let back = 0;
	for (let n = 0; n < 60 && game.marches.size; n++) {
		const [e] = game.marches;
		const b = Enemy[e] as unknown as { at: Vector3; hits: number };
		const [from, all] = [b.at.clone(), across.flat().filter((p) => Math.hypot(p.x - b.at.x, p.z - b.at.z) > 14 && Math.hypot(p.x - b.at.x, p.z - b.at.z) < 60 && !clear(b.at, p))];
		if (!all.length) {
			// On along the road, until there is a house by it.
			stand(from.x + 900, from.z);
			for (let k = 0; k < 120; k++) tick();
			stand(from.x + 20, from.z);
			for (let k = 0; k < 4; k++) tick();
			continue;
		}
		const p = all[(n * 7) % all.length];
		// Struck from behind a house, out of sight before it is round it, and seen again on its way.
		stand(p.x, p.z);
		b.hits++;
		tick();
		stand(p.x + 900, p.z);
		for (let k = 0; k < 10 + ((n * 37) % 400); k++) tick();
		expect(game.marches.size).toBe(0);
		const off = Math.hypot(p.x - from.x, p.z - from.z);
		stand(p.x + ((p.x - from.x) / off) * 18, p.z + ((p.z - from.z) / off) * 18);
		for (let k = 0; k < 4; k++) tick();
		for (const m of game.marches) expect(clearance(Enemy[m].at), `struck from ${p.x}, ${p.z}`).toBeGreaterThan(0);
		expect(game.marches.size, `seen after it was struck from ${p.x}, ${p.z}`).toBeGreaterThan(0);
		back++;
	}
	expect(back).toBeGreaterThan(20);
});
