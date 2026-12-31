import { Matrix4, Vector3, type BufferGeometry } from 'three';
import { dice } from './dungeon';
import { Builder, TILE, Tile } from './room';

/** Where things are on the books' tile, in texels, as `bake/books.mjs` lays them: two rows of spines, then covers, then the edges of pages. */
const HIGH = 96;
const LOW = 64;
const COVER = 48;
const COVERS = 5;
/** Each book: how many texels wide its spine is, its width, thickness and height in the set they are from, and its cover. */
const ROWS = [
	[[20, 2.15, 0.55, 3.17, 1], [22, 2.3, 0.22, 3.25, 1], [20, 2.07, 0.47, 3.3, 0], [18, 2.19, 0.39, 2.8, 0], [14, 2.17, 0.39, 3.7, 0], [9, 2.52, 0.27, 3.46, 3], [19, 2.25, 0.67, 3.33, 0], [9, 2.33, 0.39, 3.25, 0], [22, 2.55, 0.39, 3.55, 0], [12, 2.64, 0.39, 3.8, 0], [12, 2.62, 0.39, 3.79, 4], [8, 2.76, 0.21, 4.33, 2]],
	[[8, 2.61, 0.21, 3.54, 0], [13, 2.47, 0.22, 3.44, 2], [12, 2.58, 0.22, 3.59, 4], [21, 2.38, 0.63, 3.35, 4], [32, 2.24, 0.64, 3.29, 0], [14, 2.38, 0.39, 3.68, 1], [31, 1.99, 0.51, 2.84, 4], [18, 2.79, 0.59, 4.04, 3], [13, 2.68, 0.61, 3.97, 2], [13, 2.2, 0.19, 3.24, 0], [9, 2.41, 0.22, 3.36, 0], [8, 2.27, 0.12, 3.29, 1]],
];
/** The set's units in metres. These are stouter than it has them. */
const UNIT = 0.085;
const STOUT = 1.45;

type Rect = readonly [x: number, y: number, w: number, h: number];
interface Tome {
	w: number;
	t: number;
	h: number;
	spine: Rect;
	cover: Rect;
}
export const TOMES: Tome[] = ROWS.flatMap((row, r) => {
	let x = 0;
	return row.map(([wide, w, t, h, cover]): Tome => {
		const spine = [x, r * HIGH, wide, HIGH] as const;
		x += wide;
		return { w: w * UNIT, t: t * UNIT * STOUT, h: h * UNIT, spine, cover: [cover * COVER, HIGH * 2, COVER, LOW] };
	});
});
const PAGES: Rect = [COVERS * COVER, HIGH * 2, TILE - COVERS * COVER, LOW];

/** The back of a book from one board round to the other: how far from its furthest, in metres, and how far through, 0 to 1. The last is where the picture of it has that. */
const ROUND = [[0.0113, 0, 0], [0.006, 0, 0.1], [0.003, 0.1, 0.2], [0, 0.5, 0.5], [0.003, 0.9, 0.8], [0.006, 1, 0.9], [0.0113, 1, 1]];
/** How thick a board is, as a share of a book, and how far in from its edge the pages end, in metres. */
const BOARD = 0.1;
const INSET = 0.0035;

/** A face from `at` along `u` and `v`, with part of the books' tile on it. */
function patch(b: Builder, m: Matrix4, facing: Vector3, at: Vector3, u: Vector3, v: Vector3, [x, y, w, h]: Rect): void {
	const points = [at, at.clone().add(u), at.clone().add(u).add(v), at.clone().add(v)].map((p) => p.applyMatrix4(m));
	const [along, rise] = [u, v].map((k) => k.clone().transformDirection(m).multiplyScalar(k.length()));
	along.multiplyScalar(TILE / w);
	rise.multiplyScalar(TILE / h);
	const from = points[0].clone().addScaledVector(along, -x / TILE).addScaledVector(rise, (y + h) / TILE - 1);
	b.face(points, facing.clone().transformDirection(m), from, along, rise, Tile.book);
}

const v = (x: number, y: number, z: number) => new Vector3(x, y, z);

