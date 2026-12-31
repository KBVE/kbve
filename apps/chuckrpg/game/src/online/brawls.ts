import { Vector3 } from 'three';
import type { Spot } from '../dungeon';
import { Fray, type Fighter, type Prize } from '../fray';
import { State } from '../mind';
import { LANDS } from '../swing';

/** Ticks a second in the zone, and every how many a place is written down. */
const RATE = 30;
const EACH = 6;
/** As `move` and `turn` of src/foe.ts have them. */
const [TURNS, EASES, GETS, QUICK] = [7, 9, 9, 20];
/** As src/systems/attack.ts has it, and how far past its reach a blow is taken to meet someone here. */
const [STOPS, MEETS] = [0.07, 0.3];

type Place = [x: number, z: number];

interface Bout {
	name: string;
	seconds: number;
	foes: { at: Place; yaw: number; bound?: Place }[];
	/** Whom they are after: the first is the player. Each goes so fast along x and z for a second, then on by the next, over and over; and stands so high. */
	preys: { at: Place; goes: Place[]; guards?: boolean; up?: number }[];
	/** What bars sight and way. */
	wall?: [Place, Place];
	/** At which tick a foe is struck and by which prey, has its blow turned aside, or loses its arm; when the player dies, and a noise heard so far off. */
	hits?: [tick: number, foe: number, by: number][];
	turns?: [tick: number, foe: number, long: number][];
	maims?: [tick: number, foe: number][];
	dies?: number;
	noise?: [tick: number, x: number, z: number, far: number];
}

const STILL: Place[] = [[0, 0]];
const facing = (x: number, z: number): Bout['foes'][number] => ({ at: [x, z], yaw: Math.atan2(-x, -z) });

const BOUTS: Bout[] = [
	{ name: 'one', seconds: 16, foes: [facing(0.5, 7)], preys: [{ at: [0, 0], goes: STILL }] },
	{ name: 'back turned', seconds: 8, foes: [{ at: [0, 5], yaw: 0 }], preys: [{ at: [0, 0], goes: [[0, 0.8]] }] },
	{ name: 'three', seconds: 20, foes: [facing(-0.8, 8), facing(0.9, 8.3), facing(0.1, 8.8)], preys: [{ at: [0, 0], goes: STILL }] },
	{ name: 'six, on the move', seconds: 20, foes: [-2.5, -1.5, -0.5, 0.5, 1.5, 2.5].map((x) => facing(x, 7.5 + Math.abs(x) / 3)), preys: [{ at: [0, 0], goes: [[0, 0], [1.4, 0], [0, -1.6], [-1.4, 0.3], [0.4, 1.8]] }] },
	{ name: 'left behind', seconds: 14, foes: [facing(0, 5), facing(1, 6)], preys: [{ at: [0, 0], goes: [[0, 0], [0, 0], ...Array.from({ length: 12 }, (): Place => [0, -4])] }] },
	{ name: 'struck', seconds: 14, foes: [facing(-0.7, 6), facing(0.7, 6.5)], preys: [{ at: [0, 0], goes: STILL }, { at: [3, 1], goes: STILL }], hits: [[20, 0, 0], [110, 0, 0], [118, 0, 0], [150, 1, 1], [160, 1, 1], [215, 1, 1], [260, 0, 1], [262, 1, 1]] },
	{ name: 'turned aside', seconds: 12, foes: [facing(0, 4)], preys: [{ at: [0, 0], goes: STILL }], turns: [[95, 0, 1.2], [200, 0, 0.56]] },
	{ name: 'the village too', seconds: 16, foes: [facing(-1, 7), facing(0, 7.4), facing(1, 7), facing(2, 7.8)], preys: [{ at: [0, 0], goes: [[0, 0], [-1, -1]] }, { at: [2.5, 2], goes: STILL }, { at: [-4, 1], goes: [[0.6, 0], [-0.6, 0]], guards: true }] },
	{ name: 'a wall between', seconds: 18, foes: [facing(-1, 6), facing(1.2, 6.4)], preys: [{ at: [0, 0], goes: [[0, 0], [0, 0], [4, 0], [0, 0], [0, 0], [0, 0], [0, 0], [-4, 0], [0, 0]] }], wall: [[1.5, 3], [6, 3]] },
	{ name: 'an arm lost', seconds: 12, foes: [facing(0, 5), facing(1, 5.5)], preys: [{ at: [0, 0], goes: STILL }], maims: [[150, 0]] },
	{ name: 'dead', seconds: 12, foes: [{ ...facing(0, 5), bound: [0, 20] }, facing(1, 5.5)], preys: [{ at: [0, 0], goes: STILL }], dies: 170 },
	{ name: 'a noise', seconds: 20, foes: [{ at: [0, 12], yaw: 0 }, { at: [3, 14], yaw: 1 }], preys: [{ at: [0, -30], goes: STILL }], noise: [15, 1, 6, 7] },
	{ name: 'a noise far off', seconds: 24, foes: [{ at: [0, 12], yaw: 0, bound: [0, 90] }, { at: [30, 12], yaw: 0, bound: [30, 90] }], preys: [{ at: [0, -40], goes: STILL }], noise: [15, 36, 12, 60] },
	{ name: 'only the village', seconds: 14, foes: [facing(-2, 6), facing(-1, 6.2), facing(0, 5.8), facing(1, 6.2), facing(2, 6)], preys: [{ at: [0, -40], goes: STILL }, { at: [0, 0], goes: STILL }] },
	{ name: 'backing off', seconds: 24, foes: [facing(0, 5)], preys: [{ at: [0, 0], goes: [[0, 0], [0, 0], [0, 0], [0, -0.6], [0, -0.7], [0, 0], [0, -0.8], [0, -0.5], [0, -0.9], [0, 0], [0, -0.65]] }] },
	{ name: 'on a ledge', seconds: 6, foes: [facing(0, 4)], preys: [{ at: [0, 0], goes: STILL, up: 2.8 }] },
	{ name: 'below a ledge', seconds: 6, foes: [facing(0, 4)], preys: [{ at: [0, 0], goes: STILL, up: 2 }] },
	{ name: 'aside', seconds: 5, foes: [{ at: [0, 0], yaw: 1.7 }, { at: [0, -1], yaw: -1.2 }], preys: [{ at: [0, 5], goes: STILL }] },
	{ name: 'one who is passed', seconds: 9, foes: [facing(0, 5)], preys: [{ at: [0, 0], goes: [[0, -1.9]] }, { at: [4.4, -9], goes: STILL }] },
	{ name: 'a grudge', seconds: 14, foes: [facing(0, 5)], preys: [{ at: [-0.5, 3], goes: [[2, 0.1]] }, { at: [4, 5], goes: [[2.2, 0]] }], hits: [[25, 0, 1]] },
	{ name: 'a guard', seconds: 8, foes: [facing(0, 4)], preys: [{ at: [0, 0], goes: STILL }, { at: [0, 11.5], goes: STILL, guards: true }] },
	{ name: 'a guard far off', seconds: 6, foes: [facing(0, 6)], preys: [{ at: [0, 0], goes: STILL }, { at: [0, 14.5], goes: STILL, guards: true }] },
	{ name: 'a throng', seconds: 20, foes: Array.from({ length: 9 }, (_, i) => facing((i % 3) * 0.4 - 0.4, 4 + Math.floor(i / 3) * 0.4)), preys: [{ at: [0, 0], goes: [[0, 0], [0, 0], [0, 1.5], [0, 1.5], [0, 0], [1, -1], [0, 0], [-1, -1]] }] },
	{ name: 'no room', seconds: 5, foes: [facing(0, 0.8), facing(-0.6, 0.9), facing(0.6, 0.9)], preys: [{ at: [0, 0], goes: STILL }], turns: [[1, 1, 4], [1, 2, 4]] },
];

