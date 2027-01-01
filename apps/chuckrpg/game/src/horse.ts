/** How a wild horse of the valley's herd grazes, wanders and bolts: steered here, and only shown by its clips. */
import { ALTAR, BARROWS, HAMLET, built, known, road, walls, woods, stony } from './valley';
import { placed } from './haunts';
import { heading } from './heading';
import { GREENS } from './villages';
import type { Kept } from './save';
import { whole, type Search } from './search';
import { STEEPEST, fastest, steep, tread } from './slope';

export type Gait = 'Idle' | 'Eat' | 'Walk' | 'Trot' | 'Canter' | 'Gallop';

export interface Horse {
	x: number;
	z: number;
	/** Which way it faces, turning from +z toward +x. */
	yaw: number;
	gait: Gait;
	/** Where it is going, and until when it keeps to what it does, in seconds of its own. */
	to: { x: number; z: number } | null;
	until: number;
	clock: number;
	/** Saddled, and kept near its post rather than with the herd; the post is where it was last left. */
	tame?: boolean;
	post?: { x: number; z: number };
	/** Which of the party's horses it is, as its deed and saddlebag have it. */
	own?: number;
	/** Whose of the village it is, if anyone's. */
	keeper?: string;
	/** Where it is to be put at once. */
	sent?: { x: number; z: number };
	/** Its colour, one of COATS; the template's if none. */
	coat?: number;
	/** Its place at the rail by the altar, and how happy it is, 0 to 1: a horse of the party's has both. */
	stall?: { x: number; z: number };
	content?: number;
	/** What is left of it, how long it has lain dead, in seconds, and whether it runs from a wound until it is where it ran to. */
	health: number;
	down?: number;
	flees?: boolean;
	/** The nearest it has come to where it is going, and when; one that gets no nearer gives it up. */
	nearest?: { left: number; at: number };
	/** How fast it goes, where the ground holds it back, in metres a second. */
	speed?: number;
}

/** How much it takes: a few good arrows. */
export const HEALTH = 9;

/** Takes `harm` from a blow that came along `way`. One that lives runs from it, saddled or not. */
export function wound(h: Horse, harm: number, way: { x: number; z: number }): void {
	if (h.down !== undefined) return;
	h.health = Math.max(0, h.health - harm);
	if (h.content !== undefined) h.content = Math.max(0, h.content - (harm / HEALTH) * FRIGHTS);
	if (!h.health) {
		[h.gait, h.to, h.down] = ['Idle', null, 0];
		return;
	}
	[h.gait, h.flees] = ['Gallop', true];
	h.to = bolt(h, Math.atan2(way.x, way.z));
}

/** How fast each gait carries it, in metres a second: walk and trot as their clips stride, a gallop past the player. */
export const PACE: Record<Gait, number> = { Idle: 0, Eat: 0, Walk: 1.24, Trot: 1.88, Canter: 4, Gallop: 6 };
/** How fast the gallop clip itself strides, so that it is played faster to keep up. */
export const STRIDES = { Walk: 1.24, Trot: 1.88, Canter: 1.88, Gallop: 3.51 };
/** How many there are, and how far from the middle of the herd one wanders, in metres. */
export const HERD = 5;
const ROAMS = 11;
/** How near the player comes before they bolt, walking and running at them, and how far off they stop running. */
const SHY = 6;
const STARTLES = 13;
const SAFE = 32;
/** How far the tame one strays from its post. */
const TETHER = 2.5;
/** How far one tied at the rail can reach about it to graze, in metres. */
const TIED = 0.8;
/** How happy the party's horses are to begin with. */
const CONTENT = 0.8;
/** How long one that died before a save has lain, in seconds: long enough to lie still. */
const LONG_DEAD = 60;
/** How far from the valley's middle the herd keeps, in metres. */
const EDGE = 122;
/** How far apart the places looked at on a straight way are, and how long one walks into something before giving up, in seconds. */
const LOOKS = 1;
const BALKS = 2.5;
/** The grid a way round is found on: how wide each cell is and how far past both ends it reaches, in metres, and the most cells it may have. */
const CELL = 2;
const MARGIN = 40;
const CELLS = 80 * 80;
/** How wide the cells are by which one goes out of what that grid shuts in, in metres, and how many of them are looked at. */
const CLOSE = 0.5;
const OUTS = 2400;
/** How many cells about where it is going are looked at first, to tell a place that is shut in. */
const POCKET = 160;
/** How many cells are gone on from in one step of a search, and as how many one counts whose room is not known yet. */
const GOES = 48;
const ASKS = 8;
/** How fast it turns, in radians a second, and how far off straight away from a fright it looks for a way to run. */
const TURNS = 2.4;
const BOLTS = [0, 0.6, -0.6, 1.2, -1.2, 1.8, -1.8, Math.PI];
/** How wide one is, for trees and walls. */
export const GIRTH = 0.7;

