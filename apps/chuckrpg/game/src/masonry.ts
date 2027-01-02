import type { Lifted } from './lift';
import { Vector3, type BufferGeometry } from 'three';
import { BLOCK, CELL, type Cells } from './dungeon';
import { Builder, GRAND, HIGH, Tile } from './room';
import { APART, rise, steps, type Stair } from './stairs';

/** How far the walls beside steps go on down past their edges, in metres. */
const UNDER = 0.22;

/** Corners stand at whole numbers of these, two to a cell. A tile covers two cells, `SPAN`. */
const SPAN = CELL * 2;
const STEP = CELL / 2;
/** How many times a wall's corner is broken off differently on its way up. */
const BREAKS = 6;
/** The way to what is on each side of a cell, and along the wall there, seen from inside, from left to right. */
const SIDES = [[0, -1], [1, 0], [0, 1], [-1, 0]].map(([x, z]) => ({ d: new Vector3(x, 0, z), u: new Vector3(-z, 0, x) }));

const UP = new Vector3(0, 1, 0);
const DOWN = new Vector3(0, -1, 0);
const v = (x: number, y: number, z: number) => new Vector3(x, y, z);

/** A share from 0 to 1 that belongs to a place, so that whatever meets there agrees on it. */
export function chance(x: number, z: number, salt: number): number {
	let h = Math.imul(Math.round(x), 0x9e3779b1) ^ Math.imul(Math.round(z), 0x85ebca6b) ^ Math.imul(salt + 1, 0xc2b2ae35);
	h = Math.imul(h ^ (h >>> 15), 0x2c1b3c6d);
	h = Math.imul(h ^ (h >>> 12), 0x297a2d39);
	return ((h ^ (h >>> 15)) >>> 0) / 2 ** 32;
}
/** Cells from a place in one level to the same in the next, where stairs must look as they do here. */
const LAP = APART * BLOCK;
/** The remainder, above 0 to the west of where a level begins too. */
const lap = (n: number, of: number) => ((n % of) + of) % of;
const at = (p: Vector3, salt: number) => chance(lap(Math.round(p.x / STEP), LAP * 2), p.z / STEP, salt);

/** How much is broken off a corner at one of its heights, how far the rounding over a wall reaches, and the dirt at its foot, in metres. */
const broken = (p: Vector3, k: number) => 0.015 + 0.125 * at(p, k) ** 1.5;
/** The furthest that rounding comes out from a wall. */
export const COVE = 0.42;
const cove = (p: Vector3) => 0.2 + 0.22 * at(p, 20);
const skirt = (p: Vector3) => 0.05 + 0.07 * at(p, 21);

/**
 * Which half of its tile a cell's wall shows, the left or the right, 0 or 1. They take turns along a wall, so that its stones go on from
 * cell to cell, and where they start is up to the wall. `from` is its left end, `u` the way along it and `d` into the rock.
 */
export function half(from: Vector3, u: Vector3, d: Vector3): number {
	const cells = (way: Vector3) => Math.round(from.dot(way) / CELL);
	return (cells(u) & 1) ^ (chance(lap(cells(d), LAP), d.x * 2 + d.z, 23) < 0.5 ? 1 : 0);
}

/** What a wall does at its end: meets another, goes on, or turns away out of sight. */
type End = 'in' | 'straight' | 'out';

/**
 * The floor, ceiling and walls of a square of cells, `n` to a side from its low corner, as if built long ago. A cell that is
 * `filled` is open, but something as flush as a wall stands in it, so nothing round it may give it away. Nothing is strewn where
 * a cell is `taken`, and `bones` and `ferns` are told where some are. A cell as `high` as a great hall has its walls go on up over those beside it.
 * Where it is `wild` only the stairs are built, and they open on rock. `fails` says how far gone the walls of a cell are, 0 to 1.
 */
export function masonry(...of: Parameters<typeof courses>): BufferGeometry {
	const work = courses(...of);
	for (;;) {
		const { done, value } = work.next();
		if (done) return value;
	}
}