/** The same numbers for the page and the zone. */
function dice(): () => number {
	let own = 7;
	return () => (own = (own * 16_807) % 2_147_483_647) / 2_147_483_647;
}

/** A raider with bare hands, who walks and turns as src/foe.ts does where nothing stands. */
class Body implements Fighter {
	readonly at: Vector3;
	readonly figure = { rotation: { y: 0 } };
	hits = 0;
	by: number | null = null;
	armed = true;
	readonly reach = 0.78;
	readonly blows = 2;
	stopped = 0;
	raised: number | null = null;
	step = 0;
	private readonly going = new Vector3();
	private way: Vector3 | null = null;
	private pace = 0;
	private watch: Vector3 | null = null;

	constructor({ at: [x, z], yaw }: Bout['foes'][number]) {
		this.at = new Vector3(x, 0, z);
		this.figure.rotation.y = yaw;
	}

	walk(way: Vector3 | null, pace: number): void {
		[this.way, this.pace] = [way, pace];
	}

	face(at: Vector3): void {
		this.watch = at.clone();
	}

	raise(t: number | null, step = 0): void {
		[this.raised, this.step] = [t, step];
	}

	move(dt: number): void {
		const { at, going, watch, way } = this;
		going.lerp(way ? way.clone().multiplyScalar(this.pace) : new Vector3(), 1 - Math.exp(-dt * (watch ? QUICK : GETS)));
		if (!way && going.lengthSq() < 1e-3) going.setScalar(0);
		at.addScaledVector(going, dt);
		const to = watch ? watch.sub(at) : way;
		if (to) {
			const off = Math.atan2(to.x, to.z) - this.figure.rotation.y;
			const round = Math.atan2(Math.sin(off), Math.cos(off));
			const y = this.figure.rotation.y + Math.sign(round) * Math.min(TURNS * dt, Math.abs(round) * (1 - Math.exp(-dt * EASES)));
			this.figure.rotation.y = Math.atan2(Math.sin(y), Math.cos(y));
		}
		this.stopped -= dt;
		this.way = this.watch = null;
	}
}

