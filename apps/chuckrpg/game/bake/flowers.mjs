// The valley's flowers and what grows under its trees, out of two Unreal projects (see public/CREDITS.txt): src/flora.json has their shapes and where their heads are,
// textures/flowers.png the page they share. What grows in the tarn is in src/reeds.json and textures/reeds.png. Needs Unreal 5.8.
//   node bake/flowers.mjs <Stylescape's folder> <the folder with Wildlands' Content>, or: node bake/flowers.mjs --from <what the editor wrote>
import { execFileSync } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { homedir, tmpdir } from 'node:os';
import { join } from 'node:path';
import { NodeIO } from '@gltf-transform/core';
import { ALL_EXTENSIONS } from '@gltf-transform/extensions';
import { MeshoptSimplifier } from 'meshoptimizer';
import sharp from 'sharp';

const here = import.meta.dirname;
const EDITOR = join(homedir(), 'Games/UE_5.8/Engine/Binaries/Mac/UnrealEditor.app/Contents/MacOS/UnrealEditor');
const [STYLE, WILD] = ['/Game/StylescapeHD/Foliage', '/Game/Wildlands'];
/** The side of each project's picture on the page, in texels. */
const PAGE = 256;
/** Each: its mesh, which picture of the page it is on, how large it stands, how many of it stand together, the most triangles of one, and of flowers how wide a head is, in metres, and where on its picture petals are, from the upper left. Of a bush of many small leaves one in `leaves` is kept, and of its fruit, which has its own place on the picture, one in `fruits`; what is kept is larger for it. Which corners are its fruit is kept, for one that was picked bare. */
const KINDS = [
	{ name: 'lupin', mesh: `${STYLE}/Grassland/SM_Flower_Pink_04`, half: 0, size: 0.88, head: 0.08, petals: [[0, 0, 0.32, 0.56]], tall: true },
	{ name: 'poppy', mesh: `${STYLE}/Grassland/SM_Flower_Red_04`, half: 0, size: 0.92, head: 0.15, petals: [[0.32, 0, 0.64, 0.67]] },
	{ name: 'daisy', mesh: `${STYLE}/Grassland/SM_Flower_White_04`, half: 0, size: 1, head: 0.1, petals: [[0.25, 0.78, 0.64, 1]] },
	{ name: 'hyacinth', mesh: `${WILD}/MESH/SM_Blu_Flower`, half: 1, size: 0.9, most: 380, head: 0.08, petals: [[0.44, 0.81, 0.76, 1]], tall: true },
	{ name: 'yarrow', mesh: `${WILD}/MESH/SM_White_Flower`, half: 1, size: 0.95, most: 520, head: 0.07, petals: [[0.6, 0.35, 0.78, 0.53]] },
	{ name: 'anemone', mesh: `${WILD}/MESH/SM_Pink_Flower`, half: 1, size: 1.4, copies: 3, head: 0.13, petals: [[0.33, 0.5, 0.5, 0.67]] },
	{ name: 'oats', mesh: `${WILD}/MESH/SM_earn_1`, half: 1, size: 1.05, most: 150, copies: 2 },
	{ name: 'fern', mesh: `${STYLE}/Alpine/SM_Fern_01`, half: 2, size: 0.62, most: 180 },
	{ name: 'broadleaf', mesh: `${STYLE}/Forest/SM_ForestPlant_A_04`, half: 3, size: 0.95 },
	{ name: 'nettle', mesh: `${STYLE}/Forest/SM_ForestPlant_B_02`, half: 3, size: 0.8, most: 300 },
	{ name: 'blueberry', mesh: `${WILD}/MESH/SM_Barry_Bush`, half: 1, size: 1, most: 900, thin: { leaves: 9, fruit: [0.44, 0.8, 0.76, 1], fruits: 3 } },
	{ name: 'strawberry', mesh: `${WILD}/MESH/SM_Stawbarry_Bush`, half: 1, size: 0.75, most: 900, thin: { leaves: 6, fruit: [0, 0.7, 0.45, 1], fruits: 1 } },
	{ name: 'shrub', mesh: `${STYLE}/Forest/SM_ForestBush_01`, half: 5, size: 0.74 },
	{ name: 'toadstool', mesh: `${WILD}/MESH/Mushrooms/SM_Single_Mushroom_Red`, half: 4, size: 0.55, most: 160 },
	{ name: 'mushroom', mesh: `${WILD}/MESH/Mushrooms/SM_Mushrooms_Brown_White`, half: 4, size: 0.5, most: 200 },
];
/** What grows in the tarn. What floats has no stem. */
const LAKE = [
	...[1, 3, 4].map((n) => ({ name: 'bulrush', mesh: `${STYLE}/Grassland/SM_Bulrush_0${n}`, half: 0, size: 1.1, most: 210 })),
	...[1, 2].map((n) => ({ name: 'lily', mesh: `${STYLE}/Grassland/SM_WaterLily_Patch_0${n}`, half: 1, size: 1.15, most: 200, floats: true })),
];
/** Colours as the valley's sun wants them: how strong, how bright, and how much of red, green and blue. It would burn pale petals out to white. */
const [PETALS, LEAVES, FRONDS, SHRUBS, CAPS, REEDS, LILIES] = [[1.5, 0.6], [1.35, 0.92], [1.2, 0.92, [0.86, 1, 0.86]], [1.25, 0.95, [0.9, 1, 0.9]], [1.2, 0.62], [1.3, 0.76], [1.25, 0.62]];
/** The page's pictures, side by side: each one's colours, where it is cut away if it is, and its tone. */
const PAGES = [
	[`${STYLE}/Textures/Flower/T_Flower_D`, `${STYLE}/Textures/Flower/T_Flower_R_SS_AO_OM`, PETALS],
	[`${WILD}/TEXTURE/Bush_Flowers/T_Grass_leaves_Base_Color`, null, PETALS],
	[`${STYLE}/Textures/Fern/T_Fern_D`, `${STYLE}/Textures/Fern/T_Fern_R_SS_AO_OM`, FRONDS],
	[`${STYLE}/Textures/ForestPlant/T_ForestPlant_D`, `${STYLE}/Textures/ForestPlant/T_ForestPlant_R_SS_AO_OM`, LEAVES],
	[`${WILD}/TEXTURE/Mushrooms/T_Mushrooms_BaseColor`, null, CAPS],
	[`${STYLE}/Textures/ForestBush/T_ForestBush_D`, `${STYLE}/Textures/ForestBush/T_ForestBush_R_SS_AO_OM`, SHRUBS],
];
const LAKES = [
	[`${STYLE}/Textures/Bulrush/T_Bulrush_D`, null, REEDS],
	[`${STYLE}/Textures/WaterLily/T_Lily_D`, null, LILIES],
];
const WIDE = PAGE * PAGES.length;
const PICTURES = [...PAGES, ...LAKES].flatMap(([color, holes]) => [color, ...(holes ? [holes] : [])]);