/** The same, a row of cells at a time. */
export function* courses(open: Cells, filled: Cells, taken: Cells, x0: number, z0: number, n: number, b = new Builder(), high: (x: number, z: number) => number = () => HIGH, bones: Litter = () => {}, ferns: Litter = () => {}, stair: (x: number, z: number) => Stair | null = () => null, wild = false, fails: (x: number, z: number) => number = () => 0, lift: (x: number, z: number) => Lifted = () => null): Generator<void, BufferGeometry> {
	const shut: Cells = (x, z) => !open(x, z) || filled(x, z);
	const whole = b;
	for (let z = z0; z < z0 + n; z++, yield)
		for (let x = x0; x < x0 + n; x++) {
			if (!open(x, z)) continue;
			const down = stair(x, z);
			// A shaft has walls of its own, that move.
			if (lift(x, z) === 'shaft' || (wild && !down && !lift(x, z))) continue;
			// Over stairs all is built as if it were level, and then leant.
			const b = down ? new Builder() : whole;
			const [lx, lz, hx, hz] = [x * CELL, z * CELL, (x + 1) * CELL, (z + 1) * CELL];
			if (down) steps(whole, down, x, z);
			else b.face([v(lx, 0, hz), v(hx, 0, hz), v(hx, 0, lz), v(lx, 0, lz)], UP, ...lying(x, z, 0), Tile.stone);
			const top = high(x, z);
			roof(b, vaulted({ open, high, stair, lift }, top, wild), x, z, top);
			const plain = filled(x, z);
			for (const { d, u } of SIDES) {
				if (top > HIGH && high(x + d.x, z + d.z) < top) upper(b, v((x + 0.5) * CELL, 0, (z + 0.5) * CELL).addScaledVector(d, CELL / 2).addScaledVector(u, -CELL / 2), u, d, [-1, 1].map((way) => (high(x + u.x * way, z + u.z * way) < top ? 'in' : 'straight')) as [End, End]);
				if (open(x + d.x, z + d.z)) {
					if (plain || !filled(x + d.x, z + d.z)) continue;
				}
				const end = (way: number): End => {
					if (plain) return 'straight';
					const [cx, cz] = [x + u.x * way, z + u.z * way];
					if (wild && !shut(cx, cz) && !stair(cx, cz) && !lift(cx, cz)) return 'straight';
					return shut(cx, cz) ? 'in' : shut(cx + d.x, cz + d.z) ? 'straight' : 'out';
				};
				const ends: [End, End] = [end(-1), end(1)];
				const from = v((x + 0.5) * CELL, 0, (z + 0.5) * CELL).addScaledVector(d, CELL / 2).addScaledVector(u, -CELL / 2);
				if (!open(x + d.x, z + d.z) && !(d.z > 0 && lift(x, z) === 'window')) {
					const gone = plain || down ? 0 : fails(x, z);
					const hole = gone >= 1 && !filled(x + d.x, z + d.z);
					wall(b, from, u, d, ends, gone, hole);
					if (hole) breach(b, from, u, d);
				}
				if (plain) continue;
				if (top === HIGH) ledge(b, from, u, d, ends, HIGH, -1, cove, Tile.brick);
				if (!down) ledge(b, from, u, d, ends, 0, 1, skirt, Tile.stone);
			}
			if (down) whole.lean(b, (x, z) => rise(down, x, z), UNDER);
			// Whoever keeps the lifts sweeps before them.
			if (plain || down || lift(x, z)) continue;
			rubble(b, shut, x, z);
			if (!taken(x, z)) strew(shut, x, z, bones, ferns);
		}
	return whole.build();
}

/** How a tile lies flat over a cell, in step with the cells round it. */
const lying = (x: number, z: number, y: number) => [v(Math.floor(x / 2) * SPAN, y, Math.floor(z / 2) * SPAN), v(SPAN, 0, 0), v(0, 0, SPAN)] as const;

