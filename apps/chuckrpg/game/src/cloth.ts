import { Vector3 } from 'three';
import { type Builder, Tile } from './room';

/** The cloths on their tile, by which half of it each is in, from the left and from the foot. */
export const Cloth = { linen: [0, 0], wool: [1, 0], rug: [0, 1], hemp: [1, 1] } as const;
export type ClothId = keyof typeof Cloth;
/** How many metres each covers, where it is not stretched to fit. */
const COVERS = 1;

/** Paints the tile of cloths, `side` texels each way, its low left corner at `x` along the page. */
export function weave(g: CanvasRenderingContext2D, x: number, side: number, random: () => number): void {
	const half = side / 2;
	const step = 2;
	const dye: Record<ClothId, (i: number, j: number) => number[]> = {
		linen: () => [158, 146, 116],
		wool: (_, j) => ([8, 9, 12, 40, 41, 44].includes(j >> 1) ? [150, 112, 52] : [98, 34, 26]),
		rug: (i, j) => {
			const [a, b] = [Math.min(i, half - 1 - i), Math.min(j, half - 1 - j)];
			const rim = Math.min(a, b);
			if (rim < 4) return [150, 124, 78];
			if (rim < 14) return ((i + j) >> 2) % 3 ? [40, 40, 52] : [150, 112, 52];
			if (rim < 17) return [150, 124, 78];
			const diamond = (Math.abs(i - half / 2) + Math.abs(((j - 17) % 32) - 16)) % 32;
			return diamond < 4 ? [160, 122, 60] : diamond < 12 ? [44, 42, 56] : [104, 30, 24];
		},
		hemp: (i, j) => ((i + j) % 16 < 4 ? [58, 42, 24] : [122, 94, 56]),
	};
	for (const name of Object.keys(dye) as ClothId[]) {
		const [u, v] = Cloth[name];
		for (let j = 0; j < half; j += step)
			for (let i = 0; i < half; i += step) {
				const thread = ((i + j) / step) % 2 ? 0.88 : 1.06;
				// Where feet stood it is worn to the thread.
				const worn = name === 'rug' ? Math.max(0, 1 - Math.hypot(i - half / 2, j - half / 2) / (half * 0.42)) : 0;
				const k = thread * (0.86 + random() * 0.28) * (name === 'rug' ? 0.72 : 1);
				g.fillStyle = `rgb(${dye[name](i, j).map((c, n) => ((c + ([112, 94, 66][n] - c) * worn * 0.75) * k) | 0).join()})`;
				g.fillRect(x + u * half + i, (1 - v) * half + j, step, step);
			}
	}
}

/** A flat piece of cloth from `at` along `u` and `v`, toward `facing`, its far edge `drawn` in at both ends; a `whole` one shows all of its picture. */
export function sheet(b: Builder, at: Vector3, u: Vector3, v: Vector3, facing: Vector3, which: ClothId, whole = false, drawn = 0): Builder {
	const less = u.clone().setLength(drawn);
	const wide = (way: Vector3) => way.clone().setLength(2 * (whole ? way.length() : Math.max(COVERS, way.length())));
	const [along, rise] = [wide(u), wide(v)];
	const [i, j] = Cloth[which];
	const origin = at.clone().addScaledVector(along, -i / 2).addScaledVector(rise, -j / 2);
	return b.face([at.clone(), at.clone().add(u), at.clone().add(u).add(v).sub(less), at.clone().add(v).add(less)], facing, origin, along, rise, Tile.cloth);
}

/** Something stuffed or folded, as a box without its foot, its top drawn in by `soft` all round. */
export function pad(b: Builder, [x, y, z]: number[], [w, h, d]: number[], which: ClothId, soft = 0.02): Builder {
	const p = (i: number, k: number, j: number) => new Vector3(x + i * (w / 2 - k * soft), y + k * h, z + j * (d / 2 - k * soft));
	const out = (i: number, j: number) => new Vector3(i, 0, j);
	const side = (a: Vector3, c: Vector3, up: Vector3, way: Vector3) => {
		const u = c.sub(a);
		sheet(b, a, u, up.sub(a).addScaledVector(u, -soft / u.length()), way, which, false, soft);
	};
	side(p(-1, 0, 1), p(1, 0, 1), p(-1, 1, 1), out(0, 1));
	side(p(1, 0, -1), p(-1, 0, -1), p(1, 1, -1), out(0, -1));
	side(p(1, 0, 1), p(1, 0, -1), p(1, 1, 1), out(1, 0));
	side(p(-1, 0, -1), p(-1, 0, 1), p(-1, 1, -1), out(-1, 0));
	return sheet(b, p(-1, 1, 1), p(1, 1, 1).sub(p(-1, 1, 1)), p(-1, 1, -1).sub(p(-1, 1, 1)), new Vector3(0, 1, 0), which);
}
