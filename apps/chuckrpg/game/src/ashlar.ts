import { Vector3 } from 'three';
import type { Builder, Tile } from './room';

/** How much stone one tile covers each way, in metres, and how wide the edges are cut off. */
export const LIES = 2.4;
const CUT = 0.03;

/** Where the tile lies across the front of a stone: at `at` where x or y is 0, and running `way`, 1 or -1, as that grows. */
interface Run {
	at: number;
	way: number;
}

/** A corner, and where on the tile it is, in metres. */
type Corner = [p: Vector3, u: number, v: number];

/** What of a flat shape has its `k`th number from `lo` to `lo + LIES`. */
function between(shape: Corner[], k: 1 | 2, lo: number): Corner[] {
	for (const [edge, side] of [[lo, 1], [lo + LIES, -1]]) {
		const off = (c: Corner) => (c[k] - edge) * side;
		shape = shape.flatMap((a, i) => {
			const b = shape[(i + 1) % shape.length];
			const [from, to] = [off(a), off(b)];
			const on: Corner[] = from >= 0 ? [a] : [];
			if (from * to >= 0) return on;
			const t = from / (from - to);
			return [...on, [a[0].clone().lerp(b[0], t), a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t] as Corner];
		});
	}
	return shape;
}

/** A flat shape, cut where the tile begins again. */
function lay(b: Builder, shape: Corner[], facing: Vector3, tile: (typeof Tile)[keyof typeof Tile]): void {
	const [[p, u, v], [q, qu, qv], [r, ru, rv]] = shape;
	const [e, f] = [q.clone().sub(p), r.clone().sub(p)];
	const [a, c, d, g] = [qu - u, qv - v, ru - u, rv - v];
	const whole = a * g - c * d;
	const along = e.clone().multiplyScalar(g / whole).addScaledVector(f, -c / whole);
	const rise = f.clone().multiplyScalar(a / whole).addScaledVector(e, -d / whole);
	const cells = (k: 1 | 2) => {
		const all = shape.map((s) => s[k] / LIES);
		const from = Math.floor(Math.min(...all) + 1e-6);
		return Array.from({ length: Math.ceil(Math.max(...all) - 1e-6) - from }, (_, i) => (from + i) * LIES);
	};
	for (const i of cells(1))
		for (const j of cells(2)) {
			const part = between(between(shape, 1, i), 2, j);
			if (part.length < 3) continue;
			const origin = p.clone().addScaledVector(along, i - u).addScaledVector(rise, j - v);
			b.face(part.map((s) => s[0]), facing, origin, along.clone().multiplyScalar(LIES), rise.clone().multiplyScalar(LIES), tile);
		}
}

/**
 * A cut stone from `lo` to `hi` that is seen from +z. Its grain is as large on all its sides and goes on round its front's edges, which
 * are cut off, as those of its ends are, and those along its top and foot if it is `capped`.
 */
export function ashlar(b: Builder, lo: Vector3, hi: Vector3, tile: (typeof Tile)[keyof typeof Tile], across: Run, up: Run, capped = true): void {
	const c = capped ? CUT : 0;
	const u = (x: number) => across.at + across.way * x;
	const v = (y: number) => up.at + up.way * y;
	const ends = [{ x: lo.x, out: -1 }, { x: hi.x, out: 1 }];
	const lids = [{ y: lo.y, out: -1 }, { y: hi.y, out: 1 }];
	const at = (x: number, y: number, z: number, du = 0, dv = 0): Corner => [new Vector3(x, y, z), u(x) + across.way * du, v(y) + up.way * dv];
	const [x0, x1, y0, y1, z1] = [lo.x + CUT, hi.x - CUT, lo.y + c, hi.y - c, hi.z - CUT];
	const put = (facing: [number, number, number], ...shape: Corner[]) => lay(b, shape, new Vector3(...facing), tile);
	put([0, 0, 1], at(x0, y0, hi.z), at(x1, y0, hi.z), at(x1, y1, hi.z), at(x0, y1, hi.z));
	for (const { x, out } of ends) {
		const side = (y: number, z: number, dv = 0) => at(x, y, z, out * (hi.z - z), dv);
		const edge = x - out * CUT;
		put([out, 0, 0], side(y0, z1), side(y0, lo.z), side(y1, lo.z), side(y1, z1));
		put([out, 0, 1], at(edge, y0, hi.z), side(y0, z1), side(y1, z1), at(edge, y1, hi.z));
		if (!capped) continue;
		for (const { y, out: lid } of lids) {
			const low = y - lid * CUT;
			const over = (z: number): Corner => [new Vector3(edge, y, z), u(x) + across.way * out * (hi.z - z), v(y) + up.way * lid * CUT];
			put([out, lid, 0], side(low, z1), side(low, lo.z), over(lo.z), over(z1));
			put([out, lid, 1], at(edge, low, hi.z), side(low, z1), at(edge, y, z1, 0, lid * CUT));
		}
	}
	for (const { y, out } of lids) {
		const lid = (x: number, z: number) => at(x, y, z, 0, out * (hi.z - z));
		const front = capped ? z1 : hi.z;
		const [l, r] = capped ? [x0, x1] : [lo.x, hi.x];
		put([0, out, 0], lid(l, front), lid(r, front), lid(r, lo.z), lid(l, lo.z));
		if (capped) put([0, out, 1], at(x0, y - out * CUT, hi.z), at(x1, y - out * CUT, hi.z), lid(x1, z1), lid(x0, z1));
	}
}
