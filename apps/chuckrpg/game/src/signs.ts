import { DataTexture } from 'three';

/** Each sign as it is drawn on the map and on the compass: `#` is ink, `o` its own colour, and all else is not there. */
const ART = {
	barrow: { ink: '#a99f8c', rows: ['.........', '...###...', '..#ooo#..', '.#ooooo#.', '.#o###o#.', '#oo###oo#', '#oo###oo#', '#oo###oo#', '#########'] },
	altar: { ink: '#e0902c', rows: ['....#....', '...#o#...', '...#o#...', '..#ooo#..', '..#ooo#..', '...###...', '.#######.', '..#####..', '.#######.'] },
	toll: { ink: '#b7793f', rows: ['....#....', '...#o#...', '..#ooo#..', '.#ooooo#.', '#########', '#oo###oo#', '#o#...#o#', '#o#...#o#', '###...###'] },
	village: { ink: '#c2553a', rows: ['..#......', '.#o#.....', '#ooo##...', '#####o#..', '#o##ooo#.', '#o#ooooo#', '###o###o#', '..#o#.#o#', '..###.###'] },
	inn: { ink: '#d2ad66', rows: ['.........', '.######..', '.#oooo##.', '.#o##o#.#', '.#o##o#.#', '.#o##o#.#', '.#oooo##.', '.######..', '.........'] },
	smithy: { ink: '#8f9aa5', rows: ['.........', '.........', '#########', '#ooooooo#', '.##ooo##.', '...#o#...', '..#ooo#..', '.#ooooo#.', '.#######.'] },
	den: { ink: '#8d2c24', rows: ['..#...#..', '.#o#.#o#.', '.#o#.#o#.', '#..#.#..#', 'o#.###.#o', '#.#ooo#.#', '.#ooooo#.', '.#ooooo#.', '..##.##..'] },
	ore: { ink: '#6f8fa8', rows: ['.........', '....#....', '...#o#...', '..#ooo#..', '.#o#ooo#.', '.#oo#oo#.', '..#ooo#..', '...###...', '.........'] },
	peak: { ink: '#dfe4e8', rows: ['....#....', '...#o#...', '..#ooo#..', '..#o#o#..', '.#o#.#o#.', '.##...##.', '#.......#', '#.......#', '#########'] },
	pass: { ink: '#a99f8c', rows: ['.........', '.#.....#.', '#o#...#o#', '#oo#.#oo#', '#ooo#ooo#', '#oo#.#oo#', '#o#...#o#', '##.....##', '.........'] },
	vale: { ink: '#6f8a3c', rows: ['....#....', '...#o#...', '..#ooo#..', '..#ooo#..', '.#ooooo#.', '.#ooooo#.', '..##o##..', '...#o#...', '...###...'] },
	farm: { ink: '#b5893f', rows: ['.........', '...###...', '.##ooo##.', '#ooooooo#', '#########', '#ooo#ooo#', '#oo#.#oo#', '#oo#.#oo#', '####.####'] },
	tarn: { ink: '#5f93a8', rows: ['.........', '..#####..', '.#ooooo#.', '#oo##ooo#', '#o#oo##o#', '#ooooooo#', '.#o##oo#.', '..#####..', '.........'] },
	pin: { ink: '#d0342a', rows: ['.##......', '.#o##....', '.#ooo##..', '.#ooooo#.', '.#ooo##..', '.#o##....', '.##......', '.#.......', '###......'] },
	fellow: { ink: '#3fae98', rows: ['.........', '...###...', '..#ooo#..', '..#ooo#..', '...###...', '..#ooo#..', '.#ooooo#.', '.#######.', '.........'] },
	longhouse: { ink: '#9a5a34', rows: ['.........', '#.......#', '.#######.', '.#ooooo#.', '#ooooooo#', '#########', '#oo###oo#', '#oo#.#oo#', '####.####'] },
	horse: { ink: '#d8b070', rows: ['.###.###.', '.#o#.#o#.', '.#o#.#o#.', '.#o#.#o#.', '.#o#.#o#.', '.#o#.#o#.', '.#oo#oo#.', '..#ooo#..', '...###...'] },
	ally: { ink: '#4f7fd0', rows: ['.........', '...###...', '..#ooo#..', '..#ooo#..', '...###...', '..#ooo#..', '.#ooooo#.', '.#######.', '.........'] },
	hall: { ink: '#a3231c', rows: ['#.......#', '##.....##', '#o#...#o#', '#oo###oo#', '.#ooooo#.', '.#o#o#o#.', '.#ooooo#.', '..#ooo#..', '...###...'] },
	up: { ink: '#d8ccb0', rows: ['....#....', '...#o#...', '..#ooo#..', '.#ooooo#.', '####o####', '...#o#...', '...#o#...', '...#o#...', '...###...'] },
	down: { ink: '#8d8168', rows: ['...###...', '...#o#...', '...#o#...', '...#o#...', '####o####', '.#ooooo#.', '..#ooo#..', '...#o#...', '....#....'] },
	out: { ink: '#8fb060', rows: ['..#####..', '.#ooooo#.', '#ooooooo#', '#oo###oo#', '#o#...#o#', '#o#...#o#', '#o#...#o#', '#o#...#o#', '###...###'] },
	lift: { ink: '#9a7a42', rows: ['....#....', '....#....', '.#######.', '.#o#o#o#.', '.#o#o#o#.', '.#o#o#o#.', '.#o#o#o#.', '.#o#o#o#.', '.#######.'] },
} as const satisfies Record<string, { ink: string; rows: readonly string[] }>;

