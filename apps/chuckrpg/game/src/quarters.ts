import { type BufferGeometry, Vector3 } from 'three';
import { BLOCK, CELL, type Spot } from './dungeon';
import { type ClothId, pad, sheet } from './cloth';
import { type Fixture, heading, out, WINCH } from './fixture';
import type { Beside } from './furnish';
import { links } from './ironwork';
import { lathe } from './lathe';
import { type Block, type Flat, type PropKind, PROPS } from './props';
import { Builder, HIGH, Tile } from './room';

const v = (x: number, y: number, z: number) => new Vector3(x, y, z);
type Box = [x: number, y: number, z: number, w: number, h: number, d: number];

/** How high each bed's straw is, in metres. */
const LIES = [0.36, 1.2];

/** The timbers of two beds, one over the other, each by its foot's middle and its size: posts, rails, boards, then a ladder's. */
export const BUNK = (() => {
	const { w, h, long = w } = PROPS.bunk;
	const [x, z] = [long / 2 - 0.045, w / 2 - 0.045];
	const ends = [-1, 1];
	return [
		...ends.flatMap((i) => ends.map((k): Box => [i * x, 0, k * z, 0.09, h, 0.09])),
		...LIES.flatMap((y): Box[] => [...ends.map((k): Box => [0, y - 0.1, k * z, long - 0.18, 0.12, 0.04]), ...ends.map((i): Box => [i * x, y - 0.1, 0, 0.04, 0.12, w - 0.18]), [0, y - 0.04, 0, long - 0.12, 0.03, w - 0.1]]),
		...[0.28, 0.58, 0.88].map((y): Box => [x - 0.22, y, w / 2 - 0.012, 0.36, 0.045, 0.035]),
		[x - 0.4, 0, w / 2 - 0.012, 0.045, LIES[1], 0.035],
	];
})();

/** What lies on each bed: its straw, its blanket as far as it is drawn up, and what is under the head. */
const BEDDING: [Box, ClothId][] = LIES.flatMap((y, i): [Box, ClothId][] => {
	const { w, long = w } = PROPS.bunk;
	const drawn = i ? 1.05 : 1.35;
	return [
		[[0, y - 0.01, 0, long - 0.14, 0.1, w - 0.12], 'linen'],
		[[long / 2 - 0.09 - drawn / 2, y, 0.006, drawn, 0.115, w - 0.09], 'wool'],
		[[0.25 - long / 2, y + 0.08, 0, 0.3, 0.09, w - 0.3], 'linen'],
	];
});

export function bunk(): BufferGeometry {
	const b = new Builder();
	for (const [x, y, z, w, h, d] of BUNK) b.box(x, y, z, w, h, d, Tile.timber, 2);
	for (const [[x, y, z, w, h, d], of] of BEDDING) pad(b, [x, y, z], [w, h, d], of, 0.03);
	return b.build();
}

/** The lower of a bunk's beds alone, its head to -x: how high its posts are there and at its foot, and how high it is lain on. */
export const BED = { head: 0.82, foot: 0.58, lies: LIES[0] + 0.115 };

export function bed(): BufferGeometry {
	const { w, long = w } = PROPS.bunk;
	const [x, z] = [long / 2 - 0.045, w / 2 - 0.045];
	const b = new Builder();
	for (const i of [-1, 1]) for (const k of [-1, 1]) b.box(i * x, 0, k * z, 0.09, i < 0 ? BED.head : BED.foot, 0.09, Tile.timber, 2);
	// The rails and boards of the lower bed, and a board across its head.
	for (const [bx, y, bz, bw, h, d] of BUNK.slice(4, 9)) b.box(bx, y, bz, bw, h, d, Tile.timber, 2);
	b.box(-x, BED.head - 0.3, 0, 0.04, 0.22, w - 0.18, Tile.timber, 2);
	for (const [[px, y, pz, pw, h, d], of] of BEDDING.slice(0, 3)) pad(b, [px, y, pz], [pw, h, d], of, 0.03);
	return b.build();
}

