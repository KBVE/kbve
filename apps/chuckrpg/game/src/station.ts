import { type BufferGeometry, Vector3 } from 'three';
import { pad } from './cloth';
import { BLOCK, CELL, type Cells, type Spot } from './dungeon';
import { lathe } from './lathe';
import { type Block, LINTEL, PROPS } from './props';
import { Builder, HIGH, Tile } from './room';

/**
 * What those who keep the lifts have built, which is the same wherever they built: pale walls to a rail, posts and beams evenly
 * set, a barred window to a clerk, and a dial that says where the cage is.
 */

const v = (x: number, y: number, z: number) => new Vector3(x, y, z);
/** How many cells a station is to a side, and how high its pale walls are, in metres. */
export const SIDE = 3;
const RAIL = 1.3;
/** How far the dial's pointer turns from the first floor to the last, in radians, how long it is, and how high its pin is, in metres. */
const SWEEP = Math.PI * 0.72;
const POINTER = 0.3;
const PIN = LINTEL + 0.2;
const WAYS = [[0, -1], [1, 0], [0, 1], [-1, 0]] as const;

/** A station by its low cell. Its lift is in its south wall, at its first cell. */
export interface Station {
	x: number;
	z: number;
}

/** Every stretch of a station's wall that is rock behind: the middle of its foot, and which way it faces. */
export function stretches({ x, z }: Station, open: Cells): { at: Spot; out: readonly [number, number] }[] {
	return WAYS.flatMap(([dx, dz]) =>
		Array.from({ length: SIDE }, (_, k) => [dx ? (dx > 0 ? SIDE - 1 : 0) : k, dz ? (dz > 0 ? SIDE - 1 : 0) : k]).flatMap(([i, j]) =>
			open(x + i + dx, z + j + dz) ? [] : [{ at: { x: (x + i + 0.5 + dx / 2) * CELL, z: (z + j + 0.5 + dz / 2) * CELL }, out: [-dx, -dz] as const }],
		),
	);
}

/** Where the dial's pin is. */
export const dialOf = ({ x, z }: Station) => v((x + 0.5) * CELL, PIN, (z + SIDE) * CELL - 0.16);
/** How far round the pointer is at a floor of so many, which may be on the way between two, as a turn toward whoever looks at it. */
export const points = (level: number, levels: number): number => SWEEP * (0.5 - level / Math.max(1, levels - 1));

/** The pointer, straight up from its pin and facing -z. */
export function pointer(): BufferGeometry {
	const b = new Builder().box(0, -0.05, 0, 0.03, POINTER + 0.05, 0.014, Tile.steel, 1e3);
	return b.box(0, POINTER - 0.07, 0, 0.055, 0.045, 0.014, Tile.steel, 1e3).box(0, -0.035, -0.006, 0.07, 0.07, 0.03, Tile.steel, 1e3).build();
}

/** Builds a station into its block's walls, for a lift that stops at so many floors. */
export function built(b: Builder, s: Station, open: Cells, levels: number): void {
	for (const { at, out: [ox, oz] } of stretches(s, open)) {
		if (oz < 0) continue;
		const own = new Builder();
		// Facing +z, with the rock behind.
		for (const k of [-1, 0, 1]) own.box(k * 0.76, 0.16, 0.03, 0.72, RAIL - 0.16, 0.06, Tile.bone, 1e3);
		own.box(0, 0, 0.045, CELL, 0.16, 0.09, Tile.timber, 2).box(0, RAIL, 0.05, CELL, 0.09, 0.1, Tile.timber, 2);
		b.paste(own, v(at.x, 0, at.z), Math.atan2(ox, oz));
	}
	const [lo, hi] = [v(s.x * CELL, 0, s.z * CELL), v((s.x + SIDE) * CELL, HIGH, (s.z + SIDE) * CELL)];
	const wide = SIDE * CELL;
	const middle = { x: (lo.x + hi.x) / 2, z: (lo.z + hi.z) / 2 };
	for (let k = 0; k <= SIDE; k++) {
		const at = Math.min(wide - 0.11, Math.max(0.11, k * CELL));
		// One would stand in the middle of the clerk's window.
		for (const z of k === 2 ? [lo.z + 0.1] : [lo.z + 0.1, hi.z - 0.1]) b.box(lo.x + at, 0, z, 0.2, HIGH - 0.2, 0.18, Tile.timber, 2);
		for (const x of [lo.x + 0.1, hi.x - 0.1]) if (k && k < SIDE) b.box(x, 0, lo.z + at, 0.18, HIGH - 0.2, 0.2, Tile.timber, 2);
		// The ceiling sags between them.
		b.box(lo.x + at, HIGH - 0.34, middle.z, 0.18, 0.22, wide, Tile.timber, 2.4);
	}
	portal(b, s, levels);
	desk(b, s);
}

