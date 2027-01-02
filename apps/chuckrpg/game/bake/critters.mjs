// The animals of 3DRT's "Birds and critters" that are in the game, with a small picture, fewer keys, and the one track of each cut into the things it does. Bought from 3drt.com. Needs Blender.
import { execFileSync } from 'node:child_process';
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { pack, paged, small } from './small.mjs';

const here = import.meta.dirname;
const FOLDER = process.argv[2];
/** What each one's file and picture are called there, how wide its own is, and what that is multiplied by: npcdb's cave spider is a pale one. */
const PLAIN = [1, 1, 1];
const ANIMALS = {
	bat: ['bat', 'bat', 256, [1.15, 1.1, 1.1]],
	spider: ['spider', 'spider', 256, [2.3, 2.15, 1.9]],
	eagle: ['eagle', 'eagle', 256, PLAIN],
	swallow: ['swallow', 'swallow', 128, PLAIN],
	sparrow: ['sparrow', 'sparrow', 128, PLAIN],
	duck: ['duck', 'duck', 128, PLAIN],
	seagull: ['seagul', 'seagull', 128, PLAIN],
	stork: ['storkl', 'stork', 256, PLAIN],
	...Object.fromEntries([1, 2, 3, 4, 5].map((n) => [`butterfly${n}`, ['butterfly', `butterfly${n}`, 128, PLAIN]])),
};
/** Those to bake, or all. */
const wanted = process.argv.slice(3);
const work = mkdtempSync(join(tmpdir(), 'critters-'));
for (const [animal, [named, picture, side, tint]] of Object.entries(ANIMALS)) {
	if (wanted.length && !wanted.includes(animal)) continue;
	const [glb, page] = [join(work, `${animal}.glb`), join(work, `${animal}.png`)];
	const said = execFileSync('blender', ['--factory-startup', '-Y', '-b', '--python-exit-code', '3', '-P', join(here, 'critters.py'), '--', FOLDER, named, picture, glb, page], { encoding: 'utf8', maxBuffer: 1 << 26 });
	console.log(said.split('\n').filter((l) => /^(GAIT|MOVES|BAKED)/.test(l)).join('\n'));
	const own = (await small(page, side)).map((v, i) => Math.min(255, Math.round(v * tint[i % 3])));
	await pack(glb, await paged(own, side), (clip) => (/fly|run|bite|rise|land/.test(clip) ? 30 : 10), join(here, `../public/models/${animal}.glb`));
}
rmSync(work, { recursive: true });
