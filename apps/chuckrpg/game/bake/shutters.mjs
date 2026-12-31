// Which triangles of each house's walls are the boards in its windows: src/shutters.json, from bake/shuts.json and the models the page has. Run after bake/houses.mjs.
import { createHash } from 'node:crypto';
import { readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { NodeIO } from '@gltf-transform/core';
import { ALL_EXTENSIONS } from '@gltf-transform/extensions';
import { MeshoptDecoder } from 'meshoptimizer';
import { Matrix4, Vector3 } from 'three';

const here = import.meta.dirname;
/** How near a board's box a corner counts as the board's, in metres: the houses' own shape is simplified by as much. */
const NEAR = 0.02;
/** How many triangles are seen of a board at the least, which is two of its sides. Fewer are a sliver of the frame. */
const BOARD = 4;
await MeshoptDecoder.ready;
const io = new NodeIO().registerExtensions(ALL_EXTENSIONS).registerDependencies({ 'meshopt.decoder': MeshoptDecoder });
const out = {};
for (const [house, boards] of Object.entries(JSON.parse(readFileSync(join(here, 'shuts.json'), 'utf8')))) {
	const file = readFileSync(join(here, `../public/models/houses/${house}.glb`));
	const walls = [];
	(await io.readBinary(file)).getRoot().listScenes()[0].traverse((node) => {
		for (const p of node.getMesh()?.listPrimitives() ?? []) if (p.getMaterial()?.getAlphaMode() !== 'MASK') walls.push([p, new Matrix4().fromArray(node.getWorldMatrix())]);
	});
	if (walls.length !== 1) throw new Error(`${house} has ${walls.length} draws of walls, and the page takes boards out of one`);
	const [[wall, matrix]] = walls;
	const [at, index] = [wall.getAttribute('POSITION'), wall.getIndices().getArray()];
	const v = new Vector3();
	const of = Array.from({ length: at.getCount() }, (_, i) => {
		v.fromArray(at.getElement(i, [])).applyMatrix4(matrix);
		return boards.flatMap((b, k) => (Math.abs(v.x - b[0]) < b[3] + NEAR && Math.abs(v.y - b[1]) < b[4] + NEAR && Math.abs(v.z - b[2]) < b[5] + NEAR ? [k] : []));
	});
	const board = Array.from({ length: index.length / 3 }, (_, t) => of[index[t * 3]].filter((k) => of[index[t * 3 + 1]].includes(k) && of[index[t * 3 + 2]].includes(k)));
	const many = boards.map((_, k) => board.filter((all) => all.includes(k)).length);
	const gone = [];
	let last = 0;
	for (let t = 0; t < board.length; ) {
		let end = t;
		while (end < board.length && board[end].some((k) => many[k] >= BOARD)) end++;
		if (end > t) {
			gone.push(t - last, end - t);
			last = end;
		}
		t = end + 1;
	}
	console.log(house, boards.length, 'boards of', Math.min(...many), 'to', Math.max(...many), 'triangles, in', gone.length / 2, 'runs');
	out[house] = { model: createHash('sha256').update(file).digest('hex'), triangles: board.length, gone };
}
writeFileSync(join(here, '../src/shutters.json'), `${JSON.stringify(out)}\n`);