/** The cells a built ceiling goes on over at one height. */
export const vaulted = ({ open, high, stair, lift }: { open: Cells; high(x: number, z: number): number; stair(x: number, z: number): Stair | null; lift(x: number, z: number): Lifted }, top: number, wild: boolean): Cells => (x, z) => open(x, z) && high(x, z) === top && (!wild || !!stair(x, z) || !!lift(x, z));

/** How far a ceiling sags at a corner, in metres: here and there, but not where it meets a wall. */
function sag(open: Cells, i: number, j: number): number {
	const free = [0, -1].every((a) => [0, -1].every((c) => open(Math.floor((i + a) / 2), Math.floor((j + c) / 2))));
	return free ? 0.3 * chance(lap(i, LAP * 2), j, 22) : 0;
}

/** The same anywhere, over the two faces that `roof` lays from corner to corner. */
export function sags(open: Cells, x: number, z: number): number {
	const [i, j] = [Math.floor(x / STEP), Math.floor(z / STEP)];
	const [a, c] = [x / STEP - i, z / STEP - j];
	const [p, q, r] = [sag(open, i, j), a > c ? sag(open, i + 1, j) : sag(open, i, j + 1), sag(open, i + 1, j + 1)];
	return p + (q - p) * Math.max(a, c) + (r - q) * Math.min(a, c);
}

function roof(b: Builder, open: Cells, x: number, z: number, high: number): void {
	const corner = (i: number, j: number) => v((x * 2 + i) * STEP, high - sag(open, x * 2 + i, z * 2 + j), (z * 2 + j) * STEP);
	for (let j = 0; j < 2; j++)
		for (let i = 0; i < 2; i++) {
			const [p, q, r, s] = [corner(i, j), corner(i + 1, j), corner(i + 1, j + 1), corner(i, j + 1)];
			b.face([p, q, r], DOWN, ...lying(x, z, high), Tile.rock);
			b.face([p, r, s], DOWN, ...lying(x, z, high), Tile.rock);
		}
}

/** What a great hall's wall goes on as, over where the walls and ways round it end. */
function upper(b: Builder, from: Vector3, u: Vector3, d: Vector3, ends: [End, End]): void {
	const at = (i: number, y: number) => from.clone().addScaledVector(u, i * STEP).setY(y);
	const origin = from.clone().addScaledVector(u, -half(from, u, d) * CELL);
	for (let i = 0; i < 2; i++) b.face([at(i, HIGH), at(i + 1, HIGH), at(i + 1, GRAND), at(i, GRAND)], d.clone().negate(), origin, u.clone().multiplyScalar(SPAN), v(0, SPAN, 0), Tile.brick);
	ledge(b, from, u, d, ends, GRAND, -1, cove, Tile.brick);
}

