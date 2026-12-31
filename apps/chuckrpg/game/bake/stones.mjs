// Shrinks photographed stone, wood and iron to the game's texels: the colours of each along the left of one picture, and their heights along the right.
// node bake/stones.mjs <folder>, where ambientCG's materials below are unpacked at 1K as PNG. They are CC0 and not in git.
import { join } from 'node:path';
import sharp from 'sharp';

const SIDE = 256;
/** Steps a colour's channel can take: few, or the stone looks like the photograph it is. */
const SHADES = 28;
/** In the order `Photo` in src/room.ts has them. `wide` and `high` are the texels one photograph takes, and `mean` what each is brought to, for torches to light alike. `upright` turns a photograph whose boards lie flat, `boards` is how many texels wide each is, for the gaps between them to be made deep and dark, and `tint` is by channel. */
const STONES = [
	{ name: 'Rock064', wide: 168, high: 168, mean: 84, contrast: 1.3 },
	{ name: 'PavingStones138', wide: 128, high: 256, mean: 78, contrast: 1.3 },
	{ name: 'Rock030', wide: 256, high: 256, mean: 70, contrast: 1.5 },
	{ name: 'Planks037A', wide: 256, high: 256, mean: 66, contrast: 1.35, upright: true, boards: 16 },
	{ name: 'Wood060', wide: 256, high: 256, mean: 60, contrast: 1.2, upright: true },
	{ name: 'Metal055A', wide: 256, high: 256, mean: 56, contrast: 3.2, tint: [0.88, 1, 1.2] },
];
/** How far apart the patches of a tile are laid, and how much two of them share. */
const STRIDE = 64;
const SHARED = 20;

const folder = process.argv[2];
if (!folder) throw new Error('which folder?');

/** A map in texels. The last halving leans to one texel of four, which leaves some of the grain that blending takes. */
async function small({ name, wide, high, upright }, what) {
	const file = join(folder, `${name}_1K-PNG`, `${name}_1K-PNG_${what}.png`);
	const [space, channels, over] = what === 'Color' ? ['srgb', 3, 2] : ['b-w', 1, 1];
	const one = await sharp(file).rotate(upright ? 90 : 0).median(what === 'Color' || upright ? 1 : 5).resize(wide * over, high * over, { fit: 'fill' }).toColourspace(space).removeAlpha().raw({ depth: 'uchar' }).toBuffer();
	const out = new Float32Array(wide * high * channels);
	const at = (x, y, c) => one[(y * wide * over + x) * channels + c];
	for (let y = 0; y < high; y++)
		for (let x = 0; x < wide; x++)
			for (let c = 0; c < channels; c++) {
				const [px, py, end] = [x * over, y * over, over - 1];
				out[(y * wide + x) * channels + c] = (3 * at(px, py, c) + at(px + end, py, c) + at(px, py + end, c) + at(px + end, py + end, c)) / 6;
			}
	return out;
}

let seed = 7;
const random = () => (seed = (Math.imul(seed, 1103515245) + 12345) >>> 0) / 2 ** 32;

/** Where along each line across a shared strip the cut goes, so that it is seen least. `cost(i, j)` is for line `i`, `j` into the strip. */
function seam(lines, cost) {
	const sum = [];
	for (let i = 0; i < lines; i++) sum.push(Array.from({ length: SHARED }, (_, j) => cost(i, j) + (i ? Math.min(...[j - 1, j, j + 1].map((k) => sum[i - 1][k] ?? Infinity)) : 0)));
	const cut = [];
	for (let i = lines - 1, at = -1; i >= 0; i--) {
		const near = at < 0 ? sum[i].keys() : [at - 1, at, at + 1].filter((k) => k >= 0 && k < SHARED);
		at = [...near].reduce((a, b) => (sum[i][b] < sum[i][a] ? b : a));
		cut[i] = at;
	}
	return cut;
}

