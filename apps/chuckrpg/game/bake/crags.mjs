// Shrinks photographed cliffs, scree and high turf to the game's texels, side by side in public/textures/crags.png, and which way
// they face and how high they stand out in crags-relief.png: along the picture's right, along its top, and out of it.
// node bake/crags.mjs <folder>, where Poly Haven's pictures below lie at 1K as <name>.jpg, <name>_nor_gl.jpg and <name>_Displacement.jpg. They are CC0 and not in git.
import { join } from 'node:path';
import sharp from 'sharp';

const SIDE = 256;
/** Steps a colour's channel can take, as in stones.mjs. */
const SHADES = 32;
/** In the order `Layer` in src/day.ts has them. `mean` is the colour each is brought to, and `grey` how much of its own is lost. */
const CRAGS = [
	{ name: 'marble_cliff_06', mean: [82, 80, 76], contrast: 1.0, grey: 0.75 },
	{ name: 'marble_cliff_05', mean: [84, 83, 82], contrast: 1.9, grey: 0.6 },
	{ name: 'rock_ground_02', mean: [84, 80, 73], contrast: 1.25, grey: 0.5 },
	{ name: 'aerial_rocks_02', mean: [74, 74, 46], contrast: 1.05, grey: 0.15 },
];
const folder = process.argv[2];
if (!folder) throw new Error('which folder?');

const row = SIDE * CRAGS.length;
const [page, relief] = [0, 1].map(() => Buffer.alloc(row * SIDE * 3));
const small = (file) => sharp(join(folder, file)).resize(SIDE, SIDE, { fit: 'fill' }).removeAlpha().toColourspace('srgb').raw().toBuffer();
for (const [n, { name, mean, contrast, grey }] of CRAGS.entries()) {
	const one = await small(`${name}.jpg`);
	// What is broadly lighter or darker would be seen again in every tile.
	const tiled = await sharp(one, { raw: { width: SIDE, height: SIDE, channels: 3 } }).extend({ top: SIDE, bottom: SIDE, left: SIDE, right: SIDE, extendWith: 'repeat' }).png().toBuffer();
	const broad = await sharp(tiled).blur(44).extract({ left: SIDE, top: SIDE, width: SIDE, height: SIDE }).removeAlpha().raw().toBuffer();
	const [faces, stands] = [await small(`${name}_nor_gl.jpg`), await small(`${name}_Displacement.jpg`)];
	const heights = Array.from({ length: SIDE * SIDE }, (_, i) => stands[i * 3]);
	const sorted = heights.slice().sort((a, b) => a - b);
	const [low, top] = [0.03, 0.97].map((share) => sorted[Math.floor(share * (sorted.length - 1))]);
	// A picture that leans as a whole would light every tile from one side.
	const leans = [0, 1].map((c) => heights.reduce((sum, _, i) => sum + faces[i * 3 + c], 0) / heights.length);
	for (let i = 0; i < SIDE * SIDE; i++) {
		const own = [0, 1, 2].map((c) => one[i * 3 + c] / Math.max(8, broad[i * 3 + c]));
		const light = own[0] * 0.3 + own[1] * 0.55 + own[2] * 0.15;
		const to = (Math.floor(i / SIDE) * row + n * SIDE + (i % SIDE)) * 3;
		for (const c of [0, 1]) relief[to + c] = Math.min(255, Math.max(0, Math.round(128 + faces[i * 3 + c] - leans[c])));
		relief[to + 2] = Math.min(255, Math.max(0, Math.round(((heights[i] - low) / (top - low)) * 255)));
		own.forEach((v, c) => {
			const k = Math.max(0.12, 1 + (light + (v - light) * (1 - grey) - 1) * contrast);
			page[to + c] = Math.min(255, Math.round((Math.round((mean[c] * k * SHADES) / 255) * 255) / SHADES));
		});
	}
}
for (const [what, name] of [[page, 'crags'], [relief, 'crags-relief']]) await sharp(what, { raw: { width: row, height: SIDE, channels: 3 } }).png({ compressionLevel: 9 }).toFile(`public/textures/${name}.png`);