/** How far from anything that cannot be walked through a place is, in metres. */
export const clearance = ({ x, z }: { x: number; z: number }): number => apart(x, z);

/** How far from any trunk, the road and the valley's edge a place is, in metres. */
function room(x: number, z: number): number {
	return Math.min(Math.abs(x - road(z)) - 6, EDGE - 10 - Math.max(Math.abs(x), Math.abs(z)), apart(x, z));
}

/** How far a place is from a box, given how far out past each pair of its sides it is: less than none inside, the further in. */
const inside = (a: number, b: number) => (a > 0 || b > 0 ? Math.hypot(Math.max(a, 0), Math.max(b, 0)) : Math.max(a, b));

/** How far from anything it cannot walk through a place is: trunks, boulders, barrows, houses and what else is built, in metres. */
function apart(x: number, z: number, trees: readonly { x: number; z: number; size: number }[] = woods()): number {
	let near = stony(x, z);
	for (const t of trees) near = Math.min(near, Math.hypot(t.x - x, t.z - z) - 1.5 * t.size);
	for (const b of BARROWS) {
		const [out, side] = [(x - b.x) * b.dx + (z - b.z) * b.dz, Math.abs((x - b.x) * b.dz - (z - b.z) * b.dx)];
		near = Math.min(near, inside(Math.max(out, -out - 12), side - 8) - 1.5);
	}
	for (const { block: b } of HAMLET) {
		const [c, n] = [Math.cos(b.yaw), Math.sin(b.yaw)];
		const [u, v] = [(x - b.x) * c - (z - b.z) * n, (x - b.x) * n + (z - b.z) * c];
		near = Math.min(near, inside(Math.abs(u) - b.w / 2, Math.abs(v) - b.d / 2) - 1.5);
	}
	// Lamps, outcrops, the altar and walls, as near as 1.5 m.
	const at = { x, z };
	built(at, 1.5);
	const pushed = Math.hypot(at.x - x, at.z - z);
	return pushed > 1e-6 ? Math.min(near, -pushed) : near;
}

/** What a way is found by, kept from one search to the next: the trees no more than `NEAR` from anywhere in each square `SQUARE` wide, and of the middle of each cell how much room there is and how steep it is. A gate that opens is no matter, as one keeps off the barrow it is in. */
const [SQUARE, NEAR, SIDE] = [8, 1, 32];
const NONE: readonly { x: number; z: number; size: number }[] = [];
const field = { trees: NONE, houses: -1, by: new Map<number, { x: number; z: number; size: number }[]>(), room: new Map<number, Float32Array>(), close: new Map<number, Float32Array>(), steep: new Map<number, Float32Array>() };
const key = (i: number, j: number) => (j + 50000) * 100000 + i;
/** Gives up what is known of the ground, as on a page just opened. */
export function unknown(): void {
	field.trees = NONE;
	field.steep.clear();
}
/** Begins the field again if the trees or the houses are other than they were. */
function fresh(): void {
	const [trees, houses] = [woods(), known()];
	if (houses !== field.houses || trees !== field.trees) for (const all of [field.room, field.close]) all.clear();
	field.houses = houses;
	if (trees === field.trees) return;
	field.trees = trees;
	field.by.clear();
	for (const t of trees) {
		const out = 1.5 * t.size + NEAR;
		for (let j = Math.floor((t.z - out) / SQUARE); j <= Math.floor((t.z + out) / SQUARE); j++)
			for (let i = Math.floor((t.x - out) / SQUARE); i <= Math.floor((t.x + out) / SQUARE); i++) {
				const k = key(i, j);
				field.by.get(k)?.push(t) ?? field.by.set(k, [t]);
			}
	}
}
const about = (x: number, z: number) => field.by.get(key(Math.floor(x / SQUARE), Math.floor(z / SQUARE))) ?? NONE;
/** How many cells had to be looked at since a search last stopped. */
let asked = 0;
/** What `of` says of the middle of a cell, worked out the first time it is asked. */
function held(all: Map<number, Float32Array>, i: number, j: number, of: (x: number, z: number) => number, wide = CELL): number {
	const [p, q] = [Math.floor(i / SIDE), Math.floor(j / SIDE)];
	let part = all.get(key(p, q));
	if (!part) all.set(key(p, q), (part = new Float32Array(SIDE * SIDE).fill(NaN)));
	const k = (j - q * SIDE) * SIDE + i - p * SIDE;
	if (Number.isNaN(part[k])) asked++;
	return Number.isNaN(part[k]) ? (part[k] = of((i + 0.5) * wide, (j + 0.5) * wide)) : part[k];
}
/** How far off a village is one of the player's, in metres. */
const HERE = 120;
/** Finds out how much room there is about the houses, from their walls outward and those nearest `at` first, and again whenever the ground is other than it was. */
export function* learns(at: { x: number; z: number }): Search<void> {
	const far = MARGIN / CELL;
	const here = (b: { x: number; z: number }) => Math.hypot(b.x - at.x, b.z - at.z) < HERE;
	for (;;) {
		fresh();
		const { trees, houses } = field;
		const same = () => trees === woods() && trees === field.trees && houses === known() && houses === field.houses;
		const all = HAMLET.map(({ block }) => block);
		let n = (asked = 0);
		ground: for (const some of [all.filter(here), all.filter((b) => !here(b))])
			for (let r = 0; r <= far; r++)
				for (const b of some)
					for (let j = -r; j <= r; j++)
						for (let i = -r; i <= r; i += Math.abs(j) === r ? 1 : 2 * r) {
							held(field.room, Math.floor(b.x / CELL) + i, Math.floor(b.z / CELL) + j, (x, z) => apart(x, z, about(x, z)));
							if (++n + asked * ASKS < GOES) continue;
							n = asked = 0;
							yield;
							if (!same()) break ground;
						}
		do yield;
		while (same());
	}
}
/** Pushes `at` out of every house, `r` clear of it: a horse does not go in at the door. */
export function unhoused(at: { x: number; z: number }, r: number): void {
	for (const { block: b } of HAMLET) {
		const [c, n] = [Math.cos(b.yaw), Math.sin(b.yaw)];
		let [u, v] = [(at.x - b.x) * c - (at.z - b.z) * n, (at.x - b.x) * n + (at.z - b.z) * c];
		const [pu, pv] = [b.w / 2 + r - Math.abs(u), b.d / 2 + r - Math.abs(v)];
		if (pu <= 0 || pv <= 0) continue;
		if (pu < pv) u += Math.sign(u || 1) * pu;
		else v += Math.sign(v || 1) * pv;
		[at.x, at.z] = [b.x + u * c + v * n, b.z - u * n + v * c];
	}
}

