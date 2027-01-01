// Builds the props of models/: node build.mjs [--to dir] [name...]
import { mkdir, readFile, readdir, writeFile } from 'node:fs/promises';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { parseArgs } from 'node:util';
import { filmView, loadMarmor } from 'marmor-3d';

const HERE = dirname(fileURLToPath(import.meta.url));
const MODELS = join(HERE, 'models');
const ENDS = '.marmor';
const OPEN = /^# open$/m;
const LIMITS = /^# most (\d+) triangles, (\d+) pixels, (\d+(?:\.\d+)?) metres$/gm;
const PNG = 0x89504e47;

export const names = async () => (await readdir(MODELS)).filter((f) => f.endsWith(ENDS)).map((f) => f.slice(0, -ENDS.length)).sort();

/** The corners of all that a node and those under it draw, about its parent. */
function corners(json, at) {
	const { children = [], matrix, mesh, rotation, scale = [1, 1, 1], translation = [0, 0, 0] } = json.nodes[at];
	if (matrix || rotation) throw new Error('a node that is turned, whose size is not known');
	const own = (json.meshes[mesh]?.primitives ?? []).flatMap(({ attributes }) => {
		const { min, max } = json.accessors[attributes.POSITION];
		return [min, max];
	});
	return [...own, ...children.flatMap((c) => corners(json, c))].map((p) => p.map((v, k) => v * scale[k] + translation[k]));
}

/** What a glb costs whoever draws it. */
export function weighs(glb) {
	const view = new DataView(glb.buffer, glb.byteOffset, glb.byteLength);
	const long = view.getUint32(12, true);
	const json = JSON.parse(new TextDecoder().decode(glb.subarray(20, 20 + long)));
	const drawn = json.nodes.map((n) => n.mesh).filter((m) => m !== undefined);
	if (new Set(drawn).size < drawn.length) throw new Error('a mesh that is drawn more than once');
	const parts = json.meshes.flatMap((m) => m.primitives);
	if (parts.some((p) => (p.mode ?? 4) !== 4)) throw new Error('a mesh that is not of triangles');
	const all = json.scenes[json.scene ?? 0].nodes.flatMap((n) => corners(json, n));
	const images = (json.images ?? []).map(({ bufferView }) => {
		const at = 28 + long + (json.bufferViews[bufferView]?.byteOffset ?? 0);
		if (bufferView === undefined || view.getUint32(at) !== PNG) throw new Error('a picture that is no PNG in the file');
		return Math.max(view.getUint32(at + 16), view.getUint32(at + 20));
	});
	return {
		triangles: parts.reduce((n, p) => n + json.accessors[p.indices ?? p.attributes.POSITION].count / 3, 0),
		draws: parts.length,
		pixels: Math.max(0, ...images),
		metres: Math.max(...[0, 1, 2].map((k) => Math.max(...all.map((p) => p[k])) - Math.min(...all.map((p) => p[k])))),
		nodes: json.nodes.map((n) => n.name),
	};
}

/** Builds a script and holds it to the limits it names. */
export async function make(name, script, { picture = false } = {}) {
	const heads = [...script.matchAll(LIMITS)];
	if (heads.length !== 1) throw new Error(`${name}: wants one line "# most <n> triangles, <n> pixels, <n> metres"`);
	const limits = heads[0].slice(1).map(Number);
	const lines = script.split('\n').filter((l) => l.trim() && !l.startsWith('#'));
	if (!/^game_ready\(.*\)\s*$/.test(lines.at(-1) ?? '')) throw new Error(`${name}: wants game_ready(...) as its last line`);
	const session = (await loadMarmor()).createSession();
	const { parts, text } = session.eval(script, { strict: true });
	if (!text.startsWith('OK')) throw new Error(`${name}: ${text}`);
	const open = Object.keys(parts).filter((p) => !parts[p].watertight);
	if (open.length && !OPEN.test(script)) throw new Error(`${name}: ${open.join(', ')} is open: close it, or say "# open"`);
	const glb = session.exportSceneBytes('glb');
	const cost = weighs(glb);
	for (const [i, k] of ['triangles', 'pixels', 'metres'].entries()) if (!(cost[k] <= limits[i])) throw new Error(`${name}: ${cost[k]} ${k}, and ${limits[i]} at most`);
	return { glb, cost, png: picture ? session.exportScenePngBytes(700, filmView('.png', 'iso+photo=16')) : null };
}

export async function build(name, how) {
	if (!(await names()).includes(name)) throw new Error(`${name}: no such prop in models/`);
	return make(name, await readFile(join(MODELS, name + ENDS), 'utf8'), how);
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
	const { values, positionals } = parseArgs({ allowPositionals: true, options: { to: { type: 'string', default: join(HERE, 'out') } } });
	await mkdir(values.to, { recursive: true });
	for (const name of positionals.length ? positionals : await names()) {
		const { glb, png, cost } = await build(name, { picture: true });
		await writeFile(join(values.to, `${name}.glb`), glb);
		await writeFile(join(values.to, `${name}.png`), png);
		console.log(`${name}: ${cost.triangles} triangles in ${cost.draws} draws, ${cost.pixels} pixels, ${cost.metres.toFixed(2)} m, ${Math.round(glb.length / 1024)} KB: ${join(values.to, name)}.glb`);
	}
}
