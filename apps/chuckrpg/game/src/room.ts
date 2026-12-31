import type { Skin } from './decal';
import { BufferAttribute, BufferGeometry, CanvasTexture, DataTexture, RedFormat, Vector3 } from 'three';
import { weave } from './cloth';
import { file } from './files';
import type { Prop } from './props';
import type { Relief } from './psx';

/** A tile's side in texels. It covers four cells of a quad each way; photographed stone fills it. */
export const TILE = 256;
/** A quarter of it, which what is drawn here repeats after, and the texels to each of the pattern's own 64. */
const PART = TILE / 4;
const GRAIN = PART / 64;
/** The page's tiles, left to right. */
export const Tile = { stone: 0, brick: 1, wood: 2, steel: 3, cracked: 4, rock: 5, timber: 6, leaf: 7, clay: 8, bone: 9, book: 10, art: 11, cloth: 12 } as const;
type TileId = (typeof Tile)[keyof typeof Tile];
export const TILES = 13;
/** The photographs in the order they are baked in, by the tiles they fill, and how deep each goes, in metres. */
const Photo = [
	{ tiles: [Tile.brick, Tile.cracked] as TileId[], deep: 0.085 },
	{ tiles: [Tile.stone] as TileId[], deep: 0.035 },
	{ tiles: [Tile.rock] as TileId[], deep: 0.07 },
	{ tiles: [Tile.wood] as TileId[], deep: 0.02 },
	{ tiles: [Tile.timber] as TileId[], deep: 0.006 },
	{ tiles: [Tile.steel] as TileId[], deep: 0.003 },
];
/** How many texels of the pattern a crack runs over, each way: one cell of the level. */
const CRACKED = 128;

function noise(seed: number) {
	return () => {
		seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0;
		return seed / 2 ** 32;
	};
}

/** Where a cracked tile's crack starts and ends in each two rows, from corner to corner, so that it goes on in the next tile down and across. */
const CRACK = (() => {
	const random = noise(11);
	let x = 0;
	return Array.from({ length: CRACKED / 2 }, (_, k) => {
		const i = k * 2;
		const to = Math.min(CRACKED - 2, Math.max(0, i + (i > 4 && i < CRACKED - 6 ? Math.round((random() - 0.5) * 14) : 0)));
		const row = [Math.min(x, to), Math.max(x, to) + 2] as const;
		x = to;
		return row;
	});
})();

/** Photographed stone, as `bake/stones.mjs` leaves it: the picture, and the heights in its right half from the top left, 0 to 255. */
export interface Stones {
	picture: CanvasImageSource;
	/** One tile of the backs, covers and pages of books, as `bake/books.mjs` leaves it. */
	books: CanvasImageSource;
	height: Uint8Array;
}

export async function stones(): Promise<Stones> {
	const [picture, books] = await Promise.all(
		['stones', 'books'].map(async (name) => {
			const one = new Image();
			one.src = file(`textures/${name}.png`);
			await one.decode();
			return one;
		}),
	);
	const canvas = document.createElement('canvas');
	[canvas.width, canvas.height] = [TILE * Photo.length, TILE];
	const g = canvas.getContext('2d', { willReadFrequently: true })!;
	g.drawImage(picture, -canvas.width, 0);
	const { data } = g.getImageData(0, 0, canvas.width, TILE);
	return { picture, books, height: Uint8Array.from({ length: canvas.width * TILE }, (_, i) => data[i * 4]) };
}