/** One cell's width of wall from `from` along `u`, with `d` into the rock. With a `hole`, its middle is left out for `breach`. */
function wall(b: Builder, from: Vector3, u: Vector3, d: Vector3, [first, last]: [End, End], gone = 0, hole = false): void {
	const to = from.clone().addScaledVector(u, CELL);
	const inward = d.clone().negate();
	const rise = v(0, SPAN, 0);
	const shown = half(from, u, d);
	const high = (k: number) => (HIGH * k) / BREAKS;
	const on = (p: Vector3, way: Vector3, far: number, y: number) => p.clone().addScaledVector(way, far).setY(y);
	for (let k = 0; k < BREAKS; k++) {
		const line = (i: number, level: number) => {
			const cut = i === 0 && first === 'out' ? broken(from, level) : i === 2 && last === 'out' ? -broken(to, level) : 0;
			const p = on(from, u, i * STEP + cut, high(level));
			return gone && i === 1 && !hole ? p.addScaledVector(d, -bulges(from, level, gone)) : p;
		};
		const open = hole && k >= HOLE.low && k < HOLE.high;
		for (let i = 0; i < 2; i++) {
			const [low, top] = open ? [k, k + 1].map((level) => on(from, u, brink(from, i ? 1 : -1, level), high(level))) : [line(1, k), line(1, k + 1)];
			const points = i ? [low, line(2, k), line(2, k + 1), top] : [line(0, k), low, top, line(0, k + 1)];
			b.face(points, inward, on(from, u, -shown * CELL, 0), u.clone().multiplyScalar(SPAN), rise, Tile.brick);
		}
		if (last !== 'out') continue;
		// The corner itself belongs to the wall that ends at it, and not to the one that starts there.
		const slant = u.clone().add(d).normalize();
		const turn = -(1 - shown) * CELL - 0.1;
		const [near, far] = [on(to, u, -broken(to, k), high(k)), on(to, d, broken(to, k), high(k))];
		const [over, past] = [on(to, u, -broken(to, k + 1), high(k + 1)), on(to, d, broken(to, k + 1), high(k + 1))];
		b.face([near, far, past, over], inward.clone().add(u), on(to, slant, turn, 0), slant.clone().multiplyScalar(SPAN), rise, Tile.brick);
		if (k === 0) b.face([to, near, far], UP, on(to, slant, turn, 0), slant.clone().multiplyScalar(SPAN), inward.clone().multiplyScalar(SPAN), Tile.stone);
		if (k === BREAKS - 1) b.face([on(to, u, 0, HIGH), over, past], DOWN, on(to, slant, turn, HIGH), slant.clone().multiplyScalar(SPAN), inward.clone().multiplyScalar(SPAN), Tile.stone);
	}
}

/** How far a failing wall has come out into the room at one of its heights, in metres. */
const bulges = (p: Vector3, level: number, gone: number) => Math.sin((Math.PI * level) / BREAKS) * (0.08 + 0.2 * gone) * (0.6 + 0.8 * at(p, 90 + level));

/** The lowest and highest of a wall's courses still whole where the middle of it has fallen, and how deep the hole goes, in metres. */
const HOLE = { low: 1, high: 5, deep: 0.34 };

/** How far along a wall its hole begins at one of its heights, or ends. */
const brink = (from: Vector3, side: number, level: number) => (side < 0 ? 0.25 + 0.45 * at(from, 100 + level) : CELL - 0.25 - 0.45 * at(from, 110 + level));

/** What is seen in the hole in a wall: how thick it was, and the bare rock that was always behind it. */
function breach(b: Builder, from: Vector3, u: Vector3, d: Vector3): void {
	const inward = d.clone().negate();
	const origin = from.clone().addScaledVector(u, -half(from, u, d) * CELL);
	const [wide, up] = [u.clone().multiplyScalar(SPAN), v(0, SPAN, 0)];
	const on = (x: number, level: number, deep = 0) => from.clone().addScaledVector(u, x).addScaledVector(d, deep).setY((HIGH * level) / BREAKS);
	const edge = (side: number, level: number) => brink(from, side, level);
	for (let k = HOLE.low; k < HOLE.high; k++)
		for (const side of [-1, 1]) {
			const [low, high] = [edge(side, k), edge(side, k + 1)];
			b.face([on(low, k), on(high, k + 1), on(high, k + 1, HOLE.deep), on(low, k, HOLE.deep)], u.clone().multiplyScalar(-side), on(low, k), d.clone().multiplyScalar(SPAN), up, Tile.stone);
		}
	for (const [level, way] of [[HOLE.low, 1], [HOLE.high, -1]]) b.face([on(edge(-1, level), level), on(edge(1, level), level), on(edge(1, level), level, HOLE.deep), on(edge(-1, level), level, HOLE.deep)], v(0, way, 0), on(0, level), wide, d.clone().multiplyScalar(SPAN), Tile.stone);
	const [across, rows] = [5, 6];
	const rock = (i: number, j: number) => on(0.15 + ((CELL - 0.3) * i) / across, HOLE.low + ((HOLE.high - HOLE.low) * j) / rows, HOLE.deep - (i % across ? 0.3 * at(from, 120 + j * 7 + i) : 0));
	for (let j = 0; j < rows; j++)
		for (let i = 0; i < across; i++) {
			const [p, q, r, s] = [rock(i, j), rock(i + 1, j), rock(i + 1, j + 1), rock(i, j + 1)];
			b.face([p, q, r], inward, origin, wide, up, Tile.rock);
			b.face([p, r, s], inward, origin, wide, up, Tile.rock);
		}
	// What fell lies under it.
	for (let i = 0; i < 6; i++) {
		const [a, c, e] = [0, 1, 2].map((n) => at(from, 170 + i * 3 + n));
		const p = from.clone().addScaledVector(u, 0.4 + a * 1.6).addScaledVector(d, -0.12 - c * 0.5);
		const brick = new Builder().box(0, -0.02, 0, 0.26, 0.1 + e * 0.05, 0.13, Tile.brick, 1.2);
		b.paste(brick, p.setY(0), e * 6);
	}
}

