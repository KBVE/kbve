import type { Spot } from './dungeon';
import { KINDS } from './tree';
import { flooded, height, planted, trodden, wooded } from './valley';

/** How many corners a sheet of the valley has each way, how far apart they are, in metres, the steps its middle goes in, and how far from that the player gets before another is drawn. */
export interface Leaf {
	n: number;
	cell: number;
	step: number;
	reach: number;
}
export const SHEET: Leaf = { n: 256, cell: 2, step: 64, reach: 160 };
/** The one under it, which has the mountains about. */
export const WIDE: Leaf = { n: 256, cell: 10, step: 320, reach: 480 };
/** How far about its trunk a tree counts as wood, in metres. */
const SHADE = 7;

/** A piece of the valley as the map's shader reads it: at each corner how high the ground is, how far the road, how wooded, 0 to 1, and how deep the water. */
export interface Sheet {
	at: Spot;
	data: Float32Array;
}

/** The first, which has the road from the last barrow to beyond the village. */
export const FIRST: Spot = { x: 0, z: 64 };
/** Where the sheet for someone would have its middle, or null if the one about `at` will do. */
export function resheeted(at: Spot, feet: Spot, { step, reach } = SHEET): Spot | null {
	if (Math.max(Math.abs(feet.x - at.x), Math.abs(feet.z - at.z)) < reach) return null;
	return { x: Math.round(feet.x / step) * step, z: Math.round(feet.z / step) * step };
}

/** Takes too long for the thread that draws. */
export function survey(at: Spot, of = SHEET): Sheet {
	const { n, cell } = of;
	const data = new Float32Array(n * n * 4);
	const [x0, z0] = [at.x - (n / 2) * cell, at.z - (n / 2) * cell];
	for (let j = 0, i = 0; j < n; j++)
		for (let k = 0; k < n; k++, i += 4) {
			const [x, z] = [x0 + k * cell, z0 + j * cell];
			data[i] = height(x, z);
			data[i + 1] = trodden(x, z);
			data[i + 3] = flooded(x, z);
			if (cell > SHADE) data[i + 2] = wooded(x, z, data[i]);
		}
	// Trees are planted no further out than this.
	if (cell > SHADE) return { at, data };
	const wide = Math.ceil(SHADE / cell);
	for (const t of planted(at)) {
		if (KINDS[t.kind].build === 'bush') continue;
		const [u, v] = [Math.round((t.x - x0) / cell), Math.round((t.z - z0) / cell)];
		for (let j = Math.max(0, v - wide); j <= Math.min(n - 1, v + wide); j++)
			for (let k = Math.max(0, u - wide); k <= Math.min(n - 1, u + wide); k++) {
				const i = (j * n + k) * 4 + 2;
				data[i] = Math.min(1, data[i] + 0.8 * Math.max(0, 1 - Math.hypot(x0 + k * cell - t.x, z0 + j * cell - t.z) / SHADE));
			}
	}
	return { at, data };
}