/** How far off a village's green the herd keeps, in metres. */
const COMMON = 32;
/** Where the herd keeps: the most open, level meadow within a walk of the altar. */
export const home = (() => {
	let best = { x: ALTAR.x, z: ALTAR.z, score: -Infinity };
	for (let x = -EDGE; x <= EDGE; x += 4)
		for (let z = -EDGE; z <= EDGE; z += 4) {
			const far = Math.hypot(x - ALTAR.x, z - ALTAR.z);
			if (far < 22 || far > 50 || GREENS.some((g) => Math.hypot(x - g.x, z - g.z) < COMMON)) continue;
			const score = Math.min(room(x, z), 14) - steep(x, z) * 30;
			if (score > best.score) best = { x, z, score };
		}
	return { x: best.x, z: best.z };
})();

/** How far from its place at the rail a horse can be left and still be tied there, in metres. */
export const HITCH = 4;
/** Below how happy it will not gallop. */
export const SULKS = 0.3;
/** How long a horse at the rail takes to heal from nothing, and one left anywhere else, and how long it takes there to go from unhappy to happy, in seconds. */
const MENDS = { rail: 60, loose: 600 };
const CHEERS = 90;
/** How long it takes to go from happy to unhappy left away from the rail, and galloping, in seconds, and how much of its happiness a wound as bad as its whole health takes. */
const PINES = 900;
const TIRES = 300;
const FRIGHTS = 0.5;

/** How it seems to its rider: how happy, and whether it is hurt. */
export function mood(h: Horse): { feels: 'happy' | 'content' | 'uneasy' | 'unhappy'; hurt: boolean } {
	const c = h.content ?? 1;
	return { feels: c >= 0.8 ? 'happy' : c >= 0.5 ? 'content' : c >= SULKS ? 'uneasy' : 'unhappy', hurt: h.health < HEALTH * 0.6 };
}

/** Whether it was left at its place at the rail, where it is tied. */
export const tied = (h: Horse): boolean => !!h.stall && !!h.post && Math.hypot(h.post.x - h.stall.x, h.post.z - h.stall.z) < 0.01;

/** Where a horse left at `at` is to stand: at its rail when it is near it, or where it is. */
export const leave = (h: Horse, at: { x: number; z: number }, near = HITCH): { x: number; z: number } =>
	h.stall && Math.hypot(at.x - h.stall.x, at.z - h.stall.z) < near ? h.stall : { x: at.x, z: at.z };

/** How a party's horse fares for `dt`: tied at the rail it heals and is happier, left elsewhere it heals slowly and pines, and a gallop tires it of its rider. */
export function fare(h: Horse, dt: number, ridden: Gait | null): void {
	if (h.content === undefined || h.down !== undefined) return;
	const rests = !ridden && tied(h);
	h.health = Math.min(HEALTH, h.health + (dt * HEALTH) / (rests ? MENDS.rail : MENDS.loose));
	const change = rests ? 1 / CHEERS : ridden === 'Gallop' ? -1 / TIRES : ridden ? 0 : -1 / PINES;
	h.content = Math.max(0, Math.min(1, h.content + dt * change));
}

/** How many saddled horses stand by the altar, one for the player and each of their two allies, and how far apart, in metres. */
export const STABLE = 3;
const APART = 2.6;

