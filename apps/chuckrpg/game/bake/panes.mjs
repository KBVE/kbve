// The page of window glass, from the Moore RPG template's leaded pane: from without over from within, each by day beside
// by night, a pair of leaves beside one alone. Run with the folder bake/moore.py writes to.
import { join } from 'node:path';
import sharp from 'sharp';

const SIDE = 256;
/** How much of the picture's width a leaf alone has, off both its edges: its lead stays about it. */
const EDGE = 71;
const from = join(process.argv[2], 'textures/T_Diamond_Glass_Window_A');
const read = async (name, channels) => {
	const of = sharp(`${from}_${name}.png`).resize(SIDE, SIDE, { fit: 'fill' }).removeAlpha();
	return (await (channels === 1 ? of.greyscale() : of.toColourspace('srgb')).raw().toBuffer({ resolveWithObject: true })).data;
};
const [lead, open] = [await read('BaseColor', 3), await read('Opacity', 1)];
/** How much of each texel is glass rather than lead, and how bright it is beside the rest of the glass. */
const clear = Array.from(open, (v) => 1 - Math.min(1, Math.max(0, (v / 255 - 0.05) / 0.95) * 1.6));
const grey = clear.map((_, i) => (lead[i * 3] + lead[i * 3 + 1] + lead[i * 3 + 2]) / 765);
const glassy = grey.filter((_, i) => clear[i] > 0.8).sort((a, b) => a - b);
const varied = grey.map((v) => Math.min(1.5, Math.max(0.6, v / glassy[glassy.length >> 1])));

const mixed = (glass, leaded, uneven) => (i, k) => (lead[i * 3 + k] / 255) * leaded * (1 - clear[i]) + glass[k] * uneven(varied[i]) * clear[i];
const lit = mixed([1, 0.72, 0.34], 1.25, Math.sqrt);
const LOOKS = [
	[mixed([0.36, 0.45, 0.42], 1.25, (v) => v), (i, k) => (clear[i] > 0.5 ? lit(i, k) : (lead[i * 3 + k] / 255) * 0.55) * [1, 0.72, 0.38][k]],
	[mixed([0.78, 0.86, 0.8], 1.25, Math.sqrt), mixed([0.1, 0.13, 0.17], 0.7, (v) => v)],
];
const page = Buffer.alloc(SIDE * 4 * SIDE * 2 * 3);
LOOKS.forEach((row, down) =>
	row.forEach((look, across) => {
		for (let y = 0; y < SIDE; y++)
			for (let x = 0; x < SIDE * 2; x++) {
				const alone = Math.floor(((x - SIDE) * EDGE * 2) / SIDE);
				const u = x < SIDE ? x : alone < EDGE ? alone : SIDE - EDGE * 2 + alone;
				for (let k = 0; k < 3; k++) page[((down * SIDE + y) * SIDE * 4 + across * SIDE * 2 + x) * 3 + k] = Math.round(255 * Math.min(1, Math.max(0, look(y * SIDE + u, k))));
			}
	}),
);
const file = join(import.meta.dirname, '../public/textures/panes.png');
console.log((await sharp(page, { raw: { width: SIDE * 4, height: SIDE * 2, channels: 3 } }).png({ palette: true, colours: 128, dither: 0, effort: 10 }).toFile(file)).size, 'bytes');
