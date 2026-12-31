// The template's outer door, its hinge at the origin, for the village's houses: node bake/door.mjs <the folder bake/moore.py writes to>
import { statSync } from 'node:fs';
import { join } from 'node:path';
import { NodeIO } from '@gltf-transform/core';
import { ALL_EXTENSIONS, EXTTextureWebP } from '@gltf-transform/extensions';
import { flatten, meshopt, prune, weld } from '@gltf-transform/functions';
import { MeshoptEncoder } from 'meshoptimizer';
import sharp from 'sharp';
import { relieve } from './relief.mjs';

const [from, to = new URL('../public/models/props/door.glb', import.meta.url).pathname] = process.argv.slice(2);
/** As fine as what stands about it: about a hundred texels a metre. */
const SIDE = 256;
const read = (of) => sharp(join(from, 'textures', `T_SM_Door_Outer_C_M_Door_Outer_C_${of}.png`)).resize(SIDE, SIDE).toColourspace('srgb');
await MeshoptEncoder.ready;
const io = new NodeIO().registerExtensions(ALL_EXTENSIONS).registerDependencies({ 'meshopt.encoder': MeshoptEncoder });
const doc = await io.read(join(from, 'meshes/SM_Door_Outer_C.glb'));
const rgb = await read('BaseColor').removeAlpha().raw().toBuffer();
relieve(rgb, SIDE, await read('Normal').removeAlpha().raw().toBuffer(), await read('Metallic').extractChannel(0).raw().toBuffer(), 1);
const image = await sharp(rgb, { raw: { width: SIDE, height: SIDE, channels: 3 } }).webp({ quality: 86, effort: 6 }).toBuffer();
doc.createExtension(EXTTextureWebP).setRequired(true);
const look = doc.createMaterial('door').setRoughnessFactor(1).setMetallicFactor(0).setBaseColorTexture(doc.createTexture('door').setImage(image).setMimeType('image/webp'));
for (const p of doc.getRoot().listMeshes().flatMap((m) => m.listPrimitives())) {
	p.setMaterial(look);
	for (const of of p.listSemantics()) if (!['POSITION', 'NORMAL', 'TEXCOORD_0'].includes(of)) p.setAttribute(of, null);
}
await doc.transform(flatten(), weld(), prune(), meshopt({ encoder: MeshoptEncoder, level: 'medium', quantizePosition: 16 }));
await io.write(to, doc);
console.log(`door: ${doc.getRoot().listMeshes().flatMap((m) => m.listPrimitives()).reduce((n, p) => n + p.getIndices().getCount() / 3, 0)} triangles, ${(statSync(to).size / 1024).toFixed(0)} KB`);