/** Where the saddled horses stand: open ground a few steps from the altar, room for all of them. */
export const post = (() => {
	let best = { x: ALTAR.x, z: ALTAR.z, score: -Infinity };
	for (let x = ALTAR.x - 14; x <= ALTAR.x + 14; x += 1)
		for (let z = ALTAR.z - 14; z <= ALTAR.z + 14; z += 1) {
			const far = Math.hypot(x - ALTAR.x, z - ALTAR.z);
			if (far < 5 || far > 12) continue;
			const [ax, az] = [(z - ALTAR.z) / far, -(x - ALTAR.x) / far];
			const open = Math.min(...[-1, 0, 1].map((k) => room(x + ax * k * APART, z + az * k * APART)));
			const score = Math.min(open, 4) - steep(x, z) * 30 - far * 0.1;
			if (score > best.score) best = { x, z, score };
		}
	return { x: best.x, z: best.z };
})();

/** Whether it can go straight from one place to another without walking into anything, nor over ground steeper than `steepest`. */
export function clear(a: { x: number; z: number }, b: { x: number; z: number }, steepest = Infinity): boolean {
	const long = Math.hypot(b.x - a.x, b.z - a.z);
	if (!Number.isFinite(long)) return false;
	fresh();
	const steps = Math.ceil(long / LOOKS);
	for (let i = 1; i <= steps; i++) {
		const [x, z] = [a.x + ((b.x - a.x) * i) / steps, a.z + ((b.z - a.z) * i) / steps];
		if (apart(x, z, about(x, z)) < GIRTH / 2 || (steepest < Infinity && steep(x, z) > steepest)) return false;
	}
	return true;
}

/** The cheapest first: a binary heap of places by cost. */
class Heap {
	private readonly keys: number[] = [];
	private readonly items: number[] = [];
	get size(): number {
		return this.items.length;
	}
	push(key: number, item: number): void {
		const { keys, items } = this;
		let i = items.length;
		keys.push(key);
		items.push(item);
		while (i > 0) {
			const up = (i - 1) >> 1;
			if (keys[up] <= key) break;
			[keys[i], items[i]] = [keys[up], items[up]];
			i = up;
		}
		[keys[i], items[i]] = [key, item];
	}
	pop(): number {
		const { keys, items } = this;
		const top = items[0];
		const [key, item] = [keys.pop()!, items.pop()!];
		if (!items.length) return top;
		let i = 0;
		for (;;) {
			let c = 2 * i + 1;
			if (c >= items.length) break;
			if (c + 1 < items.length && keys[c + 1] < keys[c]) c++;
			if (keys[c] >= key) break;
			[keys[i], items[i]] = [keys[c], items[c]];
			i = c;
		}
		[keys[i], items[i]] = [key, item];
		return top;
	}
}

