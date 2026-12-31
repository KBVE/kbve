import type { BufferGeometry } from 'three';
import { lathe } from './lathe';
import { Builder, Tile } from './room';

/** Radius and height of each bottle from its foot up, and of its cork, in the units of the set they are after. */
const SHAPES = [
	{ glass: [[0.844, 0], [0.961, 0.09], [0.961, 2.98], [0.914, 3.3], [0.768, 3.81], [0.346, 4.51], [0.271, 4.81], [0.305, 4.86], [0.288, 5.15]], cork: [[0.231, 5.15], [0.246, 5.34]], round: 10 },
	{ glass: [[0.619, 0], [0.704, 0.1], [0.704, 2.16], [0.67, 2.52], [0.562, 2.84], [0.347, 3.25], [0.278, 4.55], [0.314, 4.6], [0.295, 4.9]], cork: [[0.237, 4.9], [0.253, 5.09]], round: 10 },
	{ glass: [[0.879, 0], [1, 0.13], [1, 3.13], [0.951, 3.47], [0.799, 3.99], [0.464, 4.52], [0.355, 5.95], [0.401, 6.01], [0.377, 6.39]], cork: [[0.303, 6.39], [0.323, 6.64]], round: 10 },
	{ glass: [[1.198, 0.01], [1.272, 0.14], [1.272, 2.78], [1.217, 3.01], [1.047, 3.26], [0.486, 3.56], [0.346, 4.68], [0.369, 4.73], [0.369, 5.07]], cork: [[0.315, 5.07], [0.329, 5.25]], round: 4 },
	{ glass: [[0.644, 0.01], [0.733, 0.1], [0.733, 1.74], [0.697, 1.83], [0.586, 1.94], [0.517, 1.98], [0.517, 2.13]], cork: [[0.455, 2.13], [0.478, 2.29]], round: 10 },
];
/** Those units in metres. */
const UNIT = 0.048;
/** What glass is made of on the page: the leaves' green, and clay's brown. Only what is `wrought` is drawn as glass. */
export const GLASS = [Tile.leaf, Tile.clay] as const;
export const BOTTLES = SHAPES.length * GLASS.length;

export const glass = (which: number) => GLASS[which % GLASS.length];
const metres = (outline: number[][]) => outline.map(([r, y]) => [r * UNIT, y * UNIT]);

/** The outline of one's glass and of its cork, in metres, and how many sides it has. */
export function blown(which: number): { outline: number[][]; cork: number[][]; round: number } {
	const { glass: of, cork, round } = SHAPES[Math.floor(which / GLASS.length)];
	return { outline: metres(of), cork: metres(cork), round };
}

/** A corked bottle that stands at the origin. */
export function bottle(which: number): BufferGeometry {
	const { outline, cork, round } = blown(which);
	const b = lathe(new Builder(), { outline: [...outline, [cork[0][0], outline[outline.length - 1][1]]], round, tile: glass(which) });
	const [low, high] = cork;
	return lathe(b, { outline: [low, high, [0, high[1]]], round: 7, tile: Tile.timber }).build();
}
