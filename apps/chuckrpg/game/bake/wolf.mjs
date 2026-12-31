// The wolf of Moore's RPG Template (Fab, see public/CREDITS.txt): exported headless from the Unreal project, its fur shell
// left off, fewer triangles, one small picture and fewer keys. Its clips rest as its rig does, so they go on as they are. Needs Unreal 5.8 and macOS.
import { execFileSync } from 'node:child_process';
import { existsSync, mkdtempSync, readdirSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { homedir, tmpdir } from 'node:os';
import { join } from 'node:path';
import { NodeIO } from '@gltf-transform/core';
import { prune, simplify, weld } from '@gltf-transform/functions';
import { MeshoptSimplifier } from 'meshoptimizer';
import sharp from 'sharp';
import { relieve } from './relief.mjs';

const here = import.meta.dirname;
const PROJECT = process.argv[2];
const OUT = join(here, '../public/models/wolf.glb');
const EDITOR = join(homedir(), 'Games/UE_5.8/Engine/Binaries/Mac/UnrealEditor.app/Contents/MacOS/UnrealEditor');
const KEYS_PER_SECOND = 15;
const TRIANGLES = 2200;
const SIZE = 512;

const work = mkdtempSync(join(tmpdir(), 'wolf-'));
const source = join(work, 'source');
// A mesh needs no renderer to go out as glTF, so the editor runs without one.
execFileSync(EDITOR, [join(PROJECT, 'MooreSRPGTemplate.uproject'), '-run=pythonscript', `-script=${join(here, 'wolf_export.py')}`, '-nullrhi', '-unattended', '-nosplash', '-nosound'], { env: { ...process.env, WOLF_OUT: source }, stdio: 'ignore' });
if (!['wolf.glb', 'T_Wolf_BaseColorAlpha.tga', 'T_WolfDark_BaseColorAlpha.tga', 'clips/Walk.glb'].every((f) => existsSync(join(source, f)))) throw new Error(`the editor exported nothing to ${source}`);
// sharp reads no TGA.
const paged = async (tga) => {
	execFileSync('sips', ['-s', 'format', 'png', join(source, tga), '--out', join(work, 'skin.png')], { stdio: 'ignore' });
	const data = await sharp(join(work, 'skin.png')).removeAlpha().resize(SIZE, SIZE, { kernel: 'mitchell' }).raw().toBuffer();
	if (existsSync(join(source, 'T_Wolf_Nml.tga'))) {
		execFileSync('sips', ['-s', 'format', 'png', join(source, 'T_Wolf_Nml.tga'), '--out', join(work, 'normal.png')], { stdio: 'ignore' });
		relieve(data, SIZE, await sharp(join(work, 'normal.png')).removeAlpha().resize(SIZE, SIZE, { kernel: 'mitchell' }).raw().toBuffer(), null);
	}
	return sharp(data, { raw: { width: SIZE, height: SIZE, channels: 3 } }).png({ palette: true, colours: 128, dither: 0.6 }).toBuffer();
};
const page = await paged('T_Wolf_BaseColorAlpha.tga');
// The other coats of the Animal Variety Pack, on the same body.
for (const coat of ['Arctic', 'Dark']) writeFileSync(join(here, `../public/models/wolf-${coat.toLowerCase()}.png`), await paged(`T_Wolf${coat}_BaseColorAlpha.tga`));

const io = new NodeIO();
const doc = await io.read(join(source, 'wolf.glb'));
const root = doc.getRoot();
const buffer = root.listBuffers()[0];
const accessor = (type, array, normalized = false) => doc.createAccessor().setType(type).setArray(array).setNormalized(normalized).setBuffer(buffer);
const [mesh] = root.listMeshes();
const [body, ...shell] = mesh.listPrimitives();
for (const p of shell) p.dispose();
mesh.setName('wolf');
for (const n of root.listNodes()) if (n.getMesh() === mesh) n.setName('wolf');
const skin = doc.createMaterial('wolf').setBaseColorTexture(doc.createTexture('wolf').setImage(page).setMimeType('image/png'));
body.setMaterial(skin);
const all = body.getIndices().getCount() / 3;
await MeshoptSimplifier.ready;
await doc.transform(weld(), simplify({ simplifier: MeshoptSimplifier, ratio: TRIANGLES / all, error: 0.01, lockBorder: true }));

const nodes = new Map(root.listNodes().map((n) => [n.getName(), n]));
for (const file of readdirSync(join(source, 'clips')).sort()) {
	const from = (await io.read(join(source, 'clips', file))).getRoot().listAnimations()[0];
	const clip = doc.createAnimation(file.replace('.glb', ''));
	for (const c of from.listChannels()) {
		const path = c.getTargetPath();
		const node = nodes.get(c.getTargetNode().getName());
		if (path === 'scale' || !node) continue;
		const s = c.getSampler();
		const [input, output] = [s.getInput(), s.getOutput()];
		const value = (i) => output.getElement(i, []);
		const count = input.getCount();
		const first = value(0);
		const moves = Array.from({ length: count }, (_, i) => value(i)).some((v) => v.some((e, k) => Math.abs(e - first[k]) > 4e-4));
		const at = input.getArray();
		const keys = moves ? [] : [0];
		for (let i = 0; moves && i < count; i++) if (!keys.length || i === count - 1 || at[i] - at[keys.at(-1)] > 1 / KEYS_PER_SECOND - 1e-3) keys.push(i);
		const values = keys.flatMap(value);
		const turn = path === 'rotation';
		const sampler = doc
			.createAnimationSampler()
			.setInput(accessor('SCALAR', Float32Array.from(keys, (k) => at[k] - at[0])))
			.setOutput(turn ? accessor('VEC4', Int16Array.from(values, (v) => Math.round(v * 32767)), true) : accessor('VEC3', Float32Array.from(values)))
			.setInterpolation('LINEAR');
		clip.addSampler(sampler).addChannel(doc.createAnimationChannel().setTargetNode(node).setTargetPath(path).setSampler(sampler));
	}
	console.log(clip.getName(), Math.max(...clip.listSamplers().map((s) => s.getInput().getMax([])[0])).toFixed(2), 's');
}
// One set of times for all that share it.
const times = new Map();
for (const clip of root.listAnimations())
	for (const s of clip.listSamplers()) {
		const id = s.getInput().getArray().join();
		if (!times.has(id)) times.set(id, s.getInput());
		s.setInput(times.get(id));
	}
await doc.transform(prune({ keepLeaves: true }));
await io.write(OUT, doc);
rmSync(work, { recursive: true });
console.log('wolf', body.getIndices().getCount() / 3, 'triangles', root.listSkins()[0].listJoints().length, 'bones');
console.log(`${OUT}: ${(statSync(OUT).size / 1024).toFixed(0)} KB`);
