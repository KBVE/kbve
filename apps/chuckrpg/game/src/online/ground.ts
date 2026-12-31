import { OPEN, DEEP, LINTEL, JAMB } from '../doorway';
import { furnished, goods } from '../household';
import PLANS from '../houses.json';
import { KINDS, bole } from '../tree';
import { BARROWS, FRONT, HAMLET, ROUNDED, base, boulders, floor, height, logged, planted, solids, type Stand, type Tree } from '../valley';

/** The valley as its server walks it: how far out from the middle, and how far apart its heights are, in metres. */
export const OUT = 768;
export const CELL = 2;
const MAGIC = 0x56585350;
const VERSION = 1;

type Box = [x: number, z: number, yaw: number, w: number, d: number];
export interface Valley {
	/** Row by row along x, from the corner at -OUT, -OUT. */
	heights: Float32Array;
	/** Of trees, and boulders and logs with them. */
	trunks: [x: number, z: number, r: number][];
	/** What stops feet between two heights. */
	walls: [...Box, low: number, high: number][];
	/** What is stood on, and how high its top is. */
	tops: [...Box, top: number][];
}

/** The squares of a plan of the same height, as the fewest oblongs that a row by row look finds: `u`, `v` at their middle. */
export function merged({ data, x, z, cell, nx, nz, deep, low, high }: Stand): { u: number; v: number; w: number; d: number; top: number }[] {
	const bytes = Uint8Array.from(atob(data), (c) => c.charCodeAt(0));
	const all = [];
	for (let l = 0; l < deep; l++) {
		const layer = bytes.slice(l * nx * nz, (l + 1) * nx * nz);
		for (let q = 0; q < nz; q++)
			for (let p = 0; p < nx; p++) {
				const t = layer[q * nx + p];
				if (t === 255) continue;
				let [w, d] = [1, 1];
				while (p + w < nx && layer[q * nx + p + w] === t) w++;
				const same = (row: number) => layer.subarray(row * nx + p, row * nx + p + w).every((k) => k === t);
				while (q + d < nz && same(q + d)) d++;
				for (let j = 0; j < d; j++) layer.fill(255, (q + j) * nx + p, (q + j) * nx + p + w);
				all.push({ u: x + (p + w / 2) * cell, v: z + (q + d / 2) * cell, w: w * cell, d: d * cell, top: low + (t / 254) * (high - low) });
			}
	}
	return all;
}

/** Every tree as far out as that, wherever the player whose page has planted it stands. */
export function everywhere(): Tree[] {
	const all = new Map<string, Tree>();
	const middles = [-OUT / 2, OUT / 2];
	for (const x of middles) for (const z of middles) for (const t of planted({ x, z })) all.set(`${t.x},${t.z}`, t);
	return [...all.values()];
}

/** Everything in the valley that is walked on or into, with `plans` what is stood on in each house. */
export function valley(plans: Record<string, Stand>): Valley {
	const n = (OUT * 2) / CELL + 1;
	const heights = new Float32Array(n * n);
	for (let j = 0; j < n; j++) for (let i = 0; i < n; i++) heights[j * n + i] = height(i * CELL - OUT, j * CELL - OUT);
	const wide = KINDS.map(bole);
	const trunks: Valley['trunks'] = everywhere()
		.filter((t) => KINDS[t.kind].build !== 'bush' && Math.max(Math.abs(t.x), Math.abs(t.z)) < OUT)
		.map((t): [number, number, number] => [t.x, t.z, wide[t.kind] * t.size])
		.concat(boulders({ x: 0, z: 0 }, OUT - CELL).map((b): [number, number, number] => [b.x, b.z, b.r]))
		.concat(logged({ x: 0, z: 0 }, OUT - CELL).map((b): [number, number, number] => [b.x, b.z, b.r]))
		.concat(ROUNDED.map((b): [number, number, number] => [b.x, b.z, b.r]));
	const walls: Valley['walls'] = solids().map((b) => [b.x, b.z, b.yaw, b.w, b.d, b.low, b.high]);
	const tops: Valley['tops'] = [];
	for (const b of BARROWS) {
		const yaw = Math.atan2(b.dx, b.dz);
		const slab = (from: number, to: number, w: number, top: number) => tops.push([b.x + (b.dx * (from + to)) / 2, b.z + (b.dz * (from + to)) / 2, yaw, w, to - from, base(b) + top]);
		slab(-FRONT.d - FRONT.cap.behind, FRONT.cap.ahead, FRONT.w, FRONT.h + FRONT.cap.high);
		slab(0, DEEP, OPEN.w + JAMB * 2, OPEN.h + LINTEL);
	}
	HAMLET.forEach(({ house, x, z, yaw }, i) => {
		const plan = furnished(plans[house], goods(PLANS[house]));
		const [c, s, foot] = [Math.cos(yaw), Math.sin(yaw), floor(i)];
		const put = (u: number, v: number, w: number, d: number): Box => [x + u * c + v * s, z - u * s + v * c, yaw, w, d];
		for (const [u, v, w, d, low, high] of plan.walls) walls.push([...put(u, v, w, d), foot + low, foot + high]);
		for (const { u, v, w, d, top } of merged(plan)) tops.push([...put(u, v, w, d), foot + top]);
	});
	return { heights, trunks, walls, tops };
}

/** The valley as `apps/chuckrpg/game/sim/src/ground.rs` reads it, all little-endian. */
export function packed({ heights, trunks, walls, tops }: Valley): Uint8Array {
	let [low, high] = [Infinity, -Infinity];
	for (const h of heights) [low, high] = [Math.min(low, h), Math.max(high, h)];
	const step = (high - low) / 65535;
	const rows: number[][][] = [trunks, walls, tops];
	const [head, floats] = [36, rows.flat(2)];
	const from = head + heights.length * 2 + ((heights.length * 2) % 4);
	const out = new DataView(new ArrayBuffer(from + floats.length * 4));
	[MAGIC, VERSION, OUT, CELL, ...rows.map((r) => r.length)].forEach((v, i) => out.setUint32(i * 4, v, true));
	out.setFloat32(28, low, true);
	out.setFloat32(32, step, true);
	heights.forEach((h, i) => out.setUint16(head + i * 2, Math.round((h - low) / step), true));
	floats.forEach((v, i) => out.setFloat32(from + i * 4, v, true));
	return new Uint8Array(out.buffer);
}