const last = (path) => path.split('/').at(-1);
function exported(style, wild) {
	const work = mkdtempSync(join(tmpdir(), 'flowers-'));
	const out = join(work, 'out');
	for (const d of ['host/Content', 'out']) mkdirSync(join(work, d), { recursive: true });
	// The projects are left as they are: the editor writes only beside clones of them.
	writeFileSync(join(work, 'host/Flowers.uproject'), JSON.stringify({ FileVersion: 3, EngineAssociation: '5.8', Plugins: ['PythonScriptPlugin', 'GLTFExporter'].map((Name) => ({ Name, Enabled: true })) }));
	for (const from of [join(style, 'Content/StylescapeHD'), join(wild, 'Content/Wildlands')]) execFileSync('cp', ['-Rc', from, join(work, 'host/Content/')]);
	execFileSync(EDITOR, [join(work, 'host/Flowers.uproject'), '-run=pythonscript', `-script=${join(here, 'flowers_export.py')}`, '-nullrhi', '-unattended', '-nosplash', '-nosound'], { env: { ...process.env, FLOWERS_OUT: out, FLOWERS: JSON.stringify({ meshes: [...KINDS, ...LAKE].map((k) => k.mesh), pictures: PICTURES }) }, stdio: 'ignore' });
	return { out, done: () => rmSync(work, { recursive: true }) };
}
const { out, done } = process.argv[2] === '--from' ? { out: process.argv[3], done: () => {} } : exported(process.argv[2], process.argv[3]);
for (const f of [...[...KINDS, ...LAKE].map((k) => `${last(k.mesh)}.glb`), ...PICTURES.map((p) => `${last(p)}.png`)]) if (!existsSync(join(out, f))) throw new Error(`the editor did not write ${f}`);