export function page({ picture, books }: Stones): CanvasTexture {
	const canvas = document.createElement('canvas');
	canvas.width = TILE * TILES;
	canvas.height = TILE;
	const g = canvas.getContext('2d')!;
	const random = noise(7);
	g.imageSmoothingEnabled = false;
	const line = (tile: number, x: number, y: number, w: number, h: number, color: string) => {
		g.fillStyle = color;
		g.fillRect(tile * TILE + x * GRAIN, y * GRAIN, w * GRAIN, h * GRAIN);
	};
	const speckle = (tile: number, base: [number, number, number], rough: number) => {
		for (let y = 0; y < 64; y += 2)
			for (let x = 0; x < 64; x += 2) {
				const k = 1 + (random() - 0.5) * rough;
				line(tile, x, y, 2, 2, `rgb(${base.map((v) => Math.min(255, v * k) | 0).join()})`);
			}
	};
	speckle(Tile.leaf, [78, 98, 34], 0.7);
	speckle(Tile.clay, [104, 74, 52], 0.5);
	speckle(Tile.bone, [186, 174, 138], 0.3);
	for (const tile of [Tile.leaf, Tile.clay, Tile.bone])
		for (let i = 1; i < 16; i++) g.drawImage(canvas, tile * TILE, 0, PART, PART, tile * TILE + (i % 4) * PART, (i >> 2) * PART, PART, PART);
	// The skulls' eyes. Bones are too small to show this corner of their own.
	line(Tile.bone, 192, 0, 64, 64, '#0c0a07');
	Photo.forEach(({ tiles }, n) => tiles.forEach((tile) => g.drawImage(picture, n * TILE, 0, TILE, TILE, tile * TILE, 0, TILE, TILE)));
	g.drawImage(books, Tile.book * TILE, 0);
	weave(g, Tile.cloth * TILE, TILE, noise(23));
	// In both halves, since a wall may show either.
	for (const half of [0, CRACKED]) CRACK.forEach(([from, to], i) => line(Tile.cracked, half + from, CRACKED + i * 2, to - from, 2, '#0c0a07'));
	return new CanvasTexture(canvas);
}

/** The deepest anything in the page is sunk, in metres. */
const DEEPEST = 0.1;

/** How far below its face each texel of a tile lies, in metres, by its place from the top left. */
export function sunk(tile: TileId, x: number, y: number, height: Uint8Array): number {
	if (tile === Tile.cracked) {
		const row = CRACK[(y / GRAIN - CRACKED) >> 1];
		const along = (x / GRAIN) % CRACKED;
		if (row && along >= row[0] && along < row[1]) return DEEPEST;
	}
	const photo = Photo.findIndex((p) => p.tiles.includes(tile));
	return photo < 0 ? 0 : (1 - height[y * TILE * Photo.length + photo * TILE + x] / 255) * Photo[photo].deep;
}

/** Finds where something hangs best on a wall near a place on its tile, so far along it and so high, in metres. */
export type Seat = (along: number, y: number, lo: number, hi: number) => { along: number; y: number };
/** How far a seat may be from where it was asked for, and what is screwed on there: how wide, how high, and how far below its flame its middle is, in metres. */
const SHIFT = { along: 0.32, y: 0.16 };
export const PLATE = { w: 0.09, h: 0.24, low: 0.3 };

/** Seats on the flat of a stone that stands out, and not across a joint. `tall` is how high the tile is, in metres. */
export function seats({ height }: Stones, tall: number): Seat {
	const texel = tall / TILE;
	const deep = Float32Array.from({ length: TILE * TILE }, (_, i) => sunk(Tile.brick, i % TILE, Math.floor(i / TILE), height));
	const [w, h] = [PLATE.w, PLATE.h].map((m) => Math.ceil(m / texel / 2));
	const round = (n: number) => ((n % TILE) + TILE) % TILE;
	const known = new Float64Array(TILE * TILE).fill(-1);
	/** How badly a plate sits about a texel. Every wall has the same stones, so it is worked out once. */
	const uneven = (cx: number, cy: number) => {
		const had = known[cy * TILE + cx];
		if (had >= 0) return had;
		let [most, sum] = [0, 0];
		for (let b = -h; b <= h; b++)
			for (let a = -w; a <= w; a++) {
				const d = deep[round(cy + b) * TILE + round(cx + a)];
				sum += d;
				most = Math.max(most, d);
			}
		return (known[cy * TILE + cx] = most + (2 * sum) / ((2 * h + 1) * (2 * w + 1)));
	};
	return (along, y, lo, hi) => {
		let best = { along, y };
		let least = Infinity;
		for (let j = -Math.round(SHIFT.y / texel); j <= SHIFT.y / texel; j++)
			for (let i = -Math.round(SHIFT.along / texel); i <= SHIFT.along / texel; i++) {
				const at = along + i * texel;
				if (at < lo || at > hi) continue;
				const bad = uneven(round(Math.round(at / texel)), round(Math.round((tall - (y + j * texel - PLATE.low)) / texel))) + Math.hypot(i, j) * texel * 0.02;
				if (bad < least) [least, best] = [bad, { along: at, y: y + j * texel }];
			}
		return best;
	};
}