/** A book: from the furthest of its back along +x, from one board to the other along +y, and up +z. */
function tome(b: Builder, { w, t, h, spine, cover }: Tome, m: Matrix4): void {
	const [edge, up] = [ROUND[0][0], v(0, 0, h)];
	for (let i = 0; i + 1 < ROUND.length; i++) {
		const [[x0, y0, s0], [x1, y1, s1]] = [ROUND[i], ROUND[i + 1]];
		const across = v(x1 - x0, (y1 - y0) * t, 0);
		patch(b, m, v(-across.y - 1e-4, across.x, 0), v(x0, y0 * t, 0), across, up, [spine[0] + s0 * spine[2], spine[1], (s1 - s0) * spine[2], spine[3]]);
	}
	const [cx, cy, cw, ch] = cover;
	const thin = BOARD * t;
	for (const side of [0, 1]) {
		const y = side ? t - thin : 0;
		patch(b, m, v(0, side ? 1 : -1, 0), v(edge, side * t, 0), v(w - edge, 0, 0), up, cover);
		patch(b, m, v(1, 0, 0), v(w, y, 0), v(0, thin, 0), up, [cx + cw - 2, cy, 2, ch]);
		for (const z of [0, h]) patch(b, m, v(0, 0, z ? 1 : -1), v(0.004, y, z), v(w - 0.004, 0, 0), v(0, thin, 0), [cx, cy, cw, 2]);
	}
	const [px, py, pw, ph] = PAGES;
	for (const z of [INSET, h - INSET]) patch(b, m, v(0, 0, z > INSET ? 1 : -1), v(0.002, thin, z), v(0, t - thin * 2, 0), v(w - INSET - 0.002, 0, 0), [px, py, pw, ph]);
	patch(b, m, v(1, 0, 0), v(w - INSET, thin, INSET), v(0, t - thin * 2, 0), v(0, 0, h - INSET * 2), [px, py, pw, ph]);
}

/** A book as a plain block about its middle, standing as on a shelf, to fall when that breaks. */
export function block({ w, t, h, spine, cover }: Tome): { shape: BufferGeometry; half: Vector3 } {
	const b = new Builder();
	const m = standing(-t / 2, -h / 2, w / 2);
	patch(b, m, v(-1, 0, 0), v(0, 0, 0), v(0, t, 0), v(0, 0, h), spine);
	patch(b, m, v(1, 0, 0), v(w, 0, 0), v(0, t, 0), v(0, 0, h), PAGES);
	for (const y of [0, t]) patch(b, m, v(0, y ? 1 : -1, 0), v(0, y, 0), v(w, 0, 0), v(0, 0, h), cover);
	for (const z of [0, h]) patch(b, m, v(0, 0, z ? 1 : -1), v(0, 0, z), v(0, t, 0), v(w, 0, 0), PAGES);
	return { shape: b.build(), half: new Vector3(t / 2, h / 2, w / 2) };
}

/** Has a book stand with its back to +z, its left foot there, leaning so far to the left. */
const standing = (x: number, y: number, z: number, lean = 0) => new Matrix4().makeTranslation(x, y, z).multiply(new Matrix4().makeRotationZ(lean)).multiply(new Matrix4().makeBasis(v(0, 0, -1), v(1, 0, 0), v(0, 1, 0)));
/** Has it lie on its side, its back to +z still. */
const lying = (x: number, y: number, z: number) => new Matrix4().makeBasis(v(0, 0, -1), v(0, 1, 0), v(1, 0, 0)).setPosition(x, y, z);

export interface Placed {
	tome: Tome;
	at: Matrix4;
}

/** Fills a shelf's boards, each from `lo` to `hi`, with books that stand, lean on others and lie in piles. What is `free` is kept clear. */
export function fill(seed: number, boards: number[], [lo, hi]: [number, number], front: number, free: { x: number; y: number; r: number }[]): Placed[] {
	const roll = dice(seed);
	const out: Placed[] = [];
	for (const y of boards) {
		const clear = (from: number, to: number) => free.every((f) => y !== f.y || to < f.x - f.r || from > f.x + f.r);
		const z = () => front - roll(4) * 0.006;
		/** The height of the book that another could lean on. */
		let by = 0;
		for (let x = lo; x < hi; ) {
			const does = roll(16);
			if (does === 0) {
				const pile = Array.from({ length: 2 + roll(3) }, () => TOMES[roll(TOMES.length)]).sort((a, b) => b.h - a.h);
				const long = pile[0].h;
				if (x + long < hi && clear(x, x + long)) {
					let up = y;
					for (const tome of pile) {
						out.push({ tome, at: lying(x + (roll(5) / 4) * (long - tome.h), up, z()) });
						up += tome.t + 0.0005;
					}
					x += long + 0.006;
					by = 0;
					continue;
				}
			}
			if (does === 1) {
				x += 0.05 + roll(5) * 0.02;
				by = 0;
				continue;
			}
			const tome = TOMES[roll(TOMES.length)];
			const lean = does < 4 && by > tome.h ? 0.1 + roll(4) * 0.04 : 0;
			const foot = x + Math.sin(lean) * tome.h;
			const end = foot + tome.t * Math.cos(lean);
			if (end > hi) break;
			if (clear(x, end)) {
				out.push({ tome, at: standing(foot, y, z(), lean) });
				by = lean ? 0 : tome.h;
			} else by = 0;
			x = end + 0.001 + (lean ? 0.004 : 0);
		}
	}
	return out;
}

export function shelve(b: Builder, books: Placed[]): Builder {
	for (const { tome: one, at } of books) tome(b, one, at);
	return b;
}