/** A slope along a wall where it meets what is at height `y`, above it for `way` 1 and below for -1, `reach` metres out and up. */
function ledge(b: Builder, from: Vector3, u: Vector3, d: Vector3, [first, last]: [End, End], y: number, way: number, reach: (p: Vector3) => number, tile: typeof Tile.brick | typeof Tile.stone): void {
	const inward = d.clone().negate();
	const facing = inward.clone().addScaledVector(UP, way);
	const spots = [0, 1, 2].map((i) => from.clone().addScaledVector(u, i * STEP));
	const ends = [first, 'straight', last] as const;
	// On the wall, kept back from a broken corner, and out on the floor or ceiling, kept back from a wall across it.
	const back = [1, 0, -1];
	const level = way > 0 ? 0 : BREAKS;
	const high = spots.map((p, i) => p.clone().addScaledVector(u, ends[i] === 'out' ? back[i] * broken(p, level) : 0).setY(y + way * reach(p)));
	const out = spots.map((p, i) => p.clone().addScaledVector(u, ends[i] === 'in' ? back[i] * reach(p) : 0).addScaledVector(inward, reach(p)).setY(y));
	const rise = inward.clone().addScaledVector(UP, -way).normalize().multiplyScalar(SPAN);
	const face = (points: Vector3[], i: number) => b.face(points, facing, spots[0].clone().addScaledVector(u, (i - ((half(from, u, d) * 2 + i + 4) % 4)) * STEP).setY(y + way * reach(spots[Math.max(0, Math.min(2, i))])), u.clone().multiplyScalar(SPAN), rise, tile);
	for (let i = 0; i < 2; i++) {
		face([high[i], high[i + 1], out[i + 1]], i);
		face([high[i], out[i + 1], out[i]], i);
	}
	const round = (i: number) => out[i].clone().addScaledVector(u, -back[i] * reach(spots[i]));
	if (first === 'out') face([high[0], out[0], round(0)], -1);
	if (last !== 'out') return;
	face([high[2], out[2], round(2)], 2);
	const p = spots[2];
	const slant = u.clone().add(d).normalize();
	const turn = p.clone().addScaledVector(d, broken(p, level)).setY(high[2].y);
	b.face([high[2], turn, round(2)], inward.clone().add(u).addScaledVector(UP, way), p.clone().addScaledVector(slant, -STEP / 2).setY(high[2].y), slant.clone().multiplyScalar(SPAN), inward.clone().add(u).addScaledVector(UP, -way).normalize().multiplyScalar(SPAN), tile);
}

