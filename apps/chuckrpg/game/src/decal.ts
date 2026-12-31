import { Vector3, type BufferGeometry, type Matrix4 } from 'three';
import { CELL } from './dungeon';
import { TILES, Tile } from './room';

/** A square lying about `at`, whose sides run along `u` and `v`, each half its length, and what it lies on faces `normal`. */
export interface Spot {
	at: Vector3;
	normal: Vector3;
	u: Vector3;
	v: Vector3;
}

/** Numbers to a corner: its place, its normal, where on its tile it is, and the way the tile runs, across and up. */
export const SIZE = 14;
/** Gives `each` mesh that may lie under a box, its place in the room, the first corners of its triangles there, and how far it may be under or over the box's own face. */
export type Skin = (lo: Vector3, hi: Vector3, each: (g: BufferGeometry, place: Matrix4 | null, triangles: Iterable<number>, under: number, over: number) => void) => void;

/** Whether a mesh has all that a spot is cut out by: the water in a well has neither normals nor a picture. */
export const marked = (g: BufferGeometry): boolean => !!g.index && ['position', 'normal', 'uv'].every((name) => g.hasAttribute(name));

/** How squarely a face must look the way a spot does to be marked by it. */
const FACING = 0.25;

/** A level's triangles by the cells they are over. */
export class Lattice {
	private readonly cells = new Map<string, number[]>();

	constructor(geometry: BufferGeometry) {
		const index = geometry.index!;
		const p = geometry.getAttribute('position');
		const uv = geometry.getAttribute('uv');
		for (let t = 0; t < index.count; t += 3) {
			const [a, b, c] = [index.getX(t), index.getX(t + 1), index.getX(t + 2)];
			// What is strewn about is in hundreds of small pieces, and blood goes on past them.
			const made = uv.getX(a) * TILES;
			if (made > Tile.leaf && made < Tile.cloth) continue;
			// Drawn in a little, or what ends at a cell's edge would be in the next one too.
			const [x0, x1] = [Math.min(p.getX(a), p.getX(b), p.getX(c)) + 1e-4, Math.max(p.getX(a), p.getX(b), p.getX(c)) - 1e-4];
			const [z0, z1] = [Math.min(p.getZ(a), p.getZ(b), p.getZ(c)) + 1e-4, Math.max(p.getZ(a), p.getZ(b), p.getZ(c)) - 1e-4];
			for (let z = Math.floor(Math.min(z0, z1) / CELL); z <= Math.floor(Math.max(z0, z1) / CELL); z++)
				for (let x = Math.floor(Math.min(x0, x1) / CELL); x <= Math.floor(Math.max(x0, x1) / CELL); x++) {
					const key = `${x},${z}`;
					const cell = this.cells.get(key);
					if (cell) cell.push(t);
					else this.cells.set(key, [t]);
				}
		}
	}

	under(lo: Vector3, hi: Vector3): Set<number> {
		const all = new Set<number>();
		for (let z = Math.floor(lo.z / CELL); z <= Math.floor(hi.z / CELL); z++) for (let x = Math.floor(lo.x / CELL); x <= Math.floor(hi.x / CELL); x++) for (const t of this.cells.get(`${x},${z}`) ?? []) all.add(t);
		return all;
	}
}

const [A, B, C, N, OFF] = Array.from({ length: 5 }, () => new Vector3());

/** Where each corner is on the spot, -1 to 1 both ways, then its place and where on its tile it is. */
type Corner = number[];

/** What is left of a shape on the near side of one edge of the spot. */
function trim(shape: Corner[], k: number, side: number): Corner[] {
	const out: Corner[] = [];
	shape.forEach((a, i) => {
		const b = shape[(i + 1) % shape.length];
		const [da, db] = [1 - a[k] * side, 1 - b[k] * side];
		if (da >= 0) out.push(a);
		if (da >= 0 !== db >= 0) out.push(a.map((n, j) => n + ((b[j] - n) * da) / (da - db)));
	});
	return out;
}

/** Cuts out of a level all that a spot covers, as triangles, so that it bends with whatever it lies on. */
export function cutOut(spot: Spot, skin: Skin, most: number): number[] {
	const { at, normal, u, v } = spot;
	const [uu, vv] = [u.lengthSq(), v.lengthSq()];
	const half = new Vector3(Math.abs(u.x) + Math.abs(v.x), Math.abs(u.y) + Math.abs(v.y), Math.abs(u.z) + Math.abs(v.z));
	const out: number[] = [];
	skin(at.clone().sub(half), at.clone().add(half), (g, place, triangles, under, over) => {
		const [p, n, uv] = ['position', 'normal', 'uv'].map((name) => g.getAttribute(name));
		// Only what is sunk by a relief says which way that runs.
		const [along, rise] = ['aAlong', 'aRise'].map((name) => g.attributes[name] as typeof p | undefined);
		const index = g.index!;
		for (const t of triangles) {
			const i = [index.getX(t), index.getX(t + 1), index.getX(t + 2)];
			N.fromBufferAttribute(n, i[0]);
			if (place) N.transformDirection(place);
			if (N.dot(normal) < FACING) continue;
			const deep: number[] = [];
			let shape: Corner[] = [A, B, C].map((c, k) => {
				c.fromBufferAttribute(p, i[k]);
				if (place) c.applyMatrix4(place);
				OFF.subVectors(c, at);
				deep.push(OFF.dot(normal));
				return [OFF.dot(u) / uu, OFF.dot(v) / vv, c.x, c.y, c.z, uv.getX(i[k]), uv.getY(i[k])];
			});
			if (Math.max(...deep) < -under || Math.min(...deep) > over) continue;
			for (const k of [0, 1]) for (const side of [1, -1]) if (shape.length) shape = trim(shape, k, side);
			if (shape.length < 3) continue;
			along ? A.fromBufferAttribute(along, i[0]) : A.setScalar(0);
			rise ? B.fromBufferAttribute(rise, i[0]) : B.setScalar(0);
			if (place) for (const way of [A, B]) way.applyMatrix4(place).sub(C.setFromMatrixPosition(place));
			for (let k = 2; k < shape.length && out.length < most * SIZE; k++) for (const c of [shape[0], shape[k - 1], shape[k]]) out.push(c[2], c[3], c[4], N.x, N.y, N.z, c[5], c[6], A.x, A.y, A.z, B.x, B.y, B.z);
		}
	});
	return out;
}