/** The way through to the doors: a pale lintel with the dial on it, each floor marked by as many cuts as it is down. */
function portal(b: Builder, { x, z }: Station, levels: number): void {
	const [mx, mz] = [(x + 0.5) * CELL, (z + SIDE) * CELL];
	b.box(mx, LINTEL, mz + 0.05, CELL, HIGH - LINTEL, 0.3, Tile.bone, 1e3).box(mx, LINTEL - 0.08, mz - 0.02, CELL, 0.12, 0.34, Tile.timber, 2);
	const pin = dialOf({ x, z });
	const half = SWEEP / 2 + 0.12;
	const round = 14;
	const plate = (r: number, y: number) => Array.from({ length: round + 1 }, (_, i) => v(pin.x + Math.sin(-half + (i / round) * half * 2) * r, pin.y + Math.cos(-half + (i / round) * half * 2) * r, y));
	// A band of iron round it, and along its foot.
	const [edge, inner, back] = [plate(POINTER + 0.2, mz - 0.125), plate(POINTER + 0.16, mz - 0.125), plate(POINTER + 0.2, mz - 0.09)];
	for (let i = 0; i < round; i++) {
		b.face([inner[i], edge[i], edge[i + 1], inner[i + 1]], v(0, 0, -1), v(pin.x - 1, pin.y - 1, pin.z), v(4.8, 0, 0), v(0, 4.8, 0), Tile.steel);
		b.face([edge[i], back[i], back[i + 1], edge[i + 1]], edge[i].clone().sub(pin).setZ(0), v(pin.x - 1, pin.y - 1, pin.z), v(4.8, 0, 0), v(0, 4.8, 0), Tile.steel);
	}
	for (let level = 0; level < levels; level++) {
		const turn = points(level, levels);
		for (let n = 0; n <= level; n++) {
			const a = turn + (n - level / 2) * 0.1;
			// Seen from the north, what is to the left is toward +x.
			const at = (r: number, side: number) => v(pin.x + Math.sin(a) * r + Math.cos(a) * side, pin.y + Math.cos(a) * r - Math.sin(a) * side, mz - 0.113);
			const [near, far] = [POINTER + 0.04, POINTER + 0.12];
			// The corner of this tile that is all black.
			b.face([at(near, -0.012), at(near, 0.012), at(far, 0.012), at(far, -0.012)], v(0, 0, -1), v(pin.x - 33, pin.y - 33, pin.z), v(40, 0, 0), v(0, 40, 0), Tile.bone);
		}
	}
}

/** The middle of the clerk's counter, its back to the south wall. */
const counter = ({ x, z }: Station): Spot => ({ x: (x + 2) * CELL, z: (z + SIDE) * CELL - PROPS.desk.w / 2 - 0.1 });
/** Where one is served, before the counter, and where the clerk stands behind it. */
export const wicketOf = (s: Station): Spot => ({ x: counter(s).x, z: counter(s).z - PROPS.desk.w / 2 });
export const seatOf = (s: Station): Spot => ({ x: counter(s).x, z: (s.z + SIDE) * CELL + 0.42 });

/** The window over the counter: how wide, from what height to what, and how wide and deep the booth behind it is, in metres. */
const WINDOW = { w: 1.56, low: PROPS.desk.h, high: 2.25 };
const BOOTH = { w: 2.1, deep: 1.25, high: 2.6 };