/** A way from `from` to `to` round what stands between, as places a cell apart, or null when there is none near: A* on a grid about them both. */
export const path = (from: { x: number; z: number }, to: { x: number; z: number }, steepest = Infinity): { x: number; z: number }[] | null => whole(seekPath(from, to, steepest));
/** The same, a step at a time, and no part of it straight between two places that `bars` says something is between. */
export function* seekPath(from: { x: number; z: number }, to: { x: number; z: number }, steepest = Infinity, bars?: typeof walls): Search<{ x: number; z: number }[] | null> {
	const [i0, j0] = [Math.floor((Math.min(from.x, to.x) - MARGIN) / CELL), Math.floor((Math.min(from.z, to.z) - MARGIN) / CELL)];
	const [x0, z0] = [i0 * CELL, j0 * CELL];
	const [w, d] = [Math.ceil((Math.max(from.x, to.x) + MARGIN - x0) / CELL), Math.ceil((Math.max(from.z, to.z) + MARGIN - z0) / CELL)];
	const cells = (a: number, b: number) => Math.ceil((Math.abs(a - b) + MARGIN * 2) / CELL);
	if (cells(from.x, to.x) * cells(from.z, to.z) > CELLS) return null;
	fresh();
	const cell = (p: { x: number; z: number }) => Math.floor((p.z - z0) / CELL) * w + Math.floor((p.x - x0) / CELL);
	const mid = (i: number) => ({ x: x0 + ((i % w) + 0.5) * CELL, z: z0 + (Math.floor(i / w) + 0.5) * CELL });
	const [start, home] = [cell(from), cell(to)];
	// One in the same cell with something between is a place of its own, next to all about that cell.
	const goal = start === home && bars?.(from, to) ? w * d : home;
	const own = (i: number) => (i === goal ? home : i);
	// Begun too near something, it may go anywhere with as much room as where it is.
	const room = Math.min(GIRTH / 2, apart(from.x, from.z, about(from.x, from.z)) - 0.01);
	const slope = Math.max(steepest, steepest < Infinity ? steep(from.x, from.z) : 0);
	const free = (i: number) => {
		const [p, q] = [i0 + (i % w), j0 + Math.floor(i / w)];
		return held(field.room, p, q, (x, z) => apart(x, z, about(x, z))) >= room && (slope === Infinity || held(field.steep, p, q, steep) <= slope);
	};
	const seen = new Int8Array(w * d + 1).fill(-1);
	const open = (i: number) => (seen[i] < 0 ? (seen[i] = +(i === start || i === goal || free(i))) : seen[i]);
	/** Goes on to each cell that can be stepped to from `i`. */
	const steps = (i: number, to: (n: number, long: number) => void) => {
		const [x, z] = [own(i) % w, Math.floor(own(i) / w)];
		for (let dz = -1; dz <= 1; dz++)
			for (let dx = -1; dx <= 1; dx++) {
				const [nx, nz] = [x + dx, z + dz];
				if ((!dx && !dz) || nx < 0 || nz < 0 || nx >= w || nz >= d) continue;
				const n = nz * w + nx;
				// Not through the corner between two that are shut.
				if (!open(n) || (dx && dz && (!open(z * w + nx) || !open(nz * w + x)))) continue;
				const long = dx && dz ? CELL * Math.SQRT2 : CELL;
				to(n, long);
				if (n === home && goal !== home) to(goal, long);
			}
	};
	const spot = (i: number) => (i === start ? from : i === goal ? to : mid(i));
	const roomy = (i: number) => i !== start && i !== goal && held(field.room, i0 + (i % w), j0 + Math.floor(i / w), (x, z) => apart(x, z, about(x, z))) >= GIRTH / 2;
	/** Whether something is between two cells: never where both have room, as `apart` keeps 1.5 m off all that is built. */
	const barred = (i: number, n: number) => !!bars && !(roomy(i) && roomy(n)) && (asked++, bars(spot(i), spot(n)));
	let n = 0;
	asked = 0;
	const tires = () => {
		if (++n + asked * ASKS < GOES) return false;
		n = asked = 0;
		return true;
	};
	const pocket = new Set([goal]);
	for (const i of pocket) {
		if (pocket.size > POCKET || pocket.has(start)) break;
		steps(i, (n) => void (pocket.has(n) || barred(i, n) || pocket.add(n)));
		if (tires()) yield;
	}
	if (pocket.size <= POCKET && !pocket.has(start)) return null;
	const cost = new Float32Array(w * d + 1).fill(Infinity);
	const back = new Int32Array(w * d + 1).fill(-1);
	const left = (i: number) => {
		const at = mid(own(i));
		const [x, z] = [at.x - to.x, at.z - to.z];
		return Math.sqrt(x * x + z * z);
	};
	const done = new Uint8Array(w * d + 1);
	const heap = new Heap();
	heap.push(left(start), start);
	cost[start] = 0;
	while (heap.size) {
		const i = heap.pop();
		if (i === goal) {
			const way = [to];
			for (let k = back[i]; k >= 0 && k !== start; k = back[k]) way.unshift(mid(k));
			return way;
		}
		if (done[i]) continue;
		done[i] = 1;
		if (tires()) yield;
		steps(i, (n, long) => {
			const c = cost[i] + long;
			if (c >= cost[n] || barred(i, n)) return;
			[cost[n], back[n]] = [c, i];
			heap.push(c + left(n), n);
		});
	}
	return null;
}

