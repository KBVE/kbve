import { Vector3 } from 'three';
import { BLOCK, CELL, dice, type Spot } from './dungeon';
import type { Beside } from './furnish';
import { lathe } from './lathe';
import { chance } from './masonry';
import { haven, mix } from './modules';
import { type Block, type Prop, type PropKind, PROPS } from './props';
import { Builder, HIGH, Tile } from './room';

/** What a room of the works is for. One is as likely as it is often here. */
const PURPOSES = ['dipping', 'dipping', 'pouring', 'pouring', 'store'] as const;
/** How much larger a great candle is than a common one, which is what its wax is shaded as. */
export const GREAT = 8;
const WICK = 0.008;
const LONG = PROPS.taper.h / GREAT;
/** How much larger one is whose flame is at `y`. */
export const grown = (y: number): number => y / (LONG + WICK);
/** How high the flame of one is over the floor, in metres. */
export const flame = (kind: 'taper' | 'trunk'): number => PROPS[kind].h * (1 + WICK / LONG);
/** How many as large as trees a hall has at most. */
const TREES = 4;

/** Stands candles as large as trees along the walls of a great hall. */
export function grove(roll: (n: number) => number, walls: Spot[], made: Block): void {
	const apart = (p: Spot, q: Spot) => Math.hypot(p.x - q.x, p.z - q.z);
	for (let n = 0; n < TREES; n++) {
		const free = walls.filter((at) => ![...made.props, ...made.hall!.nests, ...made.heaps].some((p) => apart(p, at) < ('kind' in p && p.kind === 'trunk' ? 4 : 1.8)) && !made.torches.some((t) => apart(t, at) < 1.5));
		if (!free.length) return;
		const { x, z } = free[roll(free.length)];
		made.props.push({ id: `${made.hall!.id},${made.props.length}`, kind: 'trunk', x, z });
		made.torches.push({ x, z, y: flame('trunk'), wax: true });
	}
}

/** Sets a block's rooms to work: racks hung with candles, vats of tallow, and candles as tall as a man, all of them lit. */
export function render(seed: number, bx: number, bz: number, against: Beside[], made: Block): void {
	const roll = dice(mix(seed, bx, bz, 26));
	const put = (kind: PropKind, at: Spot, turned?: boolean) => made.props.push({ id: `${bx},${bz},${made.props.length}`, kind, ...at, ...(turned === undefined ? {} : { turned }) });
	const start = haven(seed, bx, bz, made);
	const same = (a: Spot, b: Spot | null) => a.x === b?.x && a.z === b.z;
	const altar = made.props.find((p) => p.kind === 'altar');
	for (const room of new Set(against.map((a) => a.room))) {
		const walls = against.filter((a) => a.room === room && a.clear && !same(a.middle, start) && !made.foes.some((f) => same(a.middle, f)));
		if (altar && walls.some((a) => Math.hypot(a.middle.x - altar.x, a.middle.z - altar.z) < CELL / 2)) continue;
		const purpose = PURPOSES[roll(PURPOSES.length)];
		const stand = (kind: PropKind, many: number) => {
			for (let n = 0; n < many; n++) {
				const half = (PROPS[kind].long ?? PROPS[kind].w) / 2;
				const free = walls
					.map((wall) => ({ at: wall.at(CELL / 2 - PROPS[kind].w / 2 - 0.1), turned: wall.at(1).x !== wall.middle.x }))
					.filter(({ at }) => ![...made.props, ...made.heaps].some((p) => Math.hypot(p.x - at.x, p.z - at.z) < ('kind' in p && p.kind === 'wall' ? 2 : 1) + half))
					// What is tall would hide a torch.
					.filter(({ at }) => PROPS[kind].h < 1.5 || !made.torches.some((t) => Math.hypot(t.x - at.x, t.z - at.z) < 1));
				if (!free.length) return;
				const { at, turned } = free[roll(free.length)];
				put(kind, at, PROPS[kind].long ? turned : undefined);
			}
		};
		if (purpose === 'dipping') {
			stand('vat', 1);
			stand('rack', 2 + roll(3));
		} else if (purpose === 'pouring') {
			stand('taper', 1 + roll(2));
			stand('vat', 1 + roll(2));
			stand('table', 1);
		} else {
			stand('crate', 1 + roll(2));
			stand('barrel', 1 + roll(3));
			stand('rack', 1);
		}
	}
	for (const p of made.props) if (p.kind === 'taper') made.torches.push({ x: p.x, z: p.z, y: flame('taper'), wax: true });
}

