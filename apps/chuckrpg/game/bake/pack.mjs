// Steps the character bake shares: animation tracks that never leave the rest
// pose, and textures encoded to KTX2 by basisu.

import { execFile } from 'node:child_process';
import { mkdir, readFile, writeFile } from 'node:fs/promises';
import { promisify } from 'node:util';

const run = promisify(execFile);

/** How far a key may sit from the rest pose and still count as resting. */
const REST_EPSILON = 1e-5;

/** Whether every key in `values` (strided by `n`) equals `rest`; quaternions match either sign. */
export function resting(values, n, rest, path) {
	for (let at = 0; at < values.length; at += n) {
		if (path === 'rotation') {
			let dot = 0;
			for (let i = 0; i < n; i++) dot += values[at + i] * rest[i];
			if (Math.abs(dot) < 1 - REST_EPSILON) return false;
		} else {
			for (let i = 0; i < n; i++) if (Math.abs(values[at + i] - rest[i]) > REST_EPSILON) return false;
		}
	}
	return true;
}

const restOf = { translation: (n) => n.getTranslation(), rotation: (n) => n.getRotation(), scale: (n) => n.getScale() };

/**
 * Drops samplers no channel reads, and channels that hold a node at its rest
 * pose for the whole clip: the mixer leaves an unanimated node at rest anyway,
 * and each channel costs a blend every frame. A clip keeps one such channel
 * when it alone reaches the clip's end.
 */
export function quietTracks() {
	return (doc) => {
		for (const clip of doc.getRoot().listAnimations()) {
			const read = new Set(clip.listChannels().map((c) => c.getSampler()));
			for (const sampler of clip.listSamplers()) if (!read.has(sampler)) sampler.dispose();
			const end = (c) => c.getSampler().getInput().getMax([])[0];
			const length = Math.max(...clip.listChannels().map(end));
			const quiet = clip.listChannels().filter((c) => {
				const node = c.getTargetNode();
				const path = c.getTargetPath();
				if (!node || !(path in restOf)) return false;
				const out = c.getSampler().getOutput();
				return resting(out.getArray(), out.getElementSize(), restOf[path](node), path);
			});
			const kept = clip.listChannels().filter((c) => !quiet.includes(c));
			if (!kept.some((c) => end(c) >= length - 1e-4)) quiet.splice(quiet.findIndex((c) => end(c) >= length - 1e-4), 1);
			for (const c of quiet) {
				c.getSampler().dispose();
				c.dispose();
			}
		}
	};
}

/** `png` as KTX2: UASTC for normals and fine detail, ETC1S otherwise, with mipmaps. */
export async function basisu(png, { mode, normal, scratch }) {
	await mkdir(scratch, { recursive: true });
	const input = `${scratch}/in.png`;
	const output = `${scratch}/out.ktx2`;
	await writeFile(input, png);
	const args = ['-ktx2', '-mipmap', '-file', input, '-output_file', output];
	if (mode === 'uastc') args.push('-uastc', '-uastc_level', '2', '-uastc_rdo_l', '1', '-ktx2_zstandard_level', '19');
	else args.push('-etc1s', '-quality', '90', '-effort', '5');
	if (normal) args.push('-normal_map');
	try {
		await run('basisu', args, { maxBuffer: 1 << 26 });
	} catch (e) {
		if (e.code === 'ENOENT') throw new Error('basisu is not on PATH: brew install basis_universal');
		throw new Error(`basisu failed on ${scratch}: ${e.stderr ?? e.message}`);
	}
	return new Uint8Array(await readFile(output));
}
