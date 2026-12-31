// Makes src/lobster.json, the lobster as it lies on the floor, and its page, from the model named in public/CREDITS.txt.
// node bake/lobster.mjs <folder>, the unpacked model.zip.
import { readFileSync, statSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { MeshoptSimplifier } from 'meshoptimizer';
import sharp from 'sharp';

const here = import.meta.dirname;
const folder = process.argv[2];
if (!folder) throw new Error('which folder?');
/** How long it is with its claws, in metres. */
const LONG = 0.42;
const PAGE = 128;
/** The triangles each part keeps. */
const KEEPS = { Body: 300, Claws: 220, Legs: 70 };

const dae = readFileSync(join(folder, 'model/model.dae'), 'utf8');
const list = (id) => dae.match(new RegExp(`id="${id}-array"[^>]*>([^<]*)<`))[1].trim().split(/\s+/).map(Number);
const parts = [...dae.matchAll(/<node id="Lobster_([A-Za-z]+)[^"]*"[^>]*>\s*<matrix>([^<]*)<\/matrix>\s*<instance_geometry url="#(\w+)"/g)];

await MeshoptSimplifier.ready;
const [at, uv, index] = [[], [], []];
for (const [, name, matrix, id] of parts) {
	const m = matrix.trim().split(/\s+/).map(Number);
	const [p, t] = [list(`${id}-positions`), list(`${id}-tex0`)];
	const block = dae.slice(dae.indexOf(`<geometry id="${id}"`), dae.indexOf('</geometry>', dae.indexOf(`<geometry id="${id}"`)));
	const counts = block.match(/<vcount>([^<]*)</)[1].trim().split(/\s+/).map(Number);
	const inputs = new Set([...block.matchAll(/<input offset="(\d+)"/g)].map((x) => x[1])).size;
	const corners = block.match(/<p>([^<]*)</)[1].trim().split(/\s+/).map(Number).filter((_, i) => i % inputs === 0);
	const faces = [];
	let from = 0;
	for (const n of counts) {
		for (let i = 2; i < n; i++) faces.push(corners[from], corners[from + i - 1], corners[from + i]);
		from += n;
	}
	const spots = new Map();
	const [where, page] = [[], []];
	const own = Array.from({ length: p.length / 3 }, (_, i) => {
		const [x, y, z] = p.slice(i * 3, i * 3 + 3);
		const v = [0, 4, 8].map((r) => m[r] * x + m[r + 1] * y + m[r + 2] * z + m[r + 3]);
		const key = [...v.map((n) => n.toFixed(4)), t[i * 2].toFixed(4), t[i * 2 + 1].toFixed(4)].join();
		if (!spots.has(key)) {
			spots.set(key, where.length / 3);
			where.push(...v);
			page.push(t[i * 2], t[i * 2 + 1]);
		}
		return spots.get(key);
	});
	const all = Uint32Array.from(faces, (i) => own[i]);
	const [kept] = MeshoptSimplifier.simplifyWithAttributes(all, Float32Array.from(where), 3, Float32Array.from(page), 2, [0.4, 0.4], null, KEEPS[name] * 3, 1, ['Permissive']);
	const used = new Map();
	for (const i of kept) {
		if (!used.has(i)) {
			used.set(i, at.length / 3);
			at.push(...where.slice(i * 3, i * 3 + 3));
			uv.push(...page.slice(i * 2, i * 2 + 2));
		}
		index.push(used.get(i));
	}
	console.log(name, all.length / 3, '->', kept.length / 3);
}
const axis = (k) => at.filter((_, i) => i % 3 === k);
const ends = [0, 1, 2].map((k) => [Math.min(...axis(k)), Math.max(...axis(k))]);
console.log('ends', ends);
const scale = (LONG * 1000) / Math.max(...ends.map(([a, b]) => b - a));
const made = { at: at.map((v, i) => Math.round((v - (ends[i % 3][0] + ends[i % 3][1]) / 2) * scale)), uv: uv.map((v) => Math.round(Math.min(1, Math.max(0, v)) * 1000)), index };
const out = join(here, '../src/lobster.json');
writeFileSync(out, `${JSON.stringify(made)}\n`);
const picture = join(here, '../public/textures/lobster.png');
await sharp(join(folder, 'model/textures/lambert1_albedo.jpg')).resize(PAGE, PAGE, { kernel: 'lanczos3' }).png({ palette: true, colours: 48, dither: 0.4 }).toFile(picture);
console.log(index.length / 3, 'triangles', [out, picture].map((f) => `${(statSync(f).size / 1024).toFixed(0)} KB`).join(' '));