/** A tile of the same stones laid differently, which goes on into itself on every side. `texels` are four numbers each: a colour and a height. */
function quilt(texels, wide, high) {
	const size = STRIDE + SHARED;
	const out = new Float32Array(SIDE * SIDE * 4);
	const laid = new Uint8Array(SIDE * SIDE);
	const from = (x, y) => ((y % high) * wide + (x % wide)) * 4;
	const to = (x, y) => (y % SIDE) * SIDE + (x % SIDE);
	const apart = (i, o) => (texels[i] - out[o]) ** 2 + (texels[i + 1] - out[o + 1]) ** 2 + (texels[i + 2] - out[o + 2]) ** 2 + 2 * (texels[i + 3] - out[o + 3]) ** 2;
	// What has fallen on the stones is pink, and is left out where it can be.
	const pink = new Float32Array(wide * high);
	for (let i = 0; i < pink.length; i++) pink[i] = texels[i * 4] > 95 && texels[i * 4 + 2] > texels[i * 4] * 0.72 && texels[i * 4] > texels[i * 4 + 1] * 1.1 ? 1 : 0;
	for (let y0 = 0; y0 < SIDE; y0 += STRIDE)
		for (let x0 = 0; x0 < SIDE; x0 += STRIDE) {
			const shared = [];
			for (let y = 0; y < size; y += 2) for (let x = 0; x < size; x += 2) if (laid[to(x0 + x, y0 + y)]) shared.push([x, y, to(x0 + x, y0 + y) * 4]);
			let best = { cost: Infinity };
			for (let sy = 0; sy < high; sy += 2)
				for (let sx = 0; sx < wide; sx += 2) {
					let cost = random() * 60 * shared.length;
					for (let y = 0; y < size; y += 6) for (let x = 0; x < size; x += 6) cost += pink[from(sx + x, sy + y) / 4] * 40000;
					for (const [x, y, o] of shared) {
						cost += apart(from(sx + x, sy + y), o);
						if (cost >= best.cost) break;
					}
					if (cost < best.cost) best = { cost, sx, sy };
				}
			const { sx, sy } = best;
			const cost = (x, y) => apart(from(sx + x, sy + y), to(x0 + x, y0 + y) * 4);
			const has = (x, y) => laid[to(x0 + x, y0 + y)];
			const middle = size >> 1;
			const left = has(0, middle) && seam(size, (i, j) => cost(j, i));
			const right = has(size - 1, middle) && seam(size, (i, j) => cost(STRIDE + j, i));
			const top = has(middle, 0) && seam(size, (i, j) => cost(i, j));
			const under = has(middle, size - 1) && seam(size, (i, j) => cost(i, STRIDE + j));
			for (let y = 0; y < size; y++)
				for (let x = 0; x < size; x++) {
					const kept = (left && x < left[y]) || (right && x > STRIDE + right[y]) || (top && y < top[x]) || (under && y > STRIDE + under[x]);
					const o = to(x0 + x, y0 + y);
					if (kept && laid[o]) continue;
					for (let c = 0; c < 4; c++) out[o * 4 + c] = texels[from(sx + x, sy + y) + c];
					laid[o] = 1;
				}
		}
	return out;
}

const row = SIDE * STONES.length * 2;
const page = Buffer.alloc(row * SIDE * 3);
const step = (v, steps) => Math.round((Math.round(Math.min(1, Math.max(0, v)) * steps) / steps) * 255);
for (const [n, stone] of STONES.entries()) {
	const { wide, high: tall, boards = 0, tint = [1, 1, 1] } = stone;
	const [colour, height] = await Promise.all([small(stone, 'Color'), small(stone, 'Displacement')]);
	const mean = colour.reduce((sum, c) => sum + c, 0) / colour.length;
	const sorted = height.slice().sort();
	const [low, top] = [0.04, 0.97].map((share) => sorted[Math.floor(share * (sorted.length - 1))]);
	const texels = new Float32Array(wide * tall * 4);
	for (let i = 0; i < wide * tall; i++) texels.set([...colour.subarray(i * 3, i * 3 + 3), ((height[i] - low) / (top - low)) * 255], i * 4);
	const tile = wide === SIDE && tall === SIDE ? texels : quilt(texels, wide, tall);
	for (let y = 0; y < SIDE; y++)
		for (let x = 0; x < SIDE; x++) {
			const i = (y * SIDE + x) * 4;
			const gap = boards ? ([1, 0.4][x % boards] ?? 0) : 0;
			const lit = 1 - gap * 0.75;
			const high = boards ? (1 - gap) * (0.5 + tile[i + 3] / 510) : tile[i + 3] / 255;
			for (let c = 0; c < 3; c++) {
				page[(y * row + n * SIDE + x) * 3 + c] = step((((tile[i + c] / mean - 1) * stone.contrast + 1) * stone.mean * lit * tint[c]) / 255, SHADES);
				page[(y * row + (STONES.length + n) * SIDE + x) * 3 + c] = step(high, 255);
			}
		}
}
await sharp(page, { raw: { width: row, height: SIDE, channels: 3 } }).png({ compressionLevel: 9 }).toFile('public/textures/stones.png');