/** How deep the page's texels lie, laid out as `page` is. */
export function relief({ height }: Stones): Relief {
	const data = new Uint8Array(TILE * TILES * TILE);
	for (let y = 0; y < TILE; y++)
		for (let x = 0; x < TILE * TILES; x++) data[(TILE - 1 - y) * TILE * TILES + x] = Math.round((sunk(Math.floor(x / TILE) as TileId, x % TILE, y, height) / DEEPEST) * 255);
	const map = new DataTexture(data, TILE * TILES, TILE, RedFormat);
	map.needsUpdate = true;
	return { map, deepest: DEEPEST };
}

// `face` is called thousands of times a block, so it makes no vectors of its own.
const NORMAL = new Vector3();
const EDGE = new Vector3();

/** Gathers quads into one geometry, so a whole room is one draw. */
export class Builder {
	private position: number[] = [];
	private normal: number[] = [];
	private uv: number[] = [];
	private along: number[] = [];
	private rise: number[] = [];
	private index: number[] = [];
	/** How high the floor is under each corner, once any of it is not at 0. */
	private foot: number[] = [];

	/** How many corners it has so far. */
	get corners(): number {
		return this.position.length / 3;
	}

	/** A quad from `at` along `u` and `v`, cut into metre cells: a quarter of a tile each, and corners enough to light. */
	quad(at: Vector3, u: Vector3, v: Vector3, tile: TileId, cell = 1): this {
		const nu = Math.max(1, Math.round(u.length() / cell));
		const nv = Math.max(1, Math.round(v.length() / cell));
		const n = u.clone().cross(v).normalize();
		const p = new Vector3();
		const along = u.clone().multiplyScalar(4 / nu).toArray();
		const rise = v.clone().multiplyScalar(4 / nv).toArray();
		for (let i = 0; i < nu; i++)
			for (let j = 0; j < nv; j++) {
				const first = this.position.length / 3;
				for (const [a, b] of [[0, 0], [1, 0], [1, 1], [0, 1]] as const) {
					p.copy(at).addScaledVector(u, (i + a) / nu).addScaledVector(v, (j + b) / nv);
					this.position.push(p.x, p.y, p.z);
					this.normal.push(n.x, n.y, n.z);
					this.along.push(...along);
					this.rise.push(...rise);
					const inset = 0.5 / TILE;
					const share = (c: number, k: number) => inset + ((1 - 2 * inset) * ((c % 4) + k)) / 4;
					this.uv.push((tile + share(i, a)) / TILES, share(j, b));
				}
				this.index.push(first, first + 1, first + 2, first, first + 2, first + 3);
			}
		return this;
	}

