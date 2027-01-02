import { Mesh, MeshBasicMaterial, Raycaster, Vector3, type BufferGeometry } from 'three';
import { describe, expect, it } from 'vitest';
import { wild } from './cavern';
import { CELL, BLOCK, MODULES, dice } from './dungeon';
import { masonry } from './masonry';
import { faces } from './masonry.fixture';
import { GRAND, HIGH } from './room';
import { gate } from './plan';
import { Warren } from './warren';

/** A room with a pillar of rock in it, a hall, and at the hall's side a cell that a cracked wall fills, with a vault behind. */
const MAP = ['#########', '#....####', '#....#..#', '#.#..##x#', '#.......#', '#....####', '#########'];
const open = (x: number, z: number) => (MAP[z]?.[x] ?? '#') !== '#';
const filled = (x: number, z: number) => MAP[z]?.[x] === 'x';

function corners(g: BufferGeometry): Vector3[] {
	const p = g.getAttribute('position');
	return Array.from({ length: p.count }, (_, i) => new Vector3().fromBufferAttribute(p, i));
}

/** Looks every way from the middle of every cell, and counts the looks that meet nothing or the back of something. */
function holes(g: BufferGeometry, cells: [number, number][]): number {
	const mesh = new Mesh(g, new MeshBasicMaterial());
	const ray = new Raycaster();
	let out = 0;
	for (const [x, z] of cells)
		for (let i = 0; i < 90; i++) {
			const y = 1 - (2 * (i + 0.5)) / 90;
			const turn = i * 2.39996;
			const way = new Vector3(Math.cos(turn) * Math.sqrt(1 - y * y), y, Math.sin(turn) * Math.sqrt(1 - y * y));
			ray.set(new Vector3((x + 0.5) * CELL, 1.6, (z + 0.5) * CELL), way);
			const [hit] = ray.intersectObject(mesh);
			if (!hit) out++;
		}
	return out;
}

describe('the masonry', () => {
	const g = masonry(open, filled, () => true, 0, 0, 9);
	const cells = MAP.flatMap((row, z) => [...row].flatMap((c, x) => (c === '.' ? [[x, z] as [number, number]] : [])));

	it('has no holes to see out of', () => {
		// Through the filled cell one sees the vault, whose own walls then close it.
		expect(holes(g, cells)).toBe(0);
	});

	it('keeps near the cells it is drawn over, but for the ceiling', () => {
		for (const p of corners(g)) {
			const near = [-0.15, 0.15].some((dx) => [-0.15, 0.15].some((dz) => open(Math.floor((p.x + dx) / CELL), Math.floor((p.z + dz) / CELL))));
			expect(near).toBe(true);
			expect(p.y).toBeGreaterThanOrEqual(0);
			expect(p.y).toBeLessThanOrEqual(HIGH + 1e-6);
			if (p.y < 0.2 || p.y > 2.9) continue;
			const [x, z] = [p.x / CELL, p.z / CELL];
			const off = Math.min(Math.abs(x - Math.round(x)), Math.abs(z - Math.round(z))) * CELL;
			expect(off).toBeLessThan(0.15);
		}
	});

	it('leaves the corners beside a cracked wall square', () => {
		const beside = corners(g).filter((p) => p.y > 0.2 && p.y < 2.9 && Math.abs(p.z - 4 * CELL) < 0.01 && p.x > 6.5 * CELL && p.x < 8.5 * CELL);
		expect(beside.length).toBeGreaterThan(0);
		for (const p of beside) expect(Math.abs(p.x / (CELL / 2) - Math.round(p.x / (CELL / 2)))).toBeLessThan(1e-6);
	});

	it.each([3, 7, 21])('has its ceiling as high as it is told to be, by the walls too, in dungeon %i', (seed) => {
		const w = new Warren(seed);
		const { over } = faces(w);
		const d = dice(seed);
		const spot = () => (d(1 << 20) / (1 << 20) - 0.5) * 6 * BLOCK * CELL;
		let [all, beside, sagged] = [0, 0, 0];
		for (let i = 0; i < 6000; i++) {
			const at = { x: spot(), z: spot() };
			const [x, z] = [Math.floor(at.x / CELL), Math.floor(at.z / CELL)];
			if (wild(x, z) || !w.open(x, z) || w.stair(x, z) || w.lift(x, z)) continue;
			all++;
			const [a, c] = [at.x / CELL - x, at.z / CELL - z];
			beside += +([[a, -1, 0], [1 - a, 1, 0], [c, 0, -1], [1 - c, 0, 1]].some(([far, dx, dz]) => far * CELL < 0.3 && !w.open(x + dx, z + dz)));
			sagged += +(w.footing.roof!(at) - w.ceiling(at) > 0.1);
			expect(Math.min(...over(at).map((y) => Math.abs(w.ceiling(at) - y))), `${at.x}, ${at.z}`).toBeLessThan(1e-5);
		}
		expect(all).toBeGreaterThan(1000);
		expect(beside).toBeGreaterThan(200);
		expect(sagged).toBeGreaterThan(200);
	});

	it('meets itself from one block to the next', () => {
		const warren = new Warren(7);
		const east = [1, 2, 3, 4, 5, 6].find((bx) => gate(7, bx, 0, 'west') >= 0)!;
		const way = gate(7, east, 0, 'west');
		expect(way).toBeLessThan(MODULES);
		const line = east * BLOCK * CELL;
		const edge = (bx: number) =>
			new Set(
				corners(masonry(warren.open, warren.filled, warren.taken, bx * BLOCK, 0, BLOCK))
					.filter((p) => p.y > 0.2 && Math.abs(p.x - line) < 0.2 && p.z > way * 2 * CELL - 0.2 && p.z < (way * 2 + 3) * CELL + 0.2)
					.map((p) => [p.x, p.y, p.z].map((c) => c.toFixed(3)).join(' ')),
			);
		const [near, far] = [edge(east - 1), edge(east)];
		// The two broken corners of the way through: all their heights on both edges, in both blocks.
		expect([...near].filter((k) => far.has(k)).length).toBeGreaterThanOrEqual(12);
	});

	it('is light enough for a block to be one cheap draw', () => {
		const warren = new Warren(7);
		for (const [bx, bz] of [[0, 0], [1, 0], [0, 1], [-1, 3]]) expect(masonry(warren.open, warren.filled, warren.taken, bx * BLOCK, bz * BLOCK, BLOCK).index!.count / 3).toBeLessThan(20000);
	});

	it('closes a great hall up to its higher ceiling, over the ways out as well', () => {
		const map = ['########', '#...####', '#......#', '#...####', '########'];
		const floor = (x: number, z: number) => (map[z]?.[x] ?? '#') !== '#';
		const high = (x: number, z: number) => (floor(x, z) && x < 4 ? GRAND : HIGH);
		const g = masonry(floor, () => false, () => true, 0, 0, 8, undefined, high);
		const cells = map.flatMap((row, z) => [...row].flatMap((c, x): [number, number][] => (c === '.' ? [[x, z]] : [])));
		expect(holes(g, cells)).toBe(0);
		expect(Math.max(...corners(g).map((p) => p.y))).toBeCloseTo(GRAND, 6);
	});
});