export type Sign = keyof typeof ART;
export const SIGNS = Object.keys(ART) as Sign[];
/** How many texels a sign is each way. */
export const WIDE = 9;
const INK = '#1e140d';

/** The colour of each texel of a sign, or null where there is none, row by row from the top. */
export const texels = (sign: Sign): (string | null)[] => ART[sign].rows.flatMap((row) => [...row].map((c) => (c === '#' ? INK : c === 'o' ? ART[sign].ink : null)));

/** All of them side by side, in the order of `SIGNS`, the top row first. */
export function atlas(): DataTexture {
	const wide = WIDE * SIGNS.length;
	const data = new Uint8Array(wide * WIDE * 4);
	SIGNS.forEach((sign, n) =>
		texels(sign).forEach((colour, i) => {
			if (!colour) return;
			const to = (Math.floor(i / WIDE) * wide + n * WIDE + (i % WIDE)) * 4;
			data.set([1, 3, 5].map((k) => parseInt(colour.slice(k, k + 2), 16)), to);
			data[to + 3] = 255;
		}),
	);
	const made = new DataTexture(data, wide, WIDE);
	made.needsUpdate = true;
	return made;
}

/** A board of planks with a sign on it, for beside a door. */
export function planked(sign: Sign): DataTexture {
	const side = 32;
	const data = new Uint8Array(side * side * 4);
	const art = texels(sign);
	for (let i = 0; i < side * side; i++) {
		const [x, y] = [i % side, side - 1 - Math.floor(i / side)];
		const edge = Math.min(x, y, side - 1 - x, side - 1 - y) < 2;
		const [u, v] = [Math.floor((x - 2.5) / 3), Math.floor((y - 2.5) / 3)];
		const ink = x >= 3 && y >= 3 && u >= 0 && v >= 0 && u < WIDE && v < WIDE ? art[v * WIDE + u] : null;
		const grain = 0.86 + 0.14 * Math.abs(Math.sin(Math.floor(y / 2) * 12.9 + Math.floor(x / 9) * 4.1)) - (y % 10 === 9 ? 0.3 : 0);
		const [r, g, b] = ink ? [1, 3, 5].map((k) => parseInt(ink.slice(k, k + 2), 16)) : (edge ? [74, 52, 34] : [142, 108, 70]).map((c) => c * grain);
		data.set([r, g, b, 255], i * 4);
	}
	const made = new DataTexture(data, side, side);
	made.needsUpdate = true;
	return made;
}