/** How near to someone is as good as at them for whoever only has to reach them, and how far apart the places about them are looked at, in metres. */
const REACH = 1.5;
const TRIES = 0.25;
/** How many cells were gone on from by the searches below since one of them last stopped. */
let steps = 0;
/** Whether what was looked at since then is enough for one step. */
function tires(): boolean {
	if (++steps + asked * ASKS < GOES) return false;
	steps = asked = 0;
	return true;
}
/** Whether there is room to stand at a place. */
function roomy(x: number, z: number): boolean {
	asked++;
	return apart(x, z, about(x, z)) >= GIRTH / 2;
}
/** `clear`, a step at a time. */
function* seekClear(a: { x: number; z: number }, b: { x: number; z: number }): Search<boolean> {
	const looks = Math.ceil(Math.hypot(b.x - a.x, b.z - a.z) / LOOKS);
	for (let i = 1; i <= looks; i++) {
		if (!roomy(a.x + ((b.x - a.x) * i) / looks, a.z + ((b.z - a.z) * i) / looks)) return false;
		if (tires()) yield;
	}
	return true;
}
/** The places there is room to stand within reach of `at` with no wall between, the nearest on each side, nearest first. */
function* beside(at: { x: number; z: number }): Search<{ x: number; z: number }[]> {
	const sides = new Map<number, { x: number; z: number }>();
	for (let r = 0; r <= REACH; r += TRIES)
		for (let k = 0; k < (r ? 16 : 1); k++) {
			if (sides.has(k >> 2)) continue;
			const p = { x: at.x + Math.sin((k * Math.PI) / 8) * r, z: at.z + Math.cos((k * Math.PI) / 8) * r };
			if (roomy(p.x, p.z)) {
				if (!r) return [p];
				if (!walls(p, at)) sides.set(k >> 2, p);
			}
			if (tires()) yield;
		}
	return [...sides.values()];
}
/** Whether a cell of the grid is one of more than `POCKET` that hang together; those that are not are put in `shut`. */
function* wide(i: number, j: number, shut: Set<number>): Search<boolean> {
	const open = (i: number, j: number) => held(field.room, i, j, (x, z) => apart(x, z, about(x, z))) >= GIRTH / 2;
	if (shut.has(key(i, j)) || !open(i, j)) return false;
	const all = new Map([[key(i, j), [i, j]]]);
	for (const [a, b] of all.values()) {
		if (all.size > POCKET) return true;
		for (const [x, z] of [[a + 1, b], [a - 1, b], [a, b + 1], [a, b - 1]]) if (!all.has(key(x, z)) && open(x, z)) all.set(key(x, z), [x, z]);
		if (tires()) yield;
	}
	for (const k of all.keys()) shut.add(k);
	return false;
}
/** The way from `at` out to the middle of a cell of the grid that is not shut in, or null if there is none. */
function* out(at: { x: number; z: number }): Search<{ x: number; z: number }[] | null> {
	fresh();
	const [i0, j0] = [Math.floor(at.x / CLOSE), Math.floor(at.z / CLOSE)];
	const open = (i: number, j: number) => (i === i0 && j === j0) || held(field.close, i, j, (x, z) => apart(x, z, about(x, z)), CLOSE) >= GIRTH / 2;
	const all = [{ i: i0, j: j0, back: -1 }];
	const seen = new Set([key(i0, j0)]);
	const shut = new Set<number>();
	const mid = (i: number, j: number, long: number) => ({ x: (i + 0.5) * long, z: (j + 0.5) * long });
	for (let n = 0; n < all.length && n < OUTS; n++) {
		const { i, j } = all[n];
		const p = mid(i, j, CLOSE);
		const [a, b] = [Math.floor(p.x / CELL), Math.floor(p.z / CELL)];
		const to = mid(a, b, CELL);
		if (Math.hypot(to.x - p.x, to.z - p.z) < CLOSE && (yield* wide(a, b, shut))) {
			const way = [to];
			for (let k = n; k > 0; k = all[k].back) way.unshift(mid(all[k].i, all[k].j, CLOSE));
			// Only where it turns, or whoever goes along it has too many to look at.
			const turns: typeof way = [];
			for (const [k, p] of way.entries()) if (k === way.length - 1 || !(yield* seekClear(turns.at(-1) ?? at, way[k + 1]))) turns.push(p);
			return turns;
		}
		for (let dj = -1; dj <= 1; dj++)
			for (let di = -1; di <= 1; di++) {
				const [x, z] = [i + di, j + dj];
				if (seen.has(key(x, z)) || !open(x, z) || (di && dj && (!open(x, j) || !open(i, z)))) continue;
				seen.add(key(x, z));
				all.push({ i: x, j: z, back: n });
			}
		if (tires()) yield;
	}
	return null;
}
/** A way to `to` that leads through no wall, or where the grid shuts one of the two in, to within reach of it. */
export function* seekReach(from: { x: number; z: number }, to: { x: number; z: number }): Search<{ x: number; z: number }[] | null> {
	const way = yield* seekPath(from, to, Infinity, walls);
	if (way) return way;
	yield;
	const goes = yield* out(from);
	if (!goes) return null;
	for (const near of yield* beside(to)) {
		const comes = yield* out(near);
		const way = comes && (yield* seekPath(goes.at(-1)!, comes.at(-1)!, Infinity, walls));
		if (way) return [...goes, ...way, ...comes.slice(0, -1).reverse(), near];
	}
	return null;
}

/** Of a way, the furthest place that can be gone to straight from `at`. */
export function ahead(at: { x: number; z: number }, way: readonly { x: number; z: number }[], steepest = Infinity): { x: number; z: number } {
	for (let i = way.length - 1; i > 0; i--) if (clear(at, way[i], steepest)) return way[i];
	return way[0];
}

/** Where one goes to graze next: somewhere open near the middle of the herd, and straight on from `from` when that is given. */
function pasture(middle: { x: number; z: number }, random: () => number, roams = ROAMS, from?: { x: number; z: number }): { x: number; z: number } | null {
	for (let i = 0; i < 16; i++) {
		const [a, r] = [random() * Math.PI * 2, Math.sqrt(random()) * roams];
		const at = { x: middle.x + Math.cos(a) * r, z: middle.z + Math.sin(a) * r };
		if (room(at.x, at.z) > 1 && steep(at.x, at.z) < 0.35 && (!from || clear(from, at, STEEPEST))) return at;
	}
	return from ? null : middle;
}

