// Lays the picture of every item in src/rows.ts on public/textures/items.png: the square ones, and under them those in the shape of their cells.
import { join } from 'node:path';
import sharp from 'sharp';
import { itemdb } from '../src/rows.ts';

const here = import.meta.dirname;
const PICTURES = join(here, '../../../kbve/web/public');
const OUT = join(here, '../public/textures/items.png');
/** A picture's side in pixels, how many are in a row, how high a row of long ones is, and a cell's side: `TILE`, `ACROSS` and `LANK` and `DOTS` in src/art.ts. */
const [TILE, ACROSS, LANK, CELL] = [64, 16, 96, 32];

const drawn = Object.entries(itemdb)
	.map(([ref, { img, grid: { width = 1, height = 1 } = {} }]) => {
		if (!img) throw new Error(`${ref}: bake/rows.json does not take its img`);
		const long = width !== height && Math.min(width, height) === 1;
		return { ref, long, file: long ? img.replace(/\.png$/, '.pack.png') : img, size: long ? [width * CELL, height * CELL] : [TILE, TILE] };
	});
const [square, long] = [drawn.filter((d) => !d.long), drawn.filter((d) => d.long)];
const under = Math.ceil(square.length / ACROSS) * TILE;
const lay = (of, high, top) =>
	of.map(async ({ ref, file, size }, i) => {
		const input = join(PICTURES, file);
		const { width, height } = await sharp(input).metadata();
		if (width !== size[0] || height !== size[1]) throw new Error(`${ref}: ${file} is ${width}x${height}, not ${size.join('x')}`);
		return { input, left: (i % ACROSS) * TILE, top: top + Math.floor(i / ACROSS) * high };
	});
const tiles = await Promise.all([...lay(square, TILE, 0), ...lay(long, LANK, under)]);
await sharp({ create: { width: ACROSS * TILE, height: under + Math.ceil(long.length / ACROSS) * LANK, channels: 4, background: '#00000000' } }).composite(tiles).png({ compressionLevel: 9 }).toFile(OUT);
console.log(`${square.length} square, ${long.length} long`);