/** The wall with the window in it, the clerk's booth, and the bars between. */
function desk(b: Builder, s: Station): void {
	const { x } = counter(s);
	const z = (s.z + SIDE) * CELL;
	const { w, low, high } = WINDOW;
	const [south, north] = [v(0, 0, 1), v(0, 0, -1)];
	const tile = CELL * 2;
	// In step with the walls beside it, and never past the edge of a tile.
	const across = (from: number, to: number, foot: number, top: number): void => {
		const origin = Math.floor((from + 1e-4) / tile) * tile;
		const end = Math.min(to, origin + tile);
		b.face([v(from, foot, z), v(end, foot, z), v(end, top, z), v(from, top, z)], north, v(origin, 0, z), v(tile, 0, 0), v(0, tile, 0), Tile.brick);
		if (to - end > 1e-4) across(end, to, foot, top);
	};
	const [l, r] = [x - CELL, x + CELL];
	for (const [from, to] of [[l, x - w / 2], [x + w / 2, r]]) {
		across(from, to, 0, HIGH);
		const [middle, wide] = [(from + to) / 2, to - from];
		b.box(middle, 0.16, z - 0.03, wide - 0.04, RAIL - 0.16, 0.06, Tile.bone, 1e3);
		b.box(middle, 0, z - 0.045, wide, 0.16, 0.09, Tile.timber, 2).box(middle, RAIL, z - 0.05, wide, 0.09, 0.1, Tile.timber, 2);
	}
	across(x - w / 2, x + w / 2, 0, low);
	across(x - w / 2, x + w / 2, high, HIGH);

	// The booth, seen only from before the window.
	const { w: wide, deep, high: top } = BOOTH;
	const [a, c] = [x - wide / 2, x + wide / 2];
	const plank = (points: Vector3[], facing: Vector3, u: Vector3, up: Vector3) => b.face(points, facing, v(a, 0, z), u.multiplyScalar(2.4), up.multiplyScalar(2.4), Tile.timber);
	plank([v(a, 0, z + deep), v(c, 0, z + deep), v(c, top, z + deep), v(a, top, z + deep)], north, v(1, 0, 0), v(0, 1, 0));
	for (const [at, way] of [[a, 1], [c, -1]]) plank([v(at, 0, z + 0.07), v(at, 0, z + deep), v(at, top, z + deep), v(at, top, z + 0.07)], v(way, 0, 0), v(0, 0, 1), v(0, 1, 0));
	plank([v(a, top, z + 0.07), v(c, top, z + 0.07), v(c, top, z + deep), v(a, top, z + deep)], v(0, -1, 0), v(1, 0, 0), v(0, 0, 1));
	for (const [from, to] of [[a, x - w / 2], [x + w / 2, c]]) plank([v(from, 0, z + 0.07), v(to, 0, z + 0.07), v(to, top, z + 0.07), v(from, top, z + 0.07)], south, v(1, 0, 0), v(0, 1, 0));
	// A shelf of registers behind the clerk.
	for (const y of [1.28, 1.72]) {
		b.box(x, y, z + deep - 0.13, wide - 0.1, 0.035, 0.24, Tile.timber, 2);
		for (let i = 0; i < 13; i++) b.box(a + 0.16 + i * 0.145, y + 0.035, z + deep - 0.11, 0.09 + 0.02 * ((i * 7) % 3), 0.24 + 0.035 * ((i * 5) % 4), 0.17, i % 4 === 1 ? Tile.bone : Tile.timber, i % 4 === 1 ? 1e3 : 1.3);
	}

	for (const side of [-1, 1]) b.box(x + side * (w / 2 + 0.05), low, z - 0.06, 0.14, high - low + 0.1, 0.22, Tile.timber, 2);
	b.box(x, high, z - 0.06, w + 0.26, 0.14, 0.26, Tile.timber, 2).box(x, low - 0.03, z - 0.02, w, 0.05, 0.2, Tile.timber, 2);
	// They stop short of the counter, so that a hand can pass a coin.
	const bars = 8;
	const foot = low + 0.17;
	for (let i = 1; i < bars; i++) b.box(x - w / 2 + (i * w) / bars, foot, z - 0.04, 0.02, high - foot, 0.02, Tile.steel, 1e3);
	for (const y of [foot, (foot + high) / 2 + 0.22]) b.box(x, y, z - 0.04, w, 0.03, 0.03, Tile.steel, 2);
}