/** Where it runs from something along `off`: as near that way as it can run straight, or else the way it can run furthest. */
function bolt(h: Horse, off: number): { x: number; z: number } {
	for (const turn of BOLTS) {
		const to = { x: h.x + Math.sin(off + turn) * SAFE, z: h.z + Math.cos(off + turn) * SAFE };
		if (clear(h, to, STEEPEST)) return to;
	}
	let best = { x: h.x + Math.sin(off) * SAFE, z: h.z + Math.cos(off) * SAFE, far: 0 };
	for (const turn of BOLTS)
		for (let far = SAFE / 2; far > best.far; far -= SAFE / 8) {
			const to = { x: h.x + Math.sin(off + turn) * far, z: h.z + Math.cos(off + turn) * far };
			if (clear(h, to, STEEPEST)) best = { ...to, far };
		}
	return { x: best.x, z: best.z };
}


/** One of the party's horses as it is kept in a save. */
export const kept = (h: Horse): Kept => ({ own: h.own!, at: { x: h.x, z: h.z }, yaw: h.yaw, post: { ...(h.post ?? { x: h.x, z: h.z }) }, health: h.health, content: h.content ?? CONTENT });

/** The party's `own`th horse as a save kept it: where it was left, as it was; one that had died lies there still. */
export function again(random: () => number, k: Kept): Horse {
	const h = saddled(random, k.own);
	const at = placed(k) ? k.at : { x: h.x, z: h.z };
	Object.assign(h, { x: at.x, z: at.z, yaw: heading(k.yaw), post: placed({ at: k.post }) ? { ...k.post } : { ...at }, health: k.health, content: k.content });
	if (!k.health) [h.down, h.gait] = [LONG_DEAD, 'Idle'];
	return h;
}

/** The party's `own`th horse, saddled, at a post of its own beside the others, across the way to the altar. */
/** Each colour a horse comes in: its coat and its mane, in the picture's own values. The template's is the first. */
export const COATS: { coat: [number, number, number]; mane: [number, number, number] }[] = [
	{ coat: [97, 63, 37], mane: [82, 46, 24] },
	{ coat: [78, 42, 22], mane: [32, 24, 19] },
	{ coat: [34, 29, 27], mane: [26, 23, 22] },
	{ coat: [138, 135, 130], mane: [58, 56, 54] },
	{ coat: [168, 128, 70], mane: [205, 190, 158] },
];
/** The mane's flat colour in the baked picture, and how near a texel must be to it to be mane. */
const MANE: [number, number, number] = [93, 69, 53];
const MANE_NEAR = 6;
/** The coat's mean brightness in the baked picture. */
const COAT_LIGHT = 70;

/** Recolours the baked picture's RGBA texels to `coat`: its painted mane to the coat, which the mane's own cards lie over, its coat by its own light and shade, and its white markings left white. */
export function recolour(texels: Uint8ClampedArray, coat: number): void {
	const { coat: c } = COATS[coat];
	for (let i = 0; i < texels.length; i += 4) {
		const [r, g, b] = [texels[i], texels[i + 1], texels[i + 2]];
		if (Math.abs(r - MANE[0]) + Math.abs(g - MANE[1]) + Math.abs(b - MANE[2]) <= MANE_NEAR) {
			[texels[i], texels[i + 1], texels[i + 2]] = COATS[coat].mane;
			continue;
		}
		const [high, low] = [Math.max(r, g, b), Math.min(r, g, b)];
		const light = 0.3 * r + 0.59 * g + 0.11 * b;
		// White and grey (the blaze, the socks) keep their own colour; the dark of the hooves too.
		if (high - low < 24 || high < 18) continue;
		const k = light / COAT_LIGHT;
		[texels[i], texels[i + 1], texels[i + 2]] = [c[0] * k, c[1] * k, c[2] * k];
	}
}

/** How dark a strand of hair is at its root, and how light at its tip, against its colour. */
const ROOT = 0.45;
const TIP = 1.55;
/** How much lighter or darker one strand is than the next, how dark the hair is that lies behind the rest, and how far the palest strands go toward the coat. */
const STRANDS = 0.5;
const BEHIND = 0.55;
const PALE = 0.3;
/** Where down the strands the light catches them, root 0 to tip 1, how wide the band is, and how much brighter. */
const SHEEN = { at: 0.3, wide: 0.12, much: 0.7 };

/** Colours the hair's sheet for `coat`: red is root to tip, green which strand, blue how far in front; its alpha is kept. */
export function dyed(texels: Uint8ClampedArray, coat: number): void {
	const { mane, coat: hide } = COATS[coat];
	for (let i = 0; i < texels.length; i += 4) {
		const [tip, strand, front] = [texels[i] / 255, texels[i + 1] / 255, texels[i + 2] / 255];
		const shines = 1 + SHEEN.much * front * Math.exp(-(((tip - SHEEN.at) / SHEEN.wide) ** 2));
		const k = (ROOT + (TIP - ROOT) * tip) * (1 + STRANDS * (strand - 0.5)) * (BEHIND + (1 - BEHIND) * front) * shines;
		const pale = PALE * Math.max(0, 2 * strand - 1);
		for (let c = 0; c < 3; c++) texels[i + c] = (mane[c] + (hide[c] - mane[c]) * pale) * k;
	}
}