/** A bench's timbers, and the shrouds folded on it. */
export const BENCH = (() => {
	const { w, h, long = w } = PROPS.bench;
	const x = long / 2 - 0.2;
	return [...[-1, 1].map((k): Box => [0, h - 0.05, (k * w) / 4, long, 0.05, w / 2 - 0.01]), ...[-1, 1].map((i): Box => [i * x, 0, 0, 0.07, h - 0.05, w - 0.08]), [0, 0.14, 0, x * 2, 0.07, 0.04] as Box];
})();
const FOLDED: Box[] = [0, 1, 2, 3].map((i) => [-0.42 + (i % 2) * 0.02, PROPS.bench.h + i * 0.055, 0.01 * (i % 3), 0.42, 0.052, 0.3]);

export function bench(): BufferGeometry {
	const b = new Builder();
	for (const [x, y, z, w, h, d] of BENCH) b.box(x, y, z, w, h, d, Tile.timber, 2);
	for (const [x, y, z, w, h, d] of FOLDED) pad(b, [x, y, z], [w, h, d], 'linen', 0.008);
	// One was being made ready, and hangs over the edge.
	const { w, h } = PROPS.bench;
	sheet(b, v(0.12, h + 0.006, -w / 2 + 0.03), v(0.5, 0, 0), v(0, 0, w - 0.02), v(0, 1, 0), 'linen');
	sheet(b, v(0.12, h - 0.26, w / 2 + 0.03), v(0.5, 0, 0), v(0, 0.266, -0.02), v(0, 0, 1), 'linen');
	return b.build();
}

/** A stone slab the dead were washed on: two feet, a top that is hollowed to a rim, and the hole it drains by. */
export function slab(): BufferGeometry {
	const { w, h, long = w } = PROPS.slab;
	const [rim, deep] = [0.08, 0.05];
	const b = new Builder();
	for (const i of [-1, 1]) b.box(i * (long / 2 - 0.35), 0, 0, 0.3, h - 0.2, w - 0.22, Tile.rock);
	b.box(0, h - 0.2, 0, long, 0.2 - deep, w, Tile.stone);
	for (const k of [-1, 1]) b.box(0, h - deep, k * (w / 2 - rim / 2), long, deep, rim, Tile.stone).box(k * (long / 2 - rim / 2), h - deep, 0, rim, deep, w - rim * 2, Tile.stone);
	const hole = long / 2 - 0.24;
	return lathe(b, { outline: [[0.06, h - deep], [0.055, h - deep + 0.006], [0.035, h - deep + 0.004], [0, h - deep + 0.002]], round: 8, tile: Tile.steel }).paste(new Builder().box(0, 0.3, 0, 0.07, h - 0.5, 0.07, Tile.steel), v(hole, 0, 0), 0).build();
}

/** A coil of rope laid round and round, and its end. */
export function rope(): BufferGeometry {
	const b = new Builder();
	const [r, round] = [0.026, 14];
	const ring = (wide: number, y: number) => {
		for (let k = 0; k < round; k++) {
			const on = (n: number, a: number) => {
				const t = (n / round) * Math.PI * 2;
				const far = wide + Math.cos(a) * r;
				return v(Math.cos(t) * far, y + r + Math.sin(a) * r, Math.sin(t) * far);
			};
			for (let i = 0; i < 4; i++) {
				const [a, c] = [(i * Math.PI) / 2, ((i + 1) * Math.PI) / 2];
				const at = on(k, a);
				const t = ((k + 0.5) / round) * Math.PI * 2;
				const way = v(Math.cos(t) * Math.cos((a + c) / 2), Math.sin((a + c) / 2), Math.sin(t) * Math.cos((a + c) / 2));
				sheet(b, at, on(k + 1, a).sub(at), on(k, c).sub(at), way, 'hemp');
			}
		}
	};
	[[0.19, 0], [0.135, 0], [0.18, 0.046], [0.19, 0.092], [0.165, 0.136]].forEach(([wide, y]) => ring(wide, y));
	return b.build();
}