const picture = (name) => sharp(join(out, `${name}.png`));
const small = (s) => s.resize(PAGE, PAGE, { kernel: 'lanczos3' }).raw().toBuffer();
async function paged(pages) {
	const wide = PAGE * pages.length;
	const page = Buffer.alloc(wide * PAGE * 4);
	for (const [k, [color, cut, [strong, bright, tint = [1, 1, 1]]]] of pages.entries()) {
		const [from, holes] = await Promise.all([small(picture(last(color)).removeAlpha()), cut && small(picture(last(cut)).extractChannel(3))]);
		for (let i = 0; i < PAGE * PAGE; i++) {
			const [r, g, b] = from.subarray(i * 3, i * 3 + 3);
			const grey = r * 0.3 + g * 0.55 + b * 0.15;
			page.set([...[r, g, b].map((v, c) => Math.max(0, Math.min(255, (grey + (v - grey) * strong) * bright * tint[c]))), !holes || holes[i] > 100 ? 255 : 0], (Math.floor(i / PAGE) * wide + k * PAGE + (i % PAGE)) * 4);
		}
	}
	return page;
}
const page = await paged(PAGES);

await MeshoptSimplifier.ready;
const io = new NodeIO().registerExtensions(ALL_EXTENSIONS);
/** Fewer and larger leaves and fruits: each is a part that hangs together, and grows about its middle. Stems are parts too, and longer. */
function thinned(index, at, lie, { leaves, fruit, fruits }) {
	const places = new Map();
	const spot = Array.from({ length: at.length / 3 }, (_, i) => {
		const key = at.slice(i * 3, i * 3 + 3).join();
		return places.get(key) ?? (places.set(key, places.size), places.size - 1);
	});
	const by = [...places.values()];
	const root = (i) => (by[i] === i ? i : (by[i] = root(by[i])));
	for (let i = 0; i < index.length; i += 3) for (const k of [1, 2]) by[root(spot[index[i + k]])] = root(spot[index[i]]);
	const parts = new Map();
	for (let i = 0; i < index.length; i += 3) {
		const k = root(spot[index[i]]);
		parts.set(k, [...(parts.get(k) ?? []), ...index.slice(i, i + 3)]);
	}
	const count = [0, 0];
	return [...parts.values()].flatMap((part) => {
		const own = [...new Set(part)];
		const middle = [0, 1, 2].map((c) => own.reduce((sum, i) => sum + at[i * 3 + c], 0) / own.length);
		if (Math.max(...own.map((i) => Math.hypot(...middle.map((m, c) => at[i * 3 + c] - m)))) > 0.1) return part;
		const [u, v] = [0, 1].map((c) => own.reduce((sum, i) => sum + lie[i * 2 + c] - Math.floor(lie[i * 2 + c]), 0) / own.length);
		const ripe = u >= fruit[0] && u <= fruit[2] && v >= fruit[1] && v <= fruit[3];
		const every = ripe ? fruits : leaves;
		if (count[+ripe]++ % every) return [];
		const grows = Math.sqrt(every) * (ripe ? 1 : 0.92);
		for (const i of own) for (let c = 0; c < 3; c++) at[i * 3 + c] = middle[c] + (at[i * 3 + c] - middle[c]) * grows;
		return part;
	});
}
async function shaped({ mesh, half, size, copies = 1, most = Infinity, head, petals = [], tall, floats, thin }, pages = PAGES) {
	const doc = await io.read(join(out, `${last(mesh)}.glb`));
	const [p] = doc.getRoot().listMeshes()[0].listPrimitives();
	const [position, uv] = [p.getAttribute('POSITION'), p.getAttribute('TEXCOORD_0')];
	const corners = new Map();
	const [at, lie] = [[], []];
	let index = Array.from(p.getIndices().getArray(), (i) => {
		const [a, b] = [position.getElement(i, []), uv.getElement(i, [])];
		const key = [...a, ...b].map((v) => v.toFixed(4)).join();
		if (!corners.has(key)) {
			corners.set(key, at.length / 3);
			at.push(...a);
			lie.push(...b);
		}
		return corners.get(key);
	});
	if (floats) index = index.filter((_, i) => [0, 1, 2].every((k) => at[index[i - (i % 3) + k] * 3 + 1] > -0.02));
	if (thin) index = thinned(index, at, lie, thin);
	if (index.length / 3 > most) index = Array.from(MeshoptSimplifier.simplifyWithAttributes(Uint32Array.from(index), Float32Array.from(at), 3, Float32Array.from(lie), 2, [0.4, 0.4], null, most * 3, 0.2)[0]);
	const used = [...new Set(index)];
	const turned = (k) => {
		const [c, s, off] = [Math.cos(k * 2.4), Math.sin(k * 2.4), k ? 0.1 : 0];
		const grown = size * (1 - k * 0.12);
		return ([x, y, z]) => [(x * c - z * s) * grown + off * c, Math.max(-0.02, y * grown), (x * s + z * c) * grown + off * s];
	};
	const all = Array.from({ length: copies }, (_, k) => used.map((i) => turned(k)(at.slice(i * 3, i * 3 + 3)))).flat();
	const lies = Array.from({ length: copies }, () => used.map((i) => [lie[i * 2] - Math.floor(lie[i * 2]), lie[i * 2 + 1] - Math.floor(lie[i * 2 + 1])])).flat();
	const from = new Map(used.map((v, i) => [v, i]));
	const faces = Array.from({ length: copies }, (_, k) => index.map((i) => from.get(i) + k * used.length)).flat();
	// A head is where petals are close together: their middle, as high as the highest of them.
	const heads = [];
	const petal = ([u, v]) => petals.some(([a, b, c, d]) => u >= a && u <= c && v >= b && v <= d);
	for (const [x, y, z] of all.filter((_, i) => petal(lies[i])).sort((a, b) => b[1] - a[1])) {
		const near = heads.find((h) => Math.hypot(h.sum[0] / h.n - x, h.sum[1] / h.n - z) < head && (tall || h.top - y < head * 1.5));
		if (near) [near.sum[0], near.sum[1], near.n] = [near.sum[0] + x, near.sum[1] + z, near.n + 1];
		else heads.push({ top: y, sum: [x, z], n: 1 });
	}
	// Fruit hangs apart from what bears it: each part of the shape is one by where the middle of it lies on the picture.
	const part = all.map((_, i) => i);
	const root = (i) => (part[i] === i ? i : (part[i] = root(part[i])));
	for (let f = 0; f < faces.length; f += 3) for (const k of [1, 2]) part[root(faces[f + k])] = root(faces[f]);
	const parts = Map.groupBy(all.keys(), root);
	const ripe = [...(thin ? parts.values() : [])].flatMap((own) => {
		const [u, v] = [0, 1].map((c) => own.reduce((sum, i) => sum + lies[i][c], 0) / own.length);
		const [x, y, z] = [0, 1, 2].map((c) => Math.max(...own.map((i) => all[i][c])) - Math.min(...own.map((i) => all[i][c])));
		return Math.hypot(x, y, z) < 0.12 && u >= thin.fruit[0] && u <= thin.fruit[2] && v >= thin.fruit[1] && v <= thin.fruit[3] ? own : [];
	}).sort((a, b) => a - b);
	return { all, ripe, lies: lies.map(([u, v]) => [(u + half) / pages.length, v]), faces, heads: heads.filter((h) => h.n > 2).map((h) => [h.sum[0] / h.n, h.top, h.sum[1] / h.n]) };
}