const v = (x: number, y: number, z: number) => new Vector3(x, y, z);
const WAX = Tile.bone;

/** A great candle in the size of a common one, from its flame at the origin down, with what has run down it. */
export function taper(k: number): Builder {
	const long = LONG;
	const foot = -WICK - long;
	const roll = (n: number) => chance(k * 16 + n, 5, 82);
	const b = lathe(new Builder(), { outline: [[0.04, 0], [0.037, 0.02], [0.031, 0.05], [0.03, long * 0.55], [0.032, long - 0.03], [0.029, long - 0.008], [0.02, long - 0.002], [0, long - 0.012]].map(([r, y]) => [r, y + foot]), round: 10, tile: WAX });
	for (let i = 0; i < 11; i++) {
		const [turn, run] = [(i + roll(i) * 0.7) / 11, long * (0.25 + 0.7 * roll(i + 20))];
		const drop = lathe(new Builder(), { outline: [[0, -run], [0.0085, -run + 0.01], [0.0055, -run * 0.6], [0.0075, 0], [0, 0.005]], round: 5, tile: WAX });
		b.paste(drop, v(Math.cos(turn * Math.PI * 2) * 0.03, -WICK - 0.006, Math.sin(turn * Math.PI * 2) * 0.03), turn * 7);
	}
	return b.box(0, -0.016, 0, 0.004, 0.018, 0.004, Tile.timber);
}

/** Wax that has set flat round `at`. Its picture is taken from where the page has no black. */
function pool(b: Builder, at: Vector3, r: number, round: number): void {
	const rim = Array.from({ length: round }, (_, k) => {
		const out = round === 14 ? r : r * (0.8 + 0.2 * chance(k, at.x, 87));
		return at.clone().add(v(Math.cos((k / round) * Math.PI * 2) * out, 0, Math.sin((k / round) * Math.PI * 2) * out));
	});
	b.face(rim, v(0, 1, 0), v(at.x - r - 0.5, at.y, at.z - r - 0.5), v(4.8, 0, 0), v(0, 0, 4.8), WAX);
}

/** A tub of staves and hoops, full of tallow that has set over its edge here and there. */
export function vat(): Builder {
	const { w, h } = PROPS.vat;
	const r = w / 2;
	const b = lathe(new Builder(), { outline: [[r - 0.05, 0], [r, h], [r - 0.06, h], [r - 0.07, h - 0.12]], round: 14, tile: Tile.wood, staves: true });
	for (const y of [0.12, h - 0.2]) lathe(b, { outline: [[r - 0.05 + (0.05 * y) / h - 0.01, y], [r - 0.034 + (0.05 * y) / h, y], [r - 0.034 + (0.05 * (y + 0.06)) / h, y + 0.06], [r - 0.06 + (0.05 * y) / h, y + 0.06]], round: 14, tile: Tile.steel });
	pool(b, v(0, h - 0.08, 0), r - 0.065, 14);
	for (let i = 0; i < 6; i++) {
		const [turn, run] = [(i + chance(i, 3, 83) * 0.8) / 6, 0.15 + 0.4 * chance(i, 4, 83)];
		const drop = lathe(new Builder(), { outline: [[0, -run], [0.045, -run + 0.05], [0.03, -run * 0.5], [0.06, 0], [0, 0.03]], round: 5, tile: WAX });
		b.paste(drop, v(Math.cos(turn * Math.PI * 2) * (r - 0.015), h, Math.sin(turn * Math.PI * 2) * (r - 0.015)), turn * 9);
	}
	return b;
}