	/**
	 * A flat face of three or four corners, turned to look toward `facing`. Its tile lies from `origin` along `along` and `rise`,
	 * the length of one each, so a corner may be cut off and the bricks still run true.
	 */
	face(points: Vector3[], facing: Vector3, origin: Vector3, along: Vector3, rise: Vector3, tile: TileId): this {
		const n = NORMAL.subVectors(points[1], points[0]).cross(EDGE.subVectors(points[2], points[0])).normalize();
		const seen = n.dot(facing) < 0;
		if (seen) n.negate();
		const first = this.position.length / 3;
		const inset = 0.5 / TILE;
		const share = (p: Vector3, way: Vector3) => inset + (1 - 2 * inset) * Math.min(1, Math.max(0, EDGE.subVectors(p, origin).dot(way) / way.lengthSq()));
		for (const p of points) {
			this.position.push(p.x, p.y, p.z);
			this.normal.push(n.x, n.y, n.z);
			this.along.push(along.x, along.y, along.z);
			this.rise.push(rise.x, rise.y, rise.z);
			this.uv.push((tile + share(p, along)) / TILES, share(p, rise));
		}
		for (let i = 2; i < points.length; i++) this.index.push(first, first + (seen ? i : i - 1), first + (seen ? i - 1 : i));
		return this;
	}

	box(x: number, y: number, z: number, w: number, h: number, d: number, tile: TileId, cell = 1): this {
		const X = new Vector3(w, 0, 0);
		const Y = new Vector3(0, h, 0);
		const Z = new Vector3(0, 0, d);
		const lo = new Vector3(x - w / 2, y, z - d / 2);
		const hi = lo.clone().add(X).add(Y).add(Z);
		const back = (v: Vector3) => v.clone().negate();
		this.quad(lo, Y, X, tile, cell).quad(lo, Z, Y, tile, cell).quad(lo, X, Z, tile, cell);
		return this.quad(hi, back(X), back(Y), tile, cell).quad(hi, back(Y), back(Z), tile, cell).quad(hi, back(Z), back(X), tile, cell);
	}

	/** Puts in all of another's faces, turned about its own upright and then set down at `at`. Far cheaper than making them again. */
	paste(other: Builder, at: Vector3, turn: number): this {
		const [c, s] = [Math.cos(turn), Math.sin(turn)];
		const first = this.position.length / 3;
		const turned = (from: number[], to: number[], x: number, y: number, z: number) => {
			for (let i = 0; i < from.length; i += 3) to.push(from[i] * c + from[i + 2] * s + x, from[i + 1] + y, from[i + 2] * c - from[i] * s + z);
		};
		turned(other.position, this.position, at.x, at.y, at.z);
		turned(other.normal, this.normal, 0, 0, 0);
		turned(other.along, this.along, 0, 0, 0);
		turned(other.rise, this.rise, 0, 0, 0);
		for (const c of other.uv) this.uv.push(c);
		for (const i of other.index) this.index.push(first + i);
		return this;
	}

	/** A face that lay flat as `flat`, whose tile still lies as it did, moved to `points` and rounded off by `normals`. */
	draped(flat: Vector3[], points: Vector3[], normals: Vector3[], origin: Vector3, along: Vector3, rise: Vector3, tile: TileId): void {
		const first = this.position.length / 3;
		const inset = 0.5 / TILE;
		const share = (p: Vector3, way: Vector3) => inset + (1 - 2 * inset) * Math.min(1, Math.max(0, EDGE.subVectors(p, origin).dot(way) / way.lengthSq()));
		flat.forEach((p, i) => {
			const at = points[i];
			const n = NORMAL.copy(normals[i]).normalize();
			this.position.push(at.x, at.y, at.z);
			this.normal.push(n.x, n.y, n.z);
			this.along.push(along.x, along.y, along.z);
			this.rise.push(rise.x, rise.y, rise.z);
			this.uv.push((tile + share(p, along)) / TILES, share(p, rise));
		});
		this.index.push(first, first + 1, first + 2, first, first + 2, first + 3);
	}

