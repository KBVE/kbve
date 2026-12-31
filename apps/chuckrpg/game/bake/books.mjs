// Cuts the spines, covers and page edges out of FrodoUndead's "Antique Book Set" and shrinks them to the game's texels, on one tile.
// node bake/books.mjs <folder>, where its textures are. It is CC BY 4.0, credited in public/CREDITS.txt, and not in git.
import { join } from 'node:path';
import sharp from 'sharp';

const SIDE = 256;
const HIGH = 96;
const LOW = 64;
const SHADES = 28;
/** Where each is in the picture: left, top, right and bottom, as shares of 1932, and whether it lies on its side. Widths are `SPINES` in src/books.ts. */
const ROWS = [
	[[162, 402, 210, 636], [157, 648, 213, 888], [162, 1170, 213, 1418], [164, 1434, 203, 1644], [163, 1654, 202, 1928], [556, 364, 579, 620], [539, 634, 589, 882], [554, 1160, 577, 1400], [538, 1660, 600, 1926], [963, 150, 999, 434], [966, 729, 1001, 1010], [966, 1024, 990, 1346]],
	[[1392, 284, 1414, 546], [1390, 564, 1424, 818], [1389, 836, 1423, 1100], [1380, 1118, 1434, 1364], [1366, 1386, 1448, 1630], [1352, 1654, 1392, 1926], [1702, 1714, 1770, 1926], [1620, 992, 1924, 1048, true], [1620, 1461, 1920, 1502, true], [156, 152, 189, 390], [556, 898, 580, 1148], [180, 908, 196, 1148]],
];
const COVERS = [[10, 1180, 125, 1410], [225, 655, 360, 885], [1010, 1030, 1185, 1340], [385, 370, 550, 615], [1205, 1120, 1345, 1360]];
const COVER = 48;
const PAGES = [20, 15, 1180, 130];

const folder = process.argv[2];
if (!folder) throw new Error('which folder?');
const file = join(folder, 'Albedo.png');
const scale = (await sharp(file).metadata()).width / 1932;

async function cut([x0, y0, x1, y1, lies], wide, high) {
	const [left, top, width, height] = [x0, y0, x1 - x0, y1 - y0].map((v) => Math.round(v * scale));
	const w = wide ?? Math.max(8, Math.round((lies ? height / width : width / height) * HIGH));
	const one = await sharp(file).extract({ left, top, width, height }).flatten({ background: '#3a2c20' }).toBuffer();
	const data = await sharp(one).rotate(lies ? 90 : 0).resize(w, high, { fit: 'fill' }).removeAlpha().raw().toBuffer();
	return { data, w };
}

const page = Buffer.alloc(SIDE * SIDE * 3);
/** Dulled, and darker toward both sides of a spine, which is round. */
function lay({ data, w }, at, top, high, round) {
	for (let y = 0; y < high; y++)
		for (let x = 0; x < w; x++) {
			const i = (y * w + x) * 3;
			const grey = data[i] * 0.3 + data[i + 1] * 0.55 + data[i + 2] * 0.15;
			const side = Math.abs(((x + 0.5) / w) * 2 - 1);
			const lit = 0.98 * (round ? 1.06 - 0.42 * side ** 3 : 1) * (y < 1 || y >= high - 1 ? 0.7 : 1);
			for (let c = 0; c < 3; c++) {
				const v = (((grey + (data[i + c] - grey) * 1.15) / 255 - 0.4) * 1.2 + 0.4) * lit;
				page[((top + y) * SIDE + at + x) * 3 + c] = Math.round((Math.round(Math.min(1, Math.max(0, v)) * SHADES) / SHADES) * 255);
			}
		}
}

for (const [r, row] of ROWS.entries()) {
	let at = 0;
	const wide = [];
	for (const spine of row) {
		const one = await cut(spine, undefined, HIGH);
		if (at + one.w > SIDE) throw new Error(`row ${r} is full at ${wide.length}`);
		lay(one, at, r * HIGH, HIGH, true);
		at += one.w;
		wide.push(one.w);
	}
	console.log(`[${wide.join(', ')}], // ${at}`);
}
for (const [i, cover] of COVERS.entries()) lay(await cut(cover, COVER, LOW), i * COVER, HIGH * 2, LOW, false);
lay({ ...(await cut([...PAGES, true], SIDE - COVERS.length * COVER, LOW)) }, COVERS.length * COVER, HIGH * 2, LOW, false);
await sharp(page, { raw: { width: SIDE, height: SIDE, channels: 3 } }).png({ compressionLevel: 9 }).toFile('public/textures/books.png');