/** What lies flat on a floor, or hangs out of reach over it: feet and blows go through all of it. */
export function flat(b: Builder, f: Flat): void {
	const own = new Builder();
	if (f.kind === 'rug') {
		const [w, long] = [0.95, 1.55];
		const y = 0.014;
		sheet(own, v(-w / 2, y, long / 2), v(w, 0, 0), v(0, 0, -long), v(0, 1, 0), 'rug', true);
		for (const k of [-1, 1]) sheet(own, v(-w / 2, 0, (k * long) / 2), v(w, 0, 0), v(0, y, 0), v(0, 0, k), 'hemp').face([v((k * w) / 2, 0, -long / 2), v((k * w) / 2, 0, long / 2), v((k * w) / 2, y, long / 2), v((k * w) / 2, y, -long / 2)], v(k, 0, 0), v((k * w) / 2, 0, -2), v(0, 0, 9), v(0, 9, 0), Tile.cloth);
	} else if (f.kind === 'drain') {
		const w = 0.52;
		// All of one texel, from the black corner of the bones' tile.
		const wide = 40;
		own.face([v(-w / 2, 0.004, w / 2), v(w / 2, 0.004, w / 2), v(w / 2, 0.004, -w / 2), v(-w / 2, 0.004, -w / 2)], v(0, 1, 0), v(-0.82 * wide, 0, 0.82 * wide), v(wide, 0, 0), v(0, 0, -wide), Tile.bone);
		for (const k of [-1, 1]) own.box(0, 0, (k * w) / 2, w + 0.07, 0.022, 0.07, Tile.steel).box((k * w) / 2, 0, 0, 0.07, 0.022, w - 0.07, Tile.steel);
		for (let i = -2; i <= 2; i++) own.box(i * 0.085, 0, 0, 0.028, 0.016, w - 0.07, Tile.steel);
	} else {
		const foot = 2.3;
		own.box(0, HIGH - 0.05, 0, 0.2, 0.05, 0.2, Tile.steel);
		own.box(0, foot, 0, 1, 0.045, 0.045, Tile.timber).box(0, foot - 0.02, 0, 0.07, 0.09, 0.07, Tile.steel);
		for (const k of [-1, 1]) own.box(k * 0.47, foot - 0.015, 0, 0.05, 0.075, 0.06, Tile.steel);
		links(own, v(0, HIGH - 0.05, 0), HIGH - 0.05 - foot - 0.045);
		links(own, v(-0.47, foot, 0), 0.2);
		const at = v(-0.47, foot - 0.2, 0);
		[[0, -0.05, 0.02, 0.1], [0.03, -0.1, 0.07, 0.02], [0.062, -0.1, 0.02, 0.07]].forEach(([x, y, w, h]) => own.box(at.x + x, at.y + y, 0, w, h, 0.02, Tile.steel));
		links(own, v(0.47, foot, 0), 0.12);
		own.paste(lathe(new Builder(), { outline: [[0, 0], [0.075, 0.01], [0.085, 0.07], [0.05, 0.15], [0.02, 0.17], [0, 0.17]], round: 8, tile: Tile.steel }), v(0.47, foot - 0.29, 0), 0);
	}
	b.paste(own, v(f.x, 0, f.z), f.turn);
}

/** Everything a room's things are put in with: its dice, the stretches of its walls that are free to use, its block, and what ids begin with. */
export interface Quarters {
	roll: (n: number) => number;
	walls: Beside[];
	made: Block;
	id: string;
}

const far = (a: Spot, b: Spot) => Math.hypot(a.x - b.x, a.z - b.z);
const add = ({ made, id }: Quarters, kind: PropKind, at: Spot, turned?: boolean) => void made.props.push({ id: `${id},${made.props.length}`, kind, ...at, ...(turned === undefined ? {} : { turned }) });
/** Which way along z a wall's room is, as a turn. */
const inward = (wall: Beside) => Math.atan2(wall.middle.x - wall.at(1).x, wall.middle.z - wall.at(1).z);