const flora = [];
for (const kind of KINDS) {
	const made = await shaped(kind);
	const high = Math.max(...made.all.map((p) => p[1]));
	const wide = 2 * Math.max(...made.all.map((p) => Math.abs(p[0])));
	const mm = (v) => Math.round(v * 1000);
	flora.push({ name: kind.name, ...(kind.thin && { dense: true, fruit: made.ripe }), card: [mm(wide * (96 / 92)), mm(high * (96 / 93))], heads: made.heads.map((h) => h.map(mm)), at: made.all.flatMap((p) => p.map(mm)), uv: made.lies.flatMap(([u, v]) => [Math.round(u * 4096), Math.round(v * 4096)]), index: made.faces });
	console.log(kind.name, made.faces.length / 3, 'triangles', made.all.length, 'corners', made.heads.length, 'heads', `${wide.toFixed(2)} x ${high.toFixed(2)} m`);
}
const lake = [];
for (const kind of LAKE) {
	const { all, lies, faces } = await shaped(kind, LAKES);
	lake.push({ name: kind.name, at: all.flatMap((p) => p.map((v) => Math.round(v * 1000))), uv: lies.flatMap(([u, v]) => [Math.round(u * 4096), Math.round(v * 4096)]), index: faces });
	console.log(kind.name, faces.length / 3, 'triangles', all.length, 'corners');
}
const files = [join(here, '../src/flora.json'), join(here, '../public/textures/flowers.png'), join(here, '../src/reeds.json'), join(here, '../public/textures/reeds.png')];
writeFileSync(files[0], `${JSON.stringify(flora)}\n`);
await sharp(page, { raw: { width: WIDE, height: PAGE, channels: 4 } }).png({ palette: true, colours: 255, dither: 0.4 }).toFile(files[1]);
writeFileSync(files[2], `${JSON.stringify(lake)}\n`);
await sharp(await paged(LAKES), { raw: { width: PAGE * LAKES.length, height: PAGE, channels: 4 } }).png({ palette: true, colours: 200, dither: 0.4 }).toFile(files[3]);
for (const f of files) console.log(`${f}: ${(statSync(f).size / 1024).toFixed(0)} KB`);
done();
