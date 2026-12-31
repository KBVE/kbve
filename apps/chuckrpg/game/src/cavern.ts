import { Vector3 } from 'three';
import { BLOCK, CELL, type Cells } from './dungeon';
import { lathe } from './lathe';
import { chance, rubble, strew, type Litter } from './masonry';
import { LID, SHELF } from './hollow';
import { Builder, HIGH, Tile } from './room';
import { floorOf } from './stairs';

/** How many faces a cell's side is cut into, and so how long each is, in metres. */
const CUTS = 3;
const STEP = CELL / CUTS;
const TILE = CELL * 2;
/** How far a wall comes out into the way and goes back into the rock at most, in metres: no further back than a torch hangs out from it. */
const ROUGH = { out: 0.19, back: 0.13 };
/** How much further out it leans over head height, and how far it is rounded off where it turns a corner into the rock and out of it. */
const LEANS = 0.4;
const ROUND = { in: 0.32, out: 0.55 };
/** Over what heights the rock goes from as the floor has it to as the ceiling has it, and where a cavern's walls begin to lean, in metres. */
const MEETS = [2, HIGH];
const AWAY = LID * 0.65;
/** How far down the floor is worn, and how far below a built ceiling and over it the rock is, in metres. */
const WORN = [0.01, 0.09];
const VAULT = [-0.75, 0.9];
/** How far from where stairs open the rock is as square as they are, in metres. */
const SQUARE = CELL * 1.2;
/** One cell in how many has something hanging from its ceiling. */
const HUNG = 3;

/** Whether a cell is of a level that was never built. */
export const wild: Cells = (x) => floorOf(Math.floor(x / BLOCK)).cave;

const smooth = (a: number, b: number, v: number) => {
	const t = Math.min(1, Math.max(0, (v - a) / (b - a)));
	return t * t * (3 - 2 * t);
};

function speck(x: number, y: number, z: number): number {
	let h = Math.imul(x, 0x9e3779b1) ^ Math.imul(y, 0x85ebca6b) ^ Math.imul(z, 0xc2b2ae35);
	h = Math.imul(h ^ (h >>> 15), 0x2c1b3c6d);
	h = Math.imul(h ^ (h >>> 12), 0x297a2d39);
	return ((h ^ (h >>> 15)) >>> 0) / 2 ** 32;
}

/** Noise that belongs to a place, 0 to 1, as large as a metre. */
function murk(x: number, y: number, z: number): number {
	const [i, j, k] = [Math.floor(x), Math.floor(y), Math.floor(z)];
	const [u, v, w] = [smooth(0, 1, x - i), smooth(0, 1, y - j), smooth(0, 1, z - k)];
	let sum = 0;
	for (let n = 0; n < 8; n++) {
		const [a, b, c] = [n & 1, (n >> 1) & 1, n >> 2];
		sum += speck(i + a, j + b, k + c) * (a ? u : 1 - u) * (b ? v : 1 - v) * (c ? w : 1 - w);
	}
	return sum;
}

/** Where the rock of a cave is, beside the flat faces of the cells it is laid out in. It goes by place alone, so faces that meet stay met. */
export class Rock {
	/** `built` is whether a cell was built, as stairs are, and `about` whether any of a block were; `bed` how high a cell's floor is at a z, `lid` its ceiling, and `dip` how far down a place is worn by water. */
	constructor(private readonly open: Cells, readonly built: Cells = () => false, private readonly about: Cells = () => false, private readonly bed: (x: number, z: number, at: number) => number = () => 0, private readonly lid: (x: number, z: number) => number = () => HIGH, readonly dip: (x: number, z: number) => number = () => 0) {}

	/** How square it is kept for what is built near here, 0 to 1. */
	private wild(x: number, z: number): number {
		const [cx, cz] = [Math.floor(x / CELL), Math.floor(z / CELL)];
		// None is so near the edge of its block that it is felt beyond.
		if (!this.about(Math.floor(cx / BLOCK), Math.floor(cz / BLOCK))) return 1;
		let least = Infinity;
		for (let dz = -2; dz <= 2; dz++)
			for (let dx = -2; dx <= 2; dx++) {
				if (!this.built(cx + dx, cz + dz)) continue;
				const gap = (v: number, c: number) => Math.max(0, c * CELL - v, v - (c + 1) * CELL);
				least = Math.min(least, Math.hypot(gap(x, cx + dx), gap(z, cz + dz)));
			}
		return smooth(0, SQUARE, least);
	}