/** Takes a stretch of wall for one of `kind`, clear of what is there, or null if there is none. */
function take(q: Quarters, kind: PropKind): { wall: Beside; at: Spot; turned: boolean } | null {
	const { w, h, long = w } = PROPS[kind];
	const free = q.walls
		.map((wall) => ({ wall, at: wall.at(CELL / 2 - w / 2 - 0.06), turned: wall.at(1).x !== wall.middle.x }))
		.filter(({ at }) => !q.made.props.some((p) => far(p, at) < (p.kind === 'wall' ? 2 : 0.75) + long / 2) && !q.made.torches.some((t) => h > 1.2 && far(t, at) < long / 2 + 0.2));
	if (!free.length) return null;
	const found = free[q.roll(free.length)];
	add(q, kind, found.at, found.turned);
	return found;
}

/** Most beds a bunk room has. */
const BEDS = 4;

/** Where those who worked at night slept: beds along the walls with a rug before each, a chest and somewhere to sit. False if there is no room for a bed. */
export function bunks(q: Quarters): boolean {
	const flats = (q.made.flats ??= []);
	let beds = 0;
	for (let n = 2 + q.roll(BEDS - 1); n > 0; n--) {
		const found = take(q, 'bunk');
		if (!found) break;
		beds++;
		flats.push({ kind: 'rug', ...found.wall.at(CELL / 2 - PROPS.bunk.w - 0.62, (q.roll(5) - 2) * 0.06), turn: inward(found.wall) + Math.PI / 2 + (q.roll(9) - 4) * 0.03 });
	}
	if (!beds) return false;
	for (const kind of ['bench', 'crate'] as const) take(q, kind);
	return true;
}

/** Where the dead were washed: a slab with a hook to weigh them over one end and a drain before it, shrouds on a bench, and water. False if there is no room for a slab. */
export function washhouse(q: Quarters): boolean {
	const flats = (q.made.flats ??= []);
	let slabs = 0;
	for (let n = 1 + q.roll(2); n > 0; n--) {
		const found = take(q, 'slab');
		if (!found) break;
		slabs++;
		const { wall } = found;
		flats.push({ kind: 'drain', ...wall.at(CELL / 2 - PROPS.slab.w - 0.5), turn: 0 });
		if (slabs === 1) flats.push({ kind: 'hook', ...wall.at(CELL / 2 - PROPS.slab.w / 2 - 0.06), turn: inward(wall) });
	}
	if (!slabs) return false;
	for (const kind of ['bench', 'barrel'] as const) take(q, kind);
	return true;
}

/** What those who turned a winch left by it: spare rope to one side, somewhere to sit on the other, and a rug worn where they stood. */
export function gallery(q: Omit<Quarters, 'walls'>, f: Fixture): void {
	if (f.kind !== 'winch') return;
	const [o, side] = [out(f), q.roll(2) ? 1 : -1];
	const by = (ahead: number, along: number) => ({ x: f.x + o.x * ahead - o.z * along, z: f.z + o.z * ahead + o.x * along });
	const open = ({ x, z }: Spot) => q.made.open[(((Math.floor(z / CELL) % BLOCK) + BLOCK) % BLOCK) * BLOCK + (((Math.floor(x / CELL) % BLOCK) + BLOCK) % BLOCK)] === 1;
	const put = (kind: 'rope' | 'stool', along: number) => {
		const { w } = PROPS[kind];
		const at = by(w / 2 + 0.08, along * (WINCH.w / 2 + w / 2 + 0.1));
		const ends = [by(w / 2, along * (WINCH.w / 2 + w + 0.15)), at];
		const gates = (q.made.fixtures ?? []).filter((g) => g !== f);
		if (ends.every(open) && !q.made.props.some((p) => far(p, at) < 0.9) && !gates.some((g) => far(g, at) < 0.9)) add({ ...q, walls: [] }, kind, at);
	};
	put('rope', side);
	put('stool', -side);
	(q.made.flats ??= []).push({ kind: 'rug', ...by(WINCH.d + 0.55, 0), turn: heading(f) + Math.PI / 2 });
}
