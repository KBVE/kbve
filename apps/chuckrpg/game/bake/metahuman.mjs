// Bakes a MetaHuman exported for rentearth into a browser-sized glb.
//
//   node bake/metahuman.mjs [cast] [out] [models]
//
// cast is a rentearth model directory (default rentearth-lucky) under models
// (default rentearth's assets); out defaults to bake/source/<cast>/, gitignored; the last is kept as
// chuckrpg-character in the package registry.
// The MetaHuman stays out of git, like rentearth's. Textures go to KTX2 through
// basisu (Homebrew's basis_universal).

import { mkdir, mkdtemp, readFile, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { NodeIO } from '@gltf-transform/core';
import { ALL_EXTENSIONS, KHRTextureBasisu } from '@gltf-transform/extensions';
import { dedup, meshopt, prune, resample } from '@gltf-transform/functions';
import { MeshoptEncoder } from 'meshoptimizer';
import sharp from 'sharp';
import { basisu, quietTracks } from './pack.mjs';

export const KEEP = [
	'idle',
	'idle_break_1',
	'walk',
	'jog',
	'sprint',
	'jump',
	'fall',
	'land',
	'turn_l',
	'turn_r',
	'crouch_idle',
	'crouch_walk',
	'swim',
	'tread',
	'sit',
];

/** Texels on a side, and whether UASTC (fine detail, alpha cards, normals) or ETC1S (smaller) encodes it. */
const TEXTURES = {
	T_Body_N: [1024, 'uastc'],
	T_Body_BC: [1024, 'etc1s'],
	T_Head_LOD1_N: [1024, 'uastc'],
	Head_Basecolor: [1024, 'etc1s'],
	hair_hair: [1024, 'uastc'],
	hair_eyebrows: [512, 'uastc'],
	hair_eyelashes: [512, 'etc1s'],
	T_Teeth_N: [256, 'uastc'],
	T_Teeth_BC: [256, 'etc1s'],
	T_EyeIrisL_BC_eye: [256, 'etc1s'],
};

const here = dirname(fileURLToPath(import.meta.url));
const workspace = resolve(here, '../../../..');
const cast = process.argv[2] ?? 'rentearth-lucky';
const from = join(resolve(process.argv[4] ?? join(workspace, 'apps/rentearth/game/assets/models')), cast);
const out = resolve(process.argv[3] || join(here, 'source', cast));

await MeshoptEncoder.ready;
const io = new NodeIO().registerExtensions(ALL_EXTENSIONS).registerDependencies({ 'meshopt.encoder': MeshoptEncoder });
const doc = await io.read(join(from, 'character.glb'));
const root = doc.getRoot();

for (const clip of root.listAnimations()) {
	if (KEEP.includes(clip.getName())) continue;
	for (const sampler of clip.listSamplers()) sampler.dispose();
	clip.dispose();
}
// rentearth's thinned hair and brow cards, swapped in by distance there.
for (const node of root.listNodes()) {
	if (/\.thin\d+$/.test(node.getMesh()?.getName() ?? '')) node.dispose();
}

const kept = root.listAnimations().map((a) => a.getName());
const missing = KEEP.filter((name) => !kept.includes(name));
if (missing.length) throw new Error(`${cast} has no ${missing.join(', ')}`);

await doc.transform(prune(), dedup(), resample(), quietTracks(), prune());

const scratch = await mkdtemp(join(tmpdir(), 'chuckrpg-ktx2-'));
try {
	for (const texture of root.listTextures()) {
		const name = texture.getName();
		const normal = doc.getGraph().listParentEdges(texture).some((e) => e.getName() === 'normalTexture');
		const [size, mode] = TEXTURES[name] ?? [1024, normal ? 'uastc' : 'etc1s'];
		const png = await sharp(Buffer.from(texture.getImage())).resize(size, size, { fit: 'fill' }).png().toBuffer();
		texture.setImage(await basisu(png, { mode, normal, scratch: join(scratch, name) })).setMimeType('image/ktx2');
	}
} finally {
	await rm(scratch, { recursive: true, force: true });
}
doc.createExtension(KHRTextureBasisu).setRequired(true);

await doc.transform(meshopt({ encoder: MeshoptEncoder, level: 'high' }));

const sequences = JSON.parse(await readFile(join(from, 'character.json'), 'utf8')).sequences;
const meta = { sequences: Object.fromEntries(KEEP.map((name) => [name, sequences[name]])) };

await mkdir(out, { recursive: true });
const glb = await io.writeBinary(doc);
await writeFile(join(out, 'character.glb'), glb);
await writeFile(join(out, 'character.json'), JSON.stringify(meta, null, '\t') + '\n');
console.log(`${cast}: ${(glb.byteLength / 1e6).toFixed(1)} MB, ${kept.length} clips -> ${out}`);