export function saddled(random: () => number, own = 0): Horse {
	const [dx, dz] = [post.x - ALTAR.x, post.z - ALTAR.z];
	const far = Math.hypot(dx, dz) || 1;
	const side = (own % 2 ? 1 : -1) * Math.ceil(own / 2) * APART;
	const at = { x: post.x - (dz / far) * side, z: post.z + (dx / far) * side };
	return { ...at, post: at, stall: at, content: CONTENT, own, coat: [1, 3, 0, 4, 2][own % 5], yaw: random() * Math.PI * 2, gait: 'Idle', to: null, until: 4, clock: 0, tame: true, health: HEALTH };
}

/** Puts another horse in the place of one that is dead or lost, at `at`, with the same marks. */
export function renew(h: Horse, at: { x: number; z: number }): void {
	Object.assign(h, { x: at.x, z: at.z, post: { ...at }, sent: { ...at }, health: HEALTH, content: CONTENT, down: undefined, flees: undefined, nearest: undefined, until: h.clock + 4 });
}

/** The horse of someone of the village, saddled, left at `at`. */
export const belonging = (keeper: string, at: { x: number; z: number }, coat: number): Horse => ({ ...at, post: { ...at }, keeper, coat, yaw: 0, gait: 'Idle', to: null, until: 4, clock: 0, tame: true, health: HEALTH });

export function foal(i: number, random: () => number): Horse {
	const at = pasture(home, random)!;
	return { ...at, coat: i % COATS.length, yaw: random() * Math.PI * 2, gait: i % 2 ? 'Eat' : 'Idle', to: null, until: 2 + random() * 10, clock: 0, health: HEALTH };
}

/** The player as a horse sees them: where they are and how fast they go. */
export interface Threat {
	x: number;
	z: number;
	speed: number;
}

/** One step of a horse's day: it bolts from a player who comes at it, and otherwise grazes, looks up and wanders. */
export function graze(h: Horse, dt: number, middle: { x: number; z: number }, threat: Threat, random: () => number): void {
	h.clock += dt;
	if (h.down !== undefined) {
		h.down += dt;
		return;
	}
	const away = Math.hypot(h.x - threat.x, h.z - threat.z);
	const startled = !h.tame && (away < SHY || (away < STARTLES && threat.speed > 2));
	if (startled && h.gait !== 'Gallop') {
		h.gait = 'Gallop';
		h.to = bolt(h, Math.atan2(h.x - threat.x, h.z - threat.z) + (random() - 0.5) * 0.8);
	}
	if (h.gait === 'Gallop' && away > SAFE * 0.7 && !startled && !h.flees) {
		h.gait = 'Trot';
		h.to = pasture(middle, random, ROAMS, h);
	}
	if (h.to) {
		const [dx, dz] = [h.to.x - h.x, h.to.z - h.z];
		const left = Math.hypot(dx, dz);
		if (!h.nearest || left < h.nearest.left - 0.25) h.nearest = { left, at: h.clock };
		if (left < 0.6 || (h.gait === 'Gallop' && room(h.to.x, h.to.z) < -2 && left < 4) || h.clock - h.nearest.at > BALKS) {
			[h.to, h.flees, h.nearest] = [null, false, undefined];
			[h.gait, h.until] = random() < 0.65 ? ['Eat', h.clock + 8 + random() * 14] : ['Idle', h.clock + 3 + random() * 6];
		} else {
			const want = Math.atan2(dx, dz);
			const turn = Math.atan2(Math.sin(want - h.yaw), Math.cos(want - h.yaw));
			h.yaw += Math.max(-TURNS * dt, Math.min(TURNS * dt, turn));
			// It slows to turn, and does not walk sideways.
			h.speed = Math.min(PACE[h.gait], fastest(h, h.yaw, PACE[h.gait]));
			tread(h, h.yaw, h.speed * dt * Math.max(0.2, Math.cos(turn)));
		}
	} else if (h.clock > h.until) {
		h.to = h.tame ? pasture(h.post ?? post, random, tied(h) ? TIED : TETHER, h) : pasture(middle, random, ROAMS, h);
		if (h.to) h.gait = Math.hypot(h.to.x - h.x, h.to.z - h.z) > 7 ? 'Trot' : 'Walk';
		else h.until = h.clock + 2;
	}
	// The wild herd keeps to the valley; the party's horses stand where they were left, however far out.
	if (h.tame) return;
	const edge = EDGE - 4;
	[h.x, h.z] = [Math.max(-edge, Math.min(edge, h.x)), Math.max(-edge, Math.min(edge, h.z))];
}