/** Low stones lying at the foot of walls, most of them in corners. Feet go through them. */
export function rubble(b: Builder, shut: Cells, x: number, z: number): void {
	SIDES.forEach(({ d, u }, s) => {
		if (!shut(x + d.x, z + d.z)) return;
		const heap = shut(x - u.x, z - u.z);
		const roll = (i: number) => chance(x * 8 + s, z * 64 + i, 30);
		const most = roll(0) < (heap ? 0.5 : 0.25) ? 2 + Math.floor(roll(1) * 4) : 0;
		for (let i = 0; i < most; i++) {
			const [a, c, e] = [roll(i * 8 + 2), roll(i * 8 + 3), roll(i * 8 + 4)];
			const size = 0.035 + 0.07 * e * e;
			const along = heap ? CELL / 2 - 0.12 - 0.7 * a * a : (a - 0.5) * CELL * 0.8;
			const p = v((x + 0.5) * CELL, 0, (z + 0.5) * CELL).addScaledVector(u, -along).addScaledVector(d, CELL / 2 - 0.12 - 0.3 * c * c);
			const turn = roll(i * 8 + 5) * Math.PI;
			const foot = [0, 1, 2, 3].map((k) => {
				const [way, far] = [turn + (k * Math.PI) / 2, size * (0.75 + 0.5 * roll(i * 8 + 6 + (k % 2)))];
				return v(p.x + Math.cos(way) * far, 0, p.z + Math.sin(way) * far);
			});
			const top = foot.map((q, k) => q.clone().lerp(p, 0.35).setY(size * (0.7 + 0.5 * chance(x * 8 + s, z * 64 + i, 40 + k))));
			foot.forEach((q, k) => {
				const l = (k + 1) % 4;
				const run = foot[l].clone().sub(q).setLength(SPAN);
				b.face([q, foot[l], top[l], top[k]], q.clone().add(foot[l]).multiplyScalar(0.5).sub(p).setY(size * 0.5), q.clone().addScaledVector(run, -0.025).setY(-0.025 * SPAN), run, v(0, SPAN, 0), Tile.rock);
			});
			const lie = [p.clone().add(v(-0.125 * CELL, size, -0.125 * CELL)), v(SPAN, 0, 0), v(0, 0, SPAN)] as const;
			b.face([top[0], top[1], top[2]], UP, ...lie, Tile.rock);
			b.face([top[0], top[2], top[3]], UP, ...lie, Tile.rock);
		}
	});
}

type Roll = (i: number) => number;
/** Something is `at`, turned by `turn`; `pick`, 0 to 1, says which. */
export type Litter = (at: Vector3, turn: number, pick: number) => void;

/** What has grown or been left along a cell's walls: ferns and bones. All of it is low and near the wall, and feet go through it. */
export function strew(shut: Cells, x: number, z: number, bones: Litter, ferns: Litter): void {
	SIDES.forEach(({ d, u }, s) => {
		if (!shut(x + d.x, z + d.z)) return;
		const roll: Roll = (i) => chance(x * 8 + s, z * 64 + i, 50);
		const corner = shut(x - u.x, z - u.z);
		const what = roll(0);
		const along = corner ? 0.35 - CELL / 2 : (roll(1) - 0.5) * (CELL - 1);
		const p = v((x + 0.5) * CELL, 0, (z + 0.5) * CELL).addScaledVector(u, along).addScaledVector(d, CELL / 2 - 0.2);
		if (what < (corner ? 0.5 : 0.16)) ferns(p, Math.atan2(d.x, d.z), roll(2));
		else if (what > 0.94) bones(p.clone().addScaledVector(d, -0.08), Math.atan2(-d.x, -d.z) + (roll(3) - 0.5) * 2, roll(2));
	});
}