	/** Puts in all of another's faces, each as much higher as `rise` says where it is. Walls that stand on the floor go `deep` under it. */
	lean(other: Builder, rise: (x: number, z: number) => number, deep: number): this {
		const first = this.position.length / 3;
		const p = other.position;
		for (let i = 0; i < p.length; i += 3) this.position.push(p[i], p[i + 1] + rise(p[i], p[i + 2]) - (p[i + 1] < 1e-6 && Math.abs(other.normal[i + 1]) < 1e-6 ? deep : 0), p[i + 2]);
		for (const k of ['normal', 'along', 'rise', 'uv'] as const) for (const n of other[k]) this[k].push(n);
		const { index } = other;
		for (let t = 0; t < index.length; t += 3) {
			const on = [index[t] * 3, index[t + 1] * 3, index[t + 2] * 3];
			const [x, z] = [0, 2].map((k) => (p[on[0] + k] + p[on[1] + k] + p[on[2] + k]) / 3);
			const steep = (rise(x, z + 0.01) - rise(x, z - 0.01)) / 0.02;
			for (const i of on) {
				const at = first * 3 + i;
				const n = NORMAL.set(other.normal[i], other.normal[i + 1], other.normal[i + 2] - steep * other.normal[i + 1]).normalize();
				[this.normal[at], this.normal[at + 1], this.normal[at + 2]] = [n.x, n.y, n.z];
				this.along[at + 1] = other.along[i + 1] + steep * other.along[i + 2];
				this.rise[at + 1] = other.rise[i + 1] + steep * other.rise[i + 2];
			}
		}
		for (const i of index) this.index.push(first + i);
		for (let i = 0; i < p.length; i += 3) this.foot[first + i / 3] = rise(p[i], p[i + 2]);
		return this;
	}

	build(): BufferGeometry {
		const g = new BufferGeometry();
		g.setAttribute('position', new BufferAttribute(new Float32Array(this.position), 3));
		g.setAttribute('normal', new BufferAttribute(new Float32Array(this.normal), 3));
		g.setAttribute('uv', new BufferAttribute(new Float32Array(this.uv), 2));
		// The way and the length one tile runs, across and up.
		g.setAttribute('aAlong', new BufferAttribute(new Float32Array(this.along), 3));
		g.setAttribute('aRise', new BufferAttribute(new Float32Array(this.rise), 3));
		if (this.foot.length) g.setAttribute('aFoot', new BufferAttribute(Float32Array.from({ length: this.position.length / 3 }, (_, i) => this.foot[i] ?? 0), 1));
		g.setIndex(this.index);
		return g;
	}
}

export interface Solid {
	x: number;
	z: number;
	w: number;
	d: number;
	h: number;
}

export const HALF = 7;
export const HIGH = 3.4;
/** A great hall's ceiling, as high as one tile. */
export const GRAND = 4.8;
export const PILLARS: Solid[] = [-3, 3].flatMap((x) => [-3, 3].map((z) => ({ x, z, w: 0.8, d: 0.8, h: HIGH })));
// Flush with the walls and each other: collide() cannot settle a walker in a gap narrower than they are.
const CRATES: Solid[] = [
	{ x: -6.5, z: -6.5, w: 1, d: 1, h: 1 },
	{ x: -5.6, z: -6.6, w: 0.8, d: 0.8, h: 0.8 },
];
export const SOLIDS = [...PILLARS, ...CRATES];

export function room(): BufferGeometry {
	const b = new Builder();
	const span = HALF * 2;
	const v = (x: number, y: number, z: number) => new Vector3(x, y, z);
	b.quad(v(-HALF, 0, HALF), v(span, 0, 0), v(0, 0, -span), Tile.stone);
	b.quad(v(-HALF, HIGH, -HALF), v(span, 0, 0), v(0, 0, span), Tile.wood);
	b.quad(v(-HALF, 0, -HALF), v(span, 0, 0), v(0, HIGH, 0), Tile.brick);
	b.quad(v(HALF, 0, HALF), v(-span, 0, 0), v(0, HIGH, 0), Tile.brick);
	b.quad(v(-HALF, 0, HALF), v(0, 0, -span), v(0, HIGH, 0), Tile.brick);
	b.quad(v(HALF, 0, -HALF), v(0, 0, span), v(0, HIGH, 0), Tile.brick);
	for (const p of PILLARS) b.box(p.x, 0, p.z, p.w, HIGH, p.d, Tile.stone, 0.8);
	for (const c of CRATES) b.box(c.x, 0, c.z, c.w, c.h, c.d, Tile.wood);
	return b.build();
}

