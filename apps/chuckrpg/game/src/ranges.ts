import BAKED from './ranges.json';

/** How far out from the middle the mountains are worn by rivers, and how far apart their heights are, in metres. */
export const AWAY = 2048;
export const SPACED = 8;
export const SIDE = (AWAY * 2) / SPACED + 1;
/** What a height is a multiple of, in metres. */
const STEP = 0.125;

/** What a height is taken to be from those before it along both ways, in steps. */
const guess = (of: Int32Array, k: number): number => {
	const [left, over] = [k % SIDE ? of[k - 1] : 0, k >= SIDE ? of[k - SIDE] : 0];
	if (k % SIDE === 0 || k < SIDE) return left || over;
	return left + over - of[k - SIDE - 1];
};

/** Heights as how far each is off its `guess`, seven bits to a byte. */
export function written(heights: Float32Array): string {
	const steps = Int32Array.from(heights, (h) => Math.round(h / STEP));
	let text = '';
	steps.forEach((s, k) => {
		const off = s - guess(steps, k);
		let left = off < 0 ? -off * 2 - 1 : off * 2;
		for (; left > 127; left >>>= 7) text += String.fromCharCode((left & 127) | 128);
		text += String.fromCharCode(left);
	});
	return btoa(text);
}

function read(text: string): Float32Array {
	const bytes = atob(text);
	const steps = new Int32Array(SIDE * SIDE);
	for (let k = 0, at = 0; at < bytes.length; k++) {
		let [left, shift, byte] = [0, 0, 0];
		do {
			byte = bytes.charCodeAt(at++);
			left |= (byte & 127) << shift;
			shift += 7;
		} while (byte > 127);
		steps[k] = guess(steps, k) + (left & 1 ? -(left + 1) / 2 : left / 2);
	}
	return Float32Array.from(steps, (s) => s * STEP);
}

/** The land as `bake/mountains.mjs` leaves it, row by row along x from the corner at -AWAY, -AWAY. */
export const heights = read(BAKED.heights);
/** Where the top of each of `PEAKS` is. */
export const TOPS: Readonly<Record<string, number[]>> = BAKED.tops;

/** A curve through four heights in a row, a cell apart, `t` of the way from the second to the third. */
const curve = (a: number, b: number, c: number, d: number, t: number) => b + 0.5 * t * (c - a + t * (2 * a - 5 * b + 4 * c - d + t * (3 * (b - c) + d - a)));

/** How high the land is at a place, which is within `AWAY` by two cells. */
export function range(x: number, z: number): number {
	const [u, v] = [(x + AWAY) / SPACED, (z + AWAY) / SPACED];
	const [i, j] = [Math.floor(u), Math.floor(v)];
	const [a, b] = [u - i, v - j];
	const row = (q: number) => {
		const k = (j + q) * SIDE + i;
		return curve(heights[k - 1], heights[k], heights[k + 1], heights[k + 2], a);
	};
	return curve(row(-1), row(0), row(1), row(2), b);
}

/** The way each of those heights faces and how deep it lies in a hollow or stands out, 0 to 255 about 128: along x, along z, and the last over two widths. */
export function relief(): Uint8Array {
	const out = new Uint8Array(SIDE * SIDE * 4);
	const byte = (v: number) => Math.min(255, Math.max(0, Math.round(128 + v * 127)));
	const at = (i: number, j: number) => heights[Math.min(SIDE - 1, Math.max(0, j)) * SIDE + Math.min(SIDE - 1, Math.max(0, i))];
	const hollow = (i: number, j: number, d: number) => (at(i - d, j) + at(i + d, j) + at(i, j - d) + at(i, j + d)) / 4 - at(i, j);
	for (let j = 0, k = 0; j < SIDE; j++)
		for (let i = 0; i < SIDE; i++, k += 4) {
			const [x, z] = [at(i - 1, j) - at(i + 1, j), at(i, j - 1) - at(i, j + 1)];
			const long = Math.hypot(x, z, SPACED * 2);
			out.set([byte(x / long), byte(z / long), byte(hollow(i, j, 2) / 12), byte(hollow(i, j, 8) / 60)], k);
		}
	return out;
}
