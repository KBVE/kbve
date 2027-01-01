import assert from 'node:assert/strict';
import { test } from 'node:test';
import { readFile } from 'node:fs/promises';
import { build, make, names, weighs } from './build.mjs';

for (const name of await names())
	test(`${name} is whole, within its limits and the same each time`, async () => {
		const [one, two] = [await build(name), await build(name)];
		assert.ok(Buffer.from(one.glb).equals(Buffer.from(two.glb)));
	});

test('the letter box has a flag that turns by itself', async () => {
	const { cost } = await build('letter-box');
	assert.equal(cost.draws, 2);
	assert.ok(cost.nodes.includes('flag'), cost.nodes.join());
});

const ready = 'game_ready(target_tris=1000, texture_size=64, lods=[1.0], collision="none", name="x")';
const limits = (metres) => `# most 100 triangles, 64 pixels, ${metres} metres\n`;

test('a prop with a hole in it is refused, unless it says so', async () => {
	const lidless = `${limits(2)}a = box(1, 1, 1) | delete(top) | mat("x", color="#94693F")\n${ready}`;
	await assert.rejects(make('lidless', lidless), /x_LOD0 is open/);
	assert.equal((await make('lidless', `# open\n${lidless}`)).cost.triangles, 10);
});

test('a prop is as long as all its parts where they stand', async () => {
	const post = `a = box(1, 1, 1) | mat("x", color="#94693F")
b = box(0.1, 0.1, 1.5, at=(0, 0, 1.25)) | mat("y", color="#94693F") | joint("a", "revolute", axis="z", limits=(0, 90), pivot=(0, 0, 0.5))
${ready}`;
	await assert.rejects(make('post', limits(1.6) + post), /2\.5\d* metres, and 1\.6 at most/);
	assert.ok(Math.abs((await make('post', limits(2.6) + post)).cost.metres - 2.5) < 1e-3);
});

test('a limit that is no number is refused', async () => {
	for (const metres of ['1..0', '.', '1.']) await assert.rejects(make('odd', `${limits(metres)}a = box(1, 1, 1)\n${ready}`), /wants one line/);
});

test('only what is in models/ is built', async () => {
	for (const name of ['../models/letter-box', 'no-such']) await assert.rejects(build(name), /no such prop/);
});

test('a script that does not end in game_ready is refused', async () => {
	const twice = `a = box(1, 1, 1) | mat("x", color="#94693F")\nb = inst(a, at=[(3, 0, 0), (6, 0, 0)], rot=[(0, 0, 45), (0, 0, 0)])\n`;
	await assert.rejects(make('twice', limits(9) + twice), /as its last line/);
	await assert.rejects(make('twice', `${limits(9)}${twice}# ${ready}`), /as its last line/);
	const box = await readFile(new URL('models/letter-box.marmor', import.meta.url), 'utf8');
	await assert.rejects(make('box', box.replace(/^game_ready.*$/m, '')), /as its last line/);
});

test('a glb whose size or draws cannot be told is refused', () => {
	const glb = (nodes) => {
		const accessors = [{ min: [0, 0, 0], max: [1, 1, 1], count: 3 }];
		const text = JSON.stringify({ accessors, meshes: [{ primitives: [{ attributes: { POSITION: 0 } }] }], nodes, scenes: [{ nodes: nodes.map((_, i) => i) }] });
		const all = new Uint8Array(20 + text.length);
		new DataView(all.buffer).setUint32(12, text.length, true);
		all.set(new TextEncoder().encode(text), 20);
		return all;
	};
	assert.equal(weighs(glb([{ mesh: 0, scale: [2, 1, 1] }])).metres, 2);
	assert.throws(() => weighs(glb([{ mesh: 0 }, { mesh: 0 }])), /more than once/);
	assert.throws(() => weighs(glb([{ mesh: 0, rotation: [0, 0, 0.38, 0.92] }])), /turned/);
	assert.throws(() => weighs(glb([{ mesh: 0, matrix: [1] }])), /turned/);
});

test('two lines of limits are refused, as only one could hold', async () => {
	await assert.rejects(make('two', `${limits(1)}${limits(9)}${ready}`), /wants one line/);
});