/** Where candles hang on a rack, by how far along it, how high and how far out. */
export const HUNG = [1.52, 0.88].flatMap((y) => Array.from({ length: 7 }, (_, i) => ({ x: (i - 3) * 0.16, y, z: 0 })));
/** How long one of those is, and how thick. */
export const DIPPED = { long: 0.42, r: 0.032 };

/** A frame of posts and rails, with candles hung from both rails to set. */
export function rack(): Builder {
	const { w, long = 1, h } = PROPS.rack;
	const b = new Builder();
	for (const end of [-1, 1]) {
		b.box((end * (long - 0.07)) / 2, 0, 0, 0.07, h, 0.07, Tile.timber).box((end * (long - 0.07)) / 2, 0, 0, 0.08, 0.08, w, Tile.timber);
	}
	for (const y of [0.9, 1.54]) b.box(0, y, 0, long, 0.05, 0.05, Tile.timber);
	const { long: l, r } = DIPPED;
	const one = lathe(new Builder(), { outline: [[0, -l], [r, -l + 0.02], [r * 0.8, -0.05], [0.006, 0], [0.004, 0.03]], round: 6, tile: WAX });
	for (const { x, y, z } of HUNG) b.paste(one, v(x, y, z), x * 20);
	return b;
}

/** A few curtains of wax as they have run down a wall from the origin, seen from +z. */
const CURTAINS = Array.from({ length: 4 }, (_, k) => {
	const b = new Builder();
	for (let i = 0; i < 9; i++) {
		const roll = (n: number) => chance(k * 16 + i, n, 84);
		const [x, run, r] = [(i - 4) * 0.2 + (roll(0) - 0.5) * 0.12, 0.25 + 1.5 * roll(1) ** 2, 0.045 + 0.05 * roll(2)];
		b.paste(lathe(new Builder(), { outline: [[0, -run], [r * 0.95, -run + 0.06], [r * 0.6, -run * 0.6], [r * 1.5, -0.04], [0, 0.1]], round: 6, tile: WAX }), v(x, 0, 0), roll(3) * 6);
	}
	return b;
});
/** One cell of wall in how many has one, how far down it begins, in metres, and how far out it is, in cells. */
const OUT = 0.465;
const RUNS = 4;
const BEGINS = 0.12;

/** What wax has run down a block's walls, and what has set on the floor round its great candles. */
export function* spill(b: Builder, block: Pick<Block, 'open' | 'tall' | 'torches'> & { props: Prop[] }, x0: number, z0: number, bare: (x: number, z: number) => boolean): Generator<void> {
	for (const { kind, x, z } of block.props) if (kind === 'taper' || kind === 'trunk') pool(b, v(x, 0.012, z), PROPS[kind].w * 1.05, 11);
	const open = (x: number, z: number) => x >= 0 && z >= 0 && x < BLOCK && z < BLOCK && block.open[z * BLOCK + x] === 1;
	for (let z = 1; z < BLOCK - 1; z++) {
		yield;
		for (let x = 1; x < BLOCK - 1; x++) {
			if (!open(x, z) || block.tall[z * BLOCK + x] || !bare(x0 + x, z0 + z)) continue;
			[[0, -1], [1, 0], [0, 1], [-1, 0]].forEach(([dx, dz], s) => {
				if (open(x + dx, z + dz) || chance(x0 + x, z0 + z, 85 + s) * RUNS >= 1) return;
				const at = v((x0 + x + 0.5 + dx * OUT) * CELL, HIGH - BEGINS, (z0 + z + 0.5 + dz * OUT) * CELL);
				b.paste(CURTAINS[Math.floor(chance(x0 + x, z0 + z, 89 + s) * CURTAINS.length)], at, Math.atan2(-dx, -dz));
			});
		}
	}
}
