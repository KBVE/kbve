import { Vector3 } from 'three';
import { Builder, type Tile } from './room';

/** How many metres a tile covers, and how many boards are side by side on it. */
const SPAN = 4.8;
const BOARDS = 16;

export interface Turned {
	/** Radius and height, in metres, from the foot up the outside and, if it goes on, down the inside. */
	outline: number[][];
	round: number;
	tile: (typeof Tile)[keyof typeof Tile];
	/** Whether each side is a board of its own, as a barrel's are. */
	staves?: boolean;
	/** Only these sides of it, or all. */
	sides?: number[];
	/** Seen from within too, as a piece broken out of it is. */
	shard?: boolean;
}

/** Something round, stood at the origin. */
export function lathe(b: Builder, { outline, round, tile, staves = false, sides = Array.from({ length: round }, (_, k) => k), shard = false }: Turned): Builder {
	const on = ([r, y]: number[], k: number) => new Vector3(Math.cos((k / round) * Math.PI * 2) * r, y, Math.sin((k / round) * Math.PI * 2) * r);
	const widest = Math.max(...outline.map(([r]) => r));
	for (let i = 0; i + 1 < outline.length; i++)
		for (const k of sides) {
			const [low, high] = [outline[i], outline[i + 1]];
			const points = [on(low, k), on(low, k + 1), on(high, k + 1), on(high, k)].filter((p, n, all) => !all.slice(0, n).some((q) => q.distanceToSquared(p) < 1e-10));
			const middle = ((k + 0.5) / round) * Math.PI * 2;
			const steep = high[1] - low[1];
			const out = new Vector3(Math.cos(middle) * steep, low[0] - high[0], Math.sin(middle) * steep);
			const [from, to] = [on([widest, 0], k), on([widest, 0], k + 1)];
			const run = to.clone().sub(from);
			const wide = run.length();
			run.setLength(staves ? wide * BOARDS : SPAN);
			const lie = [from.addScaledVector(run, staves ? -(k % BOARDS) / BOARDS : -0.06).setY(-0.05 * SPAN), run, new Vector3(0, SPAN, 0), tile] as const;
			b.face(points, out, ...lie);
			if (shard) b.face(points, out.clone().negate(), ...lie);
		}
	return b;
}