	/** How far the ceiling is from where a built one would be. */
	private over(x: number, z: number): number {
		const n = murk(x * 0.32 + 5, 3, z * 0.32) * 0.75 + murk(x * 0.9, 9, z * 0.9 + 5) * 0.25;
		return VAULT[0] + (VAULT[1] - VAULT[0]) * smooth(0.15, 0.85, n);
	}

	ceiling(x: number, z: number): number {
		return this.over(x, z) * this.wild(x, z);
	}

	/** The way into the rock from a place on a wall, and how far round a corner that is, below 0 for one that stands out: or null where there is no wall. */
	private into(x: number, y: number, z: number): { x: number; z: number; turn: number } | null {
		const free = (cx: number, cz: number) => {
			if (!this.open(cx, cz)) return false;
			// What a shelf stands on is as good as a wall, up to its edge.
			const floor = this.built(cx, cz) ? 0 : this.bed(cx, cz, z);
			return floor < 0.05 || floor < y - 0.3;
		};
		const at = (dx: number, dz: number) => (free(Math.floor(x / CELL + dx), Math.floor(z / CELL + dz)) ? 1 : 0);
		const round = [at(-1e-4, -1e-4), at(1e-4, -1e-4), at(-1e-4, 1e-4), at(1e-4, 1e-4)];
		const sum = round.reduce((a, b) => a + b, 0);
		if (!sum || sum === 4) return null;
		// Between the middles of the four cells about it.
		const [i, k] = [Math.floor(x / CELL - 0.5), Math.floor(z / CELL - 0.5)];
		const [u, v] = [x / CELL - 0.5 - i, z / CELL - 0.5 - k];
		const [a, b, c, d] = [free(i, k), free(i + 1, k), free(i, k + 1), free(i + 1, k + 1)].map(Number);
		const gx = (b - a) * (1 - v) + (d - c) * v;
		const gz = (c - a) * (1 - u) + (d - b) * u;
		const much = Math.hypot(gx, gz);
		if (much < 1e-6) return null;
		const f = (a * (1 - u) + b * u) * (1 - v) + (c * (1 - u) + d * u) * v;
		return { x: -gx / much, z: -gz / much, turn: (0.5 - f) * 4 };
	}

	/** How far a place on a wall, the floor or the ceiling is moved. */
	shift(x: number, y: number, z: number, to = new Vector3()): Vector3 {
		const wild = this.wild(x, z);
		to.set(0, 0, 0);
		if (!wild) return to;
		const high = smooth(MEETS[0], MEETS[1], y);
		const down = WORN[0] + (WORN[1] - WORN[0]) * murk(x * 0.7, 1, z * 0.7);
		to.y = wild * (high * this.over(x, z) - (1 - high) * down) - this.dip(x, z) * (1 - smooth(0, SHELF * 0.7, y));
		const wall = this.into(x, y, z);
		if (!wall) return to;
		const n = smooth(0.2, 0.8, murk(x * 0.75, y * 0.9, z * 0.75) * 0.65 + murk(x * 1.9 + 7, y * 2.1, z * 1.9) * 0.35);
		const tall = [-1e-4, 1e-4].some((dx) => [-1e-4, 1e-4].some((dz) => this.lid(Math.floor(x / CELL + dx), Math.floor(z / CELL + dz)) === LID));
		const far = ROUGH.back - (ROUGH.back + ROUGH.out) * n - LEANS * (tall ? smooth(AWAY, LID, y) : smooth(2.1, HIGH, y)) - wall.turn * (wall.turn > 0 ? ROUND.in : ROUND.out);
		to.x = wall.x * far * wild;
		to.z = wall.z * far * wild;
		return to;
	}
}

interface Corner {
	at: Vector3;
	normal: Vector3;
}
interface Face {
	corners: Corner[];
	flat: Vector3[];
	lie: readonly [Vector3, Vector3, Vector3];
}

