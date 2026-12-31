// Refits CreativeMachine's "Skeleton Rig" (CC BY 4.0, see public/CREDITS.txt) onto the character's own skeleton: the joints
// are numbered as in character.glb, so it is worn by the same rig and plays the same clips. Needs Blender.
import { execFileSync } from 'node:child_process';
import { mkdtempSync, readFileSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { Document, NodeIO } from '@gltf-transform/core';
import { ALL_EXTENSIONS } from '@gltf-transform/extensions';
import { MeshoptDecoder } from 'meshoptimizer/decoder';
import sharp from 'sharp';

const here = import.meta.dirname;
const SOURCE = process.argv[2];
const OUT = join(here, '../public/models/skeleton.glb');
/** Old bone where the light reaches, and the dirt in what it does not. */
const BONE = [206, 192, 158];
const DIRT = [52, 38, 24];

await MeshoptDecoder.ready;
const io = new NodeIO().registerExtensions(ALL_EXTENSIONS).registerDependencies({ 'meshopt.decoder': MeshoptDecoder });
const skin = (await io.read(join(here, '../public/models/character.glb'))).getRoot().listSkins()[0];
const joints = skin.listJoints().map((j) => j.getName());
/** Where a joint stands, from the inverse of its bind, which turns, scales evenly and shifts. */
const stands = (m) => {
	const k = m[0] ** 2 + m[1] ** 2 + m[2] ** 2;
	return [0, 4, 8].map((c) => -(m[c] * m[12] + m[c + 1] * m[13] + m[c + 2] * m[14]) / k);
};
const binds = skin.getInverseBindMatrices();
/** Metres to one of the character mesh's own units: its joints are in centimetres. */
const UNIT = Math.hypot(...binds.getElement(0, []).slice(0, 3)) / 100;
const at = Object.fromEntries(joints.map((name, i) => [name, stands(binds.getElement(i, [])).map((v) => v * UNIT)]));

const work = mkdtempSync(join(tmpdir(), 'skeleton-'));
const [places, packed, shade] = ['joints.json', 'mesh.json', 'shade.png'].map((f) => join(work, f));
writeFileSync(places, JSON.stringify(at));
// -Y: no script that came inside the file is run.
const said = execFileSync('blender', ['-Y', '-b', SOURCE, '--python-exit-code', '3', '-P', join(here, 'skeleton.py'), '--', places, packed, shade], { encoding: 'utf8', maxBuffer: 1 << 26 });
console.log(said.split('\n').filter((l) => /^(scale|BONES)/.test(l)).join('\n'));
const made = JSON.parse(readFileSync(packed, 'utf8'));

const { data, info } = await sharp(shade).removeAlpha().raw().toBuffer({ resolveWithObject: true });
let seed = 9;
const random = () => (seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0) / 2 ** 32;
const spots = Array.from({ length: 33 * 33 }, random);
/** Stains a few texels wide and more, smooth between the points of a grid. */
const stain = (x, y, size) => {
	const [u, v] = [(x / size) % 32, (y / size) % 32];
	const [i, j, a, b] = [Math.floor(u), Math.floor(v), u % 1, v % 1];
	const s = (p, q) => spots[q * 33 + p];
	return (s(i, j) * (1 - a) + s(i + 1, j) * a) * (1 - b) + (s(i, j + 1) * (1 - a) + s(i + 1, j + 1) * a) * b;
};
for (let i = 0; i < info.width * info.height; i++) {
	const [x, y] = [i % info.width, Math.floor(i / info.width)];
	const open = Math.min(1, Math.max(0, (data[i * 3] / 255 - 0.12) / 0.75)) ** 1.1;
	const clean = open * (0.72 + 0.28 * stain(x, y, 5)) * (0.8 + 0.2 * stain(x + 7, y, 23)) * (0.92 + random() * 0.16);
	for (let c = 0; c < 3; c++) data[i * 3 + c] = Math.min(255, DIRT[c] * 0.5 + (BONE[c] - DIRT[c] * 0.5) * clean);
}
const page = await sharp(data, { raw: info }).png({ palette: true, colours: 96, dither: 0.6 }).toBuffer();

const doc = new Document();
const buffer = doc.createBuffer();
const accessor = (type, array, normalized = false) => doc.createAccessor().setType(type).setArray(array).setNormalized(normalized).setBuffer(buffer);
const material = doc.createMaterial('page').setBaseColorTexture(doc.createTexture('page').setImage(page).setMimeType('image/png'));
const scene = doc.createScene();
for (const [name, m] of Object.entries(made)) {
	const prim = doc
		.createPrimitive()
		.setIndices(accessor('SCALAR', Uint16Array.from(m.index)))
		.setAttribute('POSITION', accessor('VEC3', Float32Array.from(m.position, (v) => v / UNIT)))
		.setAttribute('NORMAL', accessor('VEC3', Float32Array.from(m.normal)))
		.setAttribute('TEXCOORD_0', accessor('VEC2', Uint16Array.from(m.uv, (v) => Math.round(Math.min(1, Math.max(0, v)) * 65535)), true))
		.setAttribute('JOINTS_0', accessor('VEC4', Uint8Array.from(m.joint.flatMap((j) => [joints.indexOf(j), 0, 0, 0]))))
		.setAttribute('WEIGHTS_0', accessor('VEC4', Uint8Array.from(m.joint.flatMap(() => [255, 0, 0, 0])), true))
		.setMaterial(material);
	if (m.joint.some((j) => !joints.includes(j)) || m.joint.length > 65535) throw new Error(`${name} does not fit`);
	scene.addChild(doc.createNode(name).setMesh(doc.createMesh(name).addPrimitive(prim)));
	console.log(`${name}: ${m.index.length / 3} triangles, ${m.joint.length} corners`);
}
await new NodeIO().write(OUT, doc);
rmSync(work, { recursive: true });
console.log(`${OUT}: ${(statSync(OUT).size / 1024).toFixed(0)} KB`);