/** What feet at height `y` stand on or would fall to. */
export function ground(at: { x: number; z: number }, r: number, y: number): number {
	return SOLIDS.reduce((top, s) => (s.h <= y && Math.abs(at.x - s.x) < s.w / 2 + r && Math.abs(at.z - s.z) < s.d / 2 + r ? Math.max(top, s.h) : top), 0);
}

/** Moves a circle of `r`, its feet at height `y`, out of every solid it is not above and back inside the walls. */
export function collide(at: { x: number; z: number }, r: number, y = 0): void {
	for (const s of SOLIDS) {
		if (y >= s.h) continue;
		const dx = at.x - s.x;
		const dz = at.z - s.z;
		const px = s.w / 2 + r - Math.abs(dx);
		const pz = s.d / 2 + r - Math.abs(dz);
		if (px <= 0 || pz <= 0) continue;
		if (px < pz) at.x += Math.sign(dx || 1) * px;
		else at.z += Math.sign(dz || 1) * pz;
	}
	at.x = Math.min(HALF - r, Math.max(r - HALF, at.x));
	at.z = Math.min(HALF - r, Math.max(r - HALF, at.z));
}

/** Where something in flight lands: the face's normal, and the corners it lies between. */
export interface Face {
	at: Vector3;
	normal: Vector3;
	lo: Vector3;
	hi: Vector3;
	/** What has that face, if it can be broken. */
	of?: Prop;
	/** Whether it is of iron bars. */
	iron?: boolean;
	/** What a stain on it is cut out of, where that is not the level. */
	skin?: Skin;
	/** Whether it is the open ground or a rock on it, whose blood is drawn with them. */
	soft?: boolean;
}
/** A level's first face on the way between two points, or null. */
export type Struck = (from: Vector3, to: Vector3) => Face | null;

const SHELL = { lo: new Vector3(-HALF, 0, -HALF), hi: new Vector3(HALF, HIGH, HALF) };
const BOXES = SOLIDS.map((s) => ({ lo: new Vector3(s.x - s.w / 2, 0, s.z - s.d / 2), hi: new Vector3(s.x + s.w / 2, s.h, s.z + s.d / 2) }));

export const struck: Struck = (from, to) => {
	const way = to.clone().sub(from);
	let first = Infinity;
	let axis = 0;
	let on = SHELL;
	for (let k = 0; k < 3; k++) {
		const d = way.getComponent(k);
		if (!d) continue;
		const t = ((d > 0 ? SHELL.hi : SHELL.lo).getComponent(k) - from.getComponent(k)) / d;
		if (t < first) [first, axis] = [t, k];
	}
	for (const box of BOXES) {
		let [enter, leave, side] = [-Infinity, Infinity, 0];
		for (let k = 0; k < 3; k++) {
			const d = way.getComponent(k) || 1e-9;
			const a = (box.lo.getComponent(k) - from.getComponent(k)) / d;
			const b = (box.hi.getComponent(k) - from.getComponent(k)) / d;
			if (Math.min(a, b) > enter) [enter, side] = [Math.min(a, b), k];
			leave = Math.min(leave, Math.max(a, b));
		}
		if (enter >= 0 && enter < leave && enter < first) [first, axis, on] = [enter, side, box];
	}
	if (first > 1) return null;
	const normal = new Vector3().setComponent(axis, way.getComponent(axis) > 0 ? -1 : 1);
	const at = from.clone().addScaledVector(way, Math.max(0, first));
	const plane = ((normal.getComponent(axis) > 0) === (on === SHELL) ? on.lo : on.hi).getComponent(axis);
	return { at: at.setComponent(axis, plane), normal, lo: on.lo.clone().setComponent(axis, plane), hi: on.hi.clone().setComponent(axis, plane) };
};