const v = (x: number, y: number, z: number) => new Vector3(x, y, z);
const SIDES = [[0, -1], [1, 0], [0, 1], [-1, 0]].map(([x, z]) => ({ d: v(x, 0, z), u: v(-z, 0, x) }));

/** The rock round the cells of a block that were not built, and what has grown from it, a row of cells at a time. `lid` is how high each has its ceiling, and `bed` its floor at a z. */
export function* hewn(b: Builder, rock: Rock, open: Cells, taken: Cells, x0: number, z0: number, n: number, lid: (x: number, z: number) => number, bed: (x: number, z: number, at: number) => number, bones: Litter, ferns: Litter): Generator<void, void> {
	const shut: Cells = (x, z) => !open(x, z);
	const corners = new Map<string, Corner>();
	const rows: Face[][] = [];
	const [e, f, g] = [v(0, 0, 0), v(0, 0, 0), v(0, 0, 0)];
	// What is walked on is lit apart from what rises from it, or the foot of every wall would look round.
	const corner = (p: Vector3, floor: boolean): Corner => {
		const k = `${floor ? 'f' : ''}${Math.round(p.x * 20)},${Math.round(p.y * 20)},${Math.round(p.z * 20)}`;
		let c = corners.get(k);
		if (!c) corners.set(k, (c = { at: rock.shift(p.x, p.y, p.z).add(p), normal: v(0, 0, 0) }));
		return c;
	};
	const quad = (faces: Face[], flat: Vector3[], facing: Vector3, lie: Face['lie'], floor = false) => {
		if (e.subVectors(flat[2], flat[0]).cross(f.subVectors(flat[3], flat[1])).dot(facing) < 0) flat.reverse();
		const of = flat.map((p) => corner(p, floor));
		g.subVectors(of[2].at, of[0].at).cross(f.subVectors(of[3].at, of[1].at));
		for (const c of of) c.normal.add(g);
		faces.push({ corners: of, flat, lie });
	};
	/** A flat face from `from`, `wide` along `u` and `tall` along `w`, seen from where `facing` points. */
	const sheet = (faces: Face[], from: Vector3, u: Vector3, wide: number, w: Vector3, tall: number, facing: Vector3, lie: Face['lie'], floor: boolean, raised?: (z: number) => number) => {
		const [nu, nw] = [Math.round(wide / STEP), Math.max(1, Math.round(tall / STEP))];
		const point = (i: number, j: number) => {
			const p = from.clone().addScaledVector(u, (wide * i) / nu).addScaledVector(w, (tall * j) / nw);
			return raised ? p.setY(raised(p.z)) : p;
		};
		for (let j = 0; j < nw; j++) for (let i = 0; i < nu; i++) quad(faces, [point(i, j), point(i + 1, j), point(i + 1, j + 1), point(i, j + 1)], facing, lie, floor);
	};
	for (let z = z0; z < z0 + n; z++, yield) {
		const faces: Face[] = [];
		rows.push(faces);
		for (let x = x0; x < x0 + n; x++) {
			if (!open(x, z) || rock.built(x, z)) continue;
			const [X, Z] = [v(1, 0, 0), v(0, 0, 1)];
			const top = lid(x, z);
			const raised = (at: number) => bed(x, z, at);
			const low = !raised((z + 0.01) * CELL) && !raised((z + 0.99) * CELL);
			const lying = (y: number) => [v(Math.floor(x / 2) * TILE, y, Math.floor(z / 2) * TILE), v(TILE, 0, 0), v(0, 0, TILE)] as const;
			sheet(faces, v(x * CELL, 0, z * CELL), X, CELL, Z, CELL, v(0, 1, 0), lying(0), true, low ? undefined : raised);
			sheet(faces, v(x * CELL, top, z * CELL), X, CELL, Z, CELL, v(0, -1, 0), lying(top), false);
			for (const { d, u } of SIDES) {
				const from = v((x + 0.5) * CELL, 0, (z + 0.5) * CELL).addScaledVector(d, CELL / 2).addScaledVector(u, -CELL / 2);
				const across = Math.round(from.dot(u) / CELL);
				const lie = (y: number) => [from.clone().addScaledVector(u, -(across & 1) * CELL).setY(y), u.clone().multiplyScalar(TILE), v(0, TILE, 0)] as const;
				const wall = shut(x + d.x, z + d.z);
				if (wall) sheet(faces, from, u, CELL, v(0, 1, 0), HIGH, d.clone().negate(), lie(0), false);
				if (top > HIGH && (wall || lid(x + d.x, z + d.z) < top)) sheet(faces, from.clone().setY(HIGH), u, CELL, v(0, 1, 0), top - HIGH, d.clone().negate(), lie(HIGH), false);
				if (wall || rock.built(x + d.x, z + d.z)) continue;
				// What is higher beyond is seen from here as a cliff, as many rows of it as there are shelves.
				for (let i = 0; i < CUTS; i++) {
					const [p, q] = [i, i + 1].map((k) => from.clone().addScaledVector(u, k * STEP));
					const [pl, ql, ph, qh] = [...[p, q].map(({ z }) => raised(z)), ...[p, q].map((p) => bed(x + d.x, z + d.z, p.z))];
					for (let y = 0; y < Math.max(ph, qh) - 1e-3; y += SHELF) {
						const held = (p: Vector3, low: number, high: number, at: number) => p.clone().setY(Math.max(low, Math.min(Math.max(low, high), at)));
						const flat = [held(p, pl, ph, y), held(q, ql, qh, y), held(q, ql, qh, y + SHELF), held(p, pl, ph, y + SHELF)];
						if (flat[3].y - flat[0].y > 1e-3 || flat[2].y - flat[1].y > 1e-3) quad(faces, flat, d.clone().negate(), lie(0));
					}
				}
			}
			const dry = low && !rock.dip((x + 0.5) * CELL, (z + 0.5) * CELL);
			if (dry) rubble(b, shut, x, z);
			if (dry && !taken(x, z)) strew(shut, x, z, bones, ferns);
			if (chance(x, z, 70) * HUNG < 1 && (top === HIGH || top === LID)) {
				const [px, pz] = [(x + 0.2 + 0.6 * chance(x, z, 71)) * CELL, (z + 0.2 + 0.6 * chance(x, z, 72)) * CELL];
				const up = rock.ceiling(px, pz);
				// None hangs where a head would meet it.
				if (up > -0.25 || top === LID) b.paste(ICICLES[Math.floor(chance(x, z, 73) * ICICLES.length)], v(px, top + up + 0.06, pz), chance(x, z, 74) * 6);
			}
		}
	}
	for (const faces of rows) {
		for (const { corners: of, flat, lie } of faces) b.draped(flat, of.map((c) => c.at), of.map((c) => c.normal), ...lie, Tile.rock);
		yield;
	}
}

