// sikoro's "Animated Bee" (CC BY 4.0, see public/CREDITS.txt) on its own rig and clips, with a fiftieth of its triangles,
// one small picture and fewer keys.
import { statSync } from 'node:fs';
import { join } from 'node:path';
import { NodeIO } from '@gltf-transform/core';
import { ALL_EXTENSIONS } from '@gltf-transform/extensions';
import { prune, simplify, weld } from '@gltf-transform/functions';
import { MeshoptSimplifier } from 'meshoptimizer';
import sharp from 'sharp';
import { fold } from './fold.mjs';

const here = import.meta.dirname;
const SOURCE = join(process.argv[2], 'source/Bee_fbx.glb');
const OUT = join(here, '../public/models/bee.glb');
const TRIANGLES = 1100;
const PICTURE = 64;
/** The bones it is seen to move by: with these, no corner is more than 5 mm from where all 107 would have it, for a bee of 90. Its feet are places to stand by, for `bee.ts`. */
const KEPT = /^(skeletal|root|body|head|abdomen_root|thorax|[lr]_wingroot)|_antenna_jnt0[1-4]\.|abdomen_jnt0[1-3]|_wing_jnt0[1-3]\.|(leg|middle)_jnt0([1-5]|10)\./;
/** Wings beat fast, and fewer keys than this blur them into stillness; the rest of it moves slowly. */
const [WINGS, KEYS_PER_SECOND] = [30, 10];

const io = new NodeIO().registerExtensions(ALL_EXTENSIONS);
const doc = await io.read(SOURCE);
const root = doc.getRoot();
const diffuse = root.listMaterials()[0].getExtension('KHR_materials_pbrSpecularGlossiness').getDiffuseTexture().getImage();

const page = await sharp(diffuse).resize(PICTURE, PICTURE, { kernel: 'lanczos3' }).removeAlpha().toColourspace('srgb').png({ palette: true, colours: 32, dither: 0.5 }).toBuffer();
for (const e of root.listExtensionsUsed()) e.dispose();
for (const t of root.listTextures()) t.dispose();
for (const m of root.listMaterials()) m.dispose();
const material = doc.createMaterial('page').setBaseColorTexture(doc.createTexture('page').setImage(page).setMimeType('image/png'));

await MeshoptSimplifier.ready;
for (const m of root.listMeshes())
	for (const p of m.listPrimitives()) {
		p.setAttribute('TANGENT', null).setMaterial(material);
		const all = p.getIndices().getCount() / 3;
		await doc.transform(weld(), simplify({ simplifier: MeshoptSimplifier, ratio: TRIANGLES / all, error: 0.05 }));
	}

const buffer = root.listBuffers()[0];
const accessor = (type, array, normalized = false) => doc.createAccessor().setType(type).setArray(array).setNormalized(normalized).setBuffer(buffer);
for (const clip of root.listAnimations()) {
	for (const c of clip.listChannels()) {
		const s = c.getSampler();
		const [input, output] = [s.getInput(), s.getOutput()];
		const turn = c.getTargetPath() === 'rotation';
		const value = (i) => output.getElement(i, []);
		const all = input.getCount();
		const first = value(0);
		const moves = Array.from({ length: all }, (_, i) => value(i)).some((v) => v.some((e, k) => Math.abs(e - first[k]) > 4e-4));
		if (c.getTargetPath() === 'scale' || (!moves && c.getTargetPath() !== 'rotation')) {
			c.dispose();
			s.dispose();
			continue;
		}
		const at = input.getArray();
		const rate = /wing/.test(c.getTargetNode().getName()) ? WINGS : KEYS_PER_SECOND;
		const keys = moves ? [] : [0];
		for (let i = 0; moves && i < all; i++) if (!keys.length || i === all - 1 || at[i] - at[keys.at(-1)] > 1 / rate - 1e-3) keys.push(i);
		const values = keys.flatMap(value);
		s.setInput(accessor('SCALAR', Float32Array.from(keys, (k) => at[k])));
		s.setOutput(turn ? accessor('VEC4', Int16Array.from(values, (v) => Math.round(v * 32767)), true) : accessor('VEC3', Float32Array.from(values)));
	}
	clip.setName(clip.getName().replace(/^_bee_/, ''));
	console.log(clip.getName(), Math.max(...clip.listSamplers().map((s) => s.getInput().getMax([])[0])).toFixed(2), 's', clip.listChannels().length, 'channels');
}
const skinned = root.listNodes().find((n) => n.getSkin());
console.log('bones', fold(doc, [skinned], root.listAnimations().find((a) => a.getName() === 'idle'), (name) => KEPT.test(name)).join(' to '));
const times = new Map();
for (const clip of root.listAnimations())
	for (const s of clip.listSamplers()) {
		const id = s.getInput().getArray().join();
		if (!times.has(id)) times.set(id, s.getInput());
		s.setInput(times.get(id));
	}
await doc.transform(prune({ keepLeaves: true }));
await new NodeIO().write(OUT, doc);
for (const n of root.listNodes()) if (n.getMesh()) console.log(n.getMesh().listPrimitives()[0].getIndices().getCount() / 3, 'triangles', n.getMesh().listPrimitives()[0].getAttribute('POSITION').getCount(), 'corners', n.getSkin()?.listJoints().length, 'bones');
console.log(`${OUT}: ${(statSync(OUT).size / 1024).toFixed(0)} KB`);