const cross = (a: Spot, b: Spot, [x, z]: Place) => (b.x - a.x) * (z - a.z) - (b.z - a.z) * (x - a.x);
const spot = ([x, z]: Place): Spot => ({ x, z });

/** Whether a wall does not lie between two places. */
function open(wall: Bout['wall'], a: Spot, b: Spot): boolean {
	if (!wall) return true;
	const [p, q] = wall;
	return cross(a, b, p) * cross(a, b, q) >= 0 || cross(spot(p), spot(q), [a.x, a.z]) * cross(spot(p), spot(q), [b.x, b.z]) >= 0;
}

/** Straight there, or by the nearer end of the wall. */
function leads(wall: Bout['wall'], from: Spot, to: Spot): Vector3 | null {
	let on = to;
	if (wall && !open(wall, from, to)) {
		const long = Math.hypot(wall[1][0] - wall[0][0], wall[1][1] - wall[0][1]);
		const out = [(wall[1][0] - wall[0][0]) / long / 2, (wall[1][1] - wall[0][1]) / long / 2];
		const ends = [spot([wall[0][0] - out[0], wall[0][1] - out[1]]), spot([wall[1][0] + out[0], wall[1][1] + out[1]])];
		const far = (p: Spot) => Math.hypot(p.x - from.x, p.z - from.z) + Math.hypot(p.x - to.x, p.z - to.z);
		on = far(ends[0]) <= far(ends[1]) ? ends[0] : ends[1];
	}
	const way = new Vector3(on.x - from.x, 0, on.z - from.z);
	return way.length() > 0.02 ? way.normalize() : null;
}

/** The villagers' numbers, beyond those of all who fight. */
const FIRST = 100;
const round = (v: number) => Math.round(v * 1000) / 1000;

function fought(bout: Bout) {
	const { foes, preys, wall, seconds } = bout;
	const all = new Map(foes.map((f, i) => [i, new Body(f)]));
	const at = preys.map((p) => new Vector3(p.at[0], p.up ?? 0, p.at[1]));
	const others = new Map(preys.slice(1).map((p, i): [number, Prize] => [FIRST + i + 1, { near: () => at[i + 1], guards: p.guards }]));
	const fray = new Fray((e) => (e < FIRST ? 'foe' : 'folk'), {
		sees: (a, b) => open(wall, a, b),
		way: (_, __, a, b) => leads(wall, a, b),
		bound: (e) => (foes[e].bound ? spot(foes[e].bound) : null),
	}, dice());
	const does = foes.map(() => '');
	const trail: number[][][] = foes.map(() => []);
	const blows: number[][] = [];
	for (let t = 0; t < seconds * RATE; t++) {
		for (const [tick, foe, by] of bout.hits ?? []) if (tick === t) Object.assign(all.get(foe)!, { hits: all.get(foe)!.hits + 1, by: by ? FIRST + by : null });
		for (const [tick, foe, long] of bout.turns ?? []) if (tick === t) fray.turn(foe, long);
		for (const [tick, foe] of bout.maims ?? []) if (tick === t) all.get(foe)!.armed = false;
		if (bout.noise?.[0] === t) fray.rumour(new Vector3(bout.noise[1], 0, bout.noise[2]), bout.noise[3]);
		const was = foes.map((_, i) => all.get(i)!.raised ?? 0);
		fray.update(1 / RATE, all, { at: at[0], yaw: 0, dead: t >= (bout.dies ?? Infinity) }, others);
		for (const [i, body] of all) {
			const { state, on } = fray.mind(i)!;
			does[i] += { [State.Idle]: 'i', [State.Hunt]: 'h', [State.Guard]: 'g', [State.Strike]: 's', [State.Reel]: 'r' }[state as number];
			if (body.raised === null || body.raised < LANDS || was[i] >= LANDS) continue;
			const nth = on === 'player' ? 0 : on! - FIRST;
			const far = Math.hypot(at[nth].x - body.at.x, at[nth].z - body.at.z);
			blows.push([t, i, nth, body.step, round(far)]);
			if (far < body.reach + MEETS) body.stopped = STOPS;
		}
		for (const [i, body] of all) {
			body.move(1 / RATE);
			if (t % EACH === EACH - 1) trail[i].push([body.at.x, body.at.z, body.figure.rotation.y].map(round));
		}
		preys.forEach(({ goes }, i) => {
			const [x, z] = goes[Math.floor(t / RATE) % goes.length];
			at[i].add(new Vector3(x / RATE, 0, z / RATE));
		});
	}
	return { ...bout, does, blows, trail };
}

/** How raiders fight on a page, for the zone's own to be held to: apps/chuckrpg/game/sim/tests/brawls.json. */
export const brawls = (): string => `[\n${BOUTS.map((b) => JSON.stringify(fought(b))).join(',\n')}\n]\n`;