/** A few of what drips leave, no two alike: thin ones that hang, and thick ones that stand. */
function drips(k: number, way: number, wide: number, tall: number): Builder {
	const b = new Builder();
	for (let i = 0; i < 3; i++) {
		const roll = (n: number) => chance(k * 8 + i, n, way > 0 ? 80 : 81);
		const [r, h] = [wide * (i ? 0.4 + 0.25 * roll(0) : 1), tall * (i ? 0.3 + 0.35 * roll(1) : 0.8 + 0.2 * roll(1))];
		const part = lathe(new Builder(), { outline: [[r, -0.1], [r * (0.62 + 0.1 * roll(2)), h * 0.22], [r * (0.4 + 0.12 * roll(3)), h * 0.55], [r * 0.16, h * 0.9], [0.005, h]].map(([x, y]) => [x, y * way]), round: 7, tile: Tile.rock });
		const a = roll(4) * 6.3;
		const out = i ? wide * 0.75 : 0;
		b.paste(part, v(Math.cos(a) * out, 0, Math.sin(a) * out), roll(5) * 6);
	}
	return b;
}
const ICICLES = Array.from({ length: 5 }, (_, k) => drips(k, -1, 0.09 + 0.03 * (k % 3), 0.45 + 0.12 * k));
/** Those that stand in the way. */
export const SPIRES = Array.from({ length: 4 }, (_, k) => drips(k, 1, 0.2, 0.75 + 0.2 * k));