/** The counter itself, its front toward +z. */
export function bureau(): BufferGeometry {
	const { h, w, long = w } = PROPS.desk;
	const b = new Builder().box(0, h - 0.07, 0.01, long, 0.07, w, Tile.timber, 2).box(0, 0, -0.04, long - 0.1, h - 0.07, w - 0.12, Tile.timber, 1.6).box(0, 0, 0, long, 0.12, w - 0.02, Tile.timber, 2);
	for (const k of [-1, 0, 1]) b.box((k * (long - 0.2)) / 3, 0.22, w / 2 - 0.09, (long - 0.2) / 3 - 0.08, h - 0.42, 0.03, Tile.bone, 1e3);
	// The book everyone is written down in, open, and a bowl for coins.
	for (const side of [-1, 1]) pad(b, [-0.3 + side * 0.125, h, 0.02], [0.24, 0.035, 0.34], 'linen', 0.006);
	b.box(-0.3, h - 0.004, 0.02, 0.54, 0.012, 0.38, Tile.timber, 2);
	return b.paste(lathe(new Builder(), { outline: [[0.04, 0], [0.095, 0.05], [0.1, 0.056], [0.085, 0.05], [0.03, 0.012], [0, 0.012]], round: 9, tile: Tile.steel }), v(0.16, h, 0.06), 0).build();
}

/** A settle's timbers, its back away from +z, as `TIMBERS` has a table's. */
export const SETTLE = (() => {
	const { w, h, long = w } = PROPS.settle;
	const x = long / 2 - 0.035;
	return [
		...[-1, 1].map((i) => [i * x, 0, 0, 0.07, 0.62, w]),
		...[-1, 1].map((i) => [i * x, 0.62, 0.035 - w / 2, 0.07, h - 0.62, 0.07]),
		...[-1, 1].map((k) => [0, 0.42, (k * w) / 4 - 0.01, long - 0.14, 0.045, w / 2 - 0.015]),
		...[0.56, 0.74].map((y) => [0, y, 0.03 - w / 2, long - 0.14, 0.14, 0.03]),
		[0, 0.1, 0, long - 0.14, 0.07, 0.04],
	];
})();

export function settle(): BufferGeometry {
	const b = new Builder();
	for (const [x, y, z, w, h, d] of SETTLE) b.box(x, y, z, w, h, d, Tile.timber, 2);
	return b.build();
}

/** Furnishes and lights a station in its block: the counter and its candle, settles to wait on, a runner to the doors, and lamps either side. */
export function staff(s: Station, bx: number, bz: number, made: Block): void {
	const open: Cells = (x, z) => made.open[(z - bz * BLOCK) * BLOCK + x - bx * BLOCK] === 1;
	const id = (what: string) => `${bx},${bz},station ${what}`;
	const at = counter(s);
	made.props.push({ id: id('desk'), kind: 'desk', ...at, turned: false });
	made.props.push({ id: id('candle'), kind: 'candle', x: at.x - 0.72, z: at.z - 0.05, y: PROPS.desk.h, on: id('desk') });
	const free = stretches(s, open).filter(({ out }) => out[1] !== -1);
	const inward = (f: (typeof free)[number], far: number) => ({ x: f.at.x + f.out[0] * far, z: f.at.z + f.out[1] * far });
	// Against a door's own wall they would stand in its way.
	const sits = free.filter((f) => !made.props.some((p) => p.kind === 'door' && Math.hypot(p.x - f.at.x, p.z - f.at.z) < CELL * 0.8));
	sits.filter((_, i) => i % 2 === 0).slice(0, 3).forEach((f, i) => made.props.push({ id: id(`settle ${i}`), kind: 'settle', ...inward(f, PROPS.settle.w / 2 + 0.12), turned: f.out[0] !== 0 }));
	const lit = free.filter((f) => !sits.includes(f) || sits.indexOf(f) % 2);
	const apart = (a: Spot, b: Spot) => Math.hypot(a.x - b.x, a.z - b.z);
	const pairs = lit.flatMap((a, i) => lit.slice(i + 1).map((b) => [a, b])).sort(([a, b], [c, d]) => apart(c.at, d.at) - apart(a.at, b.at));
	for (const [i, f] of (pairs[0] ?? lit.slice(0, 1)).entries()) made.torches.push({ id: id(`lamp ${i}`), ...inward(f, 0.15), y: 1.9 });
	(made.flats ??= []).push({ kind: 'rug', x: (s.x + 0.5) * CELL, z: (s.z + SIDE - 0.55) * CELL, turn: 0 });
}
