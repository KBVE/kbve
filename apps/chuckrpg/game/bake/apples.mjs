// Makes src/apples.json, the one shape every apple has, and its page with a skin for each side by side, from the model named in public/CREDITS.txt.
// node bake/apples.mjs <apples_1k.glb>
import { statSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { NodeIO } from '@gltf-transform/core';
import { ALL_EXTENSIONS } from '@gltf-transform/extensions';
import { MeshoptSimplifier } from 'meshoptimizer';
import sharp from 'sharp';

const here = import.meta.dirname;
if (!process.argv[2]) throw new Error('which model?');
/** Each skin in the order of `APPLES` in src/apples.ts, by its name in the model. */
const SKINS = ['Red', 'Green', 'Yellow', 'Blue'];
/** What the model has none of, made of one it has: whose, and what each of red, green and blue is of that one's. */
const NONE = [[1, 0, 0], [0, 1, 0], [0, 0, 1]];
const DYED = { Blue: { of: 'Green', mix: [[0, 0, 1], [0, 0.55, 0], [0, 1.12, 0]] } };
const whose = (skin) => DYED[skin]?.of ?? skin;
/** How much brighter the red is made, which would be near black in a house. */
const LIT = { Red: 1.6 };
/** A skin on the page, in pixels, and the stalk under it. */
const [SIDE, STALK] = [64, 16];
/** The triangles each part keeps. */
const KEEPS = { fruit: 260, stalk: 24 };

const doc = await new NodeIO().registerExtensions(ALL_EXTENSIONS).read(process.argv[2]);
const part = (name) => doc.getRoot().listMeshes().find((m) => m.getName() === name).listPrimitives()[0];
const array = (p, of) => p.getAttribute(of).getArray();
for (const of of ['', '_Stem'])
	for (const at of ['POSITION', 'TEXCOORD_0']) {
		const [first, ...rest] = SKINS.map((s) => array(part(`Apple_${whose(s)}${of}_LP`), at));
		if (rest.some((a) => a.some((v, i) => v !== first[i]))) throw new Error(`the apples are not of one shape: ${of} ${at}`);
	}

await MeshoptSimplifier.ready;
const [at, uv, index] = [[], [], []];
const high = SIDE + STALK;
for (const [name, mesh, top, tall] of [['fruit', 'Apple_Red_LP', 0, SIDE], ['stalk', 'Apple_Red_Stem_LP', SIDE, STALK]]) {
	const p = part(mesh);
	const [where, page] = [array(p, 'POSITION'), array(p, 'TEXCOORD_0')];
	const all = Uint32Array.from(p.getIndices().getArray());
	const [kept] = MeshoptSimplifier.simplifyWithAttributes(all, Float32Array.from(where), 3, Float32Array.from(page), 2, [0.02, 0.02], null, KEEPS[name] * 3, 1, ['Permissive']);
	const used = new Map();
	for (const i of kept) {
		if (!used.has(i)) {
			used.set(i, at.length / 3);
			at.push(...where.slice(i * 3, i * 3 + 3));
			// Of the first skin, from the page foot up as three.js has it.
			uv.push(page[i * 2] / SKINS.length, 1 - (top + page[i * 2 + 1] * tall) / high);
		}
		index.push(used.get(i));
	}
	console.log(name, all.length / 3, '->', kept.length / 3);
}
const out = join(here, '../src/apples.json');
const tenth = (v) => Math.round(v * 10000);
writeFileSync(out, `${JSON.stringify({ at: at.map(tenth), uv: uv.map(tenth), index })}\n`);

const picture = join(here, '../public/textures/apples.png');
const tiles = await Promise.all(
	SKINS.flatMap((skin, i) =>
		[['', 0, SIDE], ['_Stem', SIDE, STALK]].map(async ([of, top, tall]) => ({
			input: await sharp(part(`Apple_${whose(skin)}${of}_LP`).getMaterial().getBaseColorTexture().getImage()).removeAlpha().linear((!of && LIT[skin]) || 1, 0).recomb((!of && DYED[skin]?.mix) || NONE).resize(SIDE, tall, { fit: 'fill', kernel: 'lanczos3' }).png().toBuffer(),
			left: i * SIDE,
			top,
		})),
	),
);
const laid = await sharp({ create: { width: SKINS.length * SIDE, height: high, channels: 3, background: '#000' } }).composite(tiles).png().toBuffer();
await sharp(laid).png({ palette: true, colours: 64, dither: 0.4 }).toFile(picture);
console.log(index.length / 3, 'triangles', [out, picture].map((f) => `${(statSync(f).size / 1024).toFixed(1)} KB`).join(' '));
