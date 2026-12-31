// Shrinks photographed bark to the game's texels: the colours of each kind along the top of one picture, and their heights along the bottom.
// node bake/bark.mjs <folder>, with Poly Haven's 1K PNG maps in it as <name>_diff.png and <name>_disp.png. They are CC0 and not in git.
import { join } from 'node:path';
import sharp from 'sharp';

const SIDE = 256;
const SHADES = 40;
/** In the order `BARKS` in src/forest.ts has them. `mean` is what each is brought to, for the sun to light alike, and `hue` how much of its own colours it keeps. */
const KINDS = [
	{ name: 'bark_brown_02', mean: 102, contrast: 1.3, hue: 0.5 },
	{ name: 'bark_willow_02', mean: 98, contrast: 1.15, hue: 0.8 },
];
/** How wide about a texel is looked at for what is light or high there as a whole. That is taken out, or it would be seen to repeat up a trunk. */
const ROUND = { tone: 20, height: 7 };
const folder = process.argv[2];
if (!folder) throw new Error('which folder?');

const at = (x, y) => ((y + SIDE) % SIDE) * SIDE + ((x + SIDE) % SIDE);
/** Blurred over the edges, as a tile goes on. */
function broad(all, round) {
	const along = (from, dx, dy) =>
		from.map((_, i) => {
			let sum = 0;
			for (let k = -round; k <= round; k++) sum += from[at((i % SIDE) + k * dx, Math.floor(i / SIDE) + k * dy)];
			return sum / (round * 2 + 1);
		});
	let out = all;
	for (let n = 0; n < 2; n++) out = along(along(out, 1, 0), 0, 1);
	return out;
}

const row = SIDE * KINDS.length;
const page = Buffer.alloc(row * SIDE * 2 * 3);
const byte = (v) => Math.round(Math.min(255, Math.max(0, v)));
for (const [n, { name, mean, contrast, hue }] of KINDS.entries()) {
	const read = async (what, space) => {
		const { data, info } = await sharp(join(folder, `${name}_${what}.png`)).removeAlpha().resize(SIDE, SIDE, { kernel: 'lanczos3' }).toColourspace(space).raw({ depth: 'uchar' }).toBuffer({ resolveWithObject: true });
		return (c) => Float32Array.from({ length: SIDE * SIDE }, (_, i) => data[i * info.channels + c]);
	};
	const [color, disp] = await Promise.all([read('diff', 'srgb'), read('disp', 'b-w')]);
	const tints = [0, 1, 2].map(color);
	const grey = tints[0].map((_, i) => Math.max(1, (tints[0][i] + tints[1][i] + tints[2][i]) / 3));
	const [whole, high] = [broad(grey, ROUND.tone), disp(0)];
	const under = broad(high, ROUND.height);
	const flat = high.map((v, i) => v - under[i]);
	const sorted = flat.slice().sort();
	const [low, top] = [0.01, 0.99].map((share) => sorted[Math.floor(share * (sorted.length - 1))]);
	const own = tints.map((t) => t.reduce((sum, v, i) => sum + v / grey[i], 0) / t.length);
	for (let i = 0; i < SIDE * SIDE; i++) {
		const [x, y] = [i % SIDE, Math.floor(i / SIDE)];
		const tone = ((grey[i] / whole[i] - 1) * contrast + 1) * mean;
		for (let c = 0; c < 3; c++) {
			const v = tone * (own[c] + (tints[c][i] / grey[i] - own[c]) * hue);
			page[(y * row + n * SIDE + x) * 3 + c] = byte((Math.round((v / 255) * SHADES) / SHADES) * 255);
			page[((y + SIDE) * row + n * SIDE + x) * 3 + c] = byte(((flat[i] - low) / (top - low)) * 255);
		}
	}
}
await sharp(page, { raw: { width: row, height: SIDE * 2, channels: 3 } }).png({ compressionLevel: 9 }).toFile('public/textures/bark.png');