/** Fronds that rise, spread and hang, leaning from a wall that is toward +z. */
function fern(b: Builder, root: Vector3, roll: Roll): void {
	const fronds = 5 + Math.floor(roll(10) * 3);
	const size = 0.3 + 0.2 * roll(11);
	const pairs = 6;
	for (let f = 0; f < fronds; f++) {
		const turn = ((f + roll(12 + f) * 0.7) / fronds) * Math.PI * 2;
		const way = v(Math.cos(turn), 0, Math.sin(turn) - 0.35).normalize();
		const side = v(-way.z, 0, way.x);
		const long = size * (0.75 + 0.5 * roll(20 + f));
		const rib = (t: number) => root.clone().addScaledVector(way, long * t).setY(0.02 + long * 1.2 * (1.5 * t - 1.2 * t * t));
		const lie = [root.clone().addScaledVector(side, -SPAN / 8).addScaledVector(way, -SPAN / 8), side.clone().multiplyScalar(SPAN), way.clone().multiplyScalar(SPAN)] as const;
		for (let i = 0; i < pairs; i++) {
			const [near, far, reach] = [rib(i / pairs), rib((i + 0.75) / pairs), rib((i + 1.3) / pairs)];
			const wide = long * 0.3 * Math.sin(Math.PI * (0.2 + (0.75 * i) / pairs));
			for (const hand of [-1, 1]) {
				const tip = reach.clone().addScaledVector(side, hand * wide).addScaledVector(UP, -wide * 0.3);
				b.face([near, far, tip], UP, ...lie, Tile.leaf);
				b.face([near, far, tip], DOWN, ...lie, Tile.leaf);
			}
		}
	}
}

/** What is left of something great: a back half sunk in the floor, and the ribs that still stand from it, along x. */
export function carcass(b: Builder, at: Vector3, roll: Roll): void {
	const pairs = 6;
	const long = 1.7;
	const limb = (points: Vector3[], r: number[]) => {
		const rings = points.map((p, i) => {
			const way = points[Math.min(points.length - 1, i + 1)].clone().sub(points[Math.max(0, i - 1)]).normalize();
			const side = v(1, 0, 0).addScaledVector(way, -way.x).normalize();
			const over = way.clone().cross(side);
			return [0, 1, 2, 3].map((k) => p.clone().addScaledVector(side, [1, 0, -1, 0][k] * r[i] * 1.5).addScaledVector(over, [0, 1, 0, -1][k] * r[i]));
		});
		for (let i = 0; i + 1 < rings.length; i++)
			for (let k = 0; k < 4; k++) {
				const face = [rings[i][k], rings[i][(k + 1) % 4], rings[i + 1][(k + 1) % 4], rings[i + 1][k]];
				const way = points[i + 1].clone().sub(points[i]).normalize();
				const side = v(1, 0, 0);
				b.face(face, face[0].clone().add(face[1]).multiplyScalar(0.5).sub(points[i]), points[i].clone().addScaledVector(side, -0.1 * SPAN).addScaledVector(way, -0.05 * SPAN), side.multiplyScalar(SPAN), way.multiplyScalar(SPAN), Tile.bone);
			}
	};
	for (let i = 0; i <= pairs; i++) {
		const x = (i / pairs - 0.5) * long;
		b.box(at.x + x, at.y - 0.03, at.z + (roll(70 + i) - 0.5) * 0.05, 0.15, 0.1, 0.1, Tile.bone).box(at.x + x, at.y + 0.07, at.z, 0.045, 0.1 + 0.07 * roll(80 + i), 0.03, Tile.bone);
		if (i === pairs) break;
		for (const hand of [-1, 1]) {
			const whole = roll(90 + i * 2 + (hand > 0 ? 1 : 0));
			const wide = (0.5 + 0.16 * Math.sin((Math.PI * (i + 0.5)) / pairs)) * hand;
			// Some are broken off short.
			const ends = whole < 0.3 ? 2 : 4;
			const points = [[0.05, 0.05], [0.75, 0.12], [1, 0.42], [0.82, 0.74], [0.45, 0.9]].slice(0, ends + 1).map(([z, y]) => at.clone().add(v(x + 0.14 + y * 0.12 * (roll(110 + i) - 0.3), y * 0.85, z * wide)));
			limb(points, [0.034, 0.032, 0.028, 0.022, 0.008].slice(0, ends + 1));
		}
	}
}

/** A few of each, made once. */
const some = (n: number, make: (b: Builder, at: Vector3, roll: Roll) => void) =>
	Array.from({ length: n }, (_, k) => {
		const b = new Builder();
		make(b, v(0, 0, 0), (i) => chance(k, i, 60));
		return b;
	});
export const FERNS = some(5, fern);
