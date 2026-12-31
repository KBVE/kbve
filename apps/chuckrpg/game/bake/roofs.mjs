// How high the top of each house is over each part of it, measured from its model.
import { readdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { NodeIO } from '@gltf-transform/core';
import { ALL_EXTENSIONS } from '@gltf-transform/extensions';
import { MeshoptDecoder } from 'meshoptimizer';
import { Matrix4, Vector3 } from 'three';

const here = import.meta.dirname;
const HOUSES = join(here, '../public/models/houses');
/** How wide a cell is, how fine a height is kept, and how far apart a face is looked at, in metres. */
const [CELL, STEP, LOOKS] = [0.5, 0.25, 0.2];
/** The sign for nothing; each after it is a step higher. */
const NONE = 35;

const io = new NodeIO().registerExtensions(ALL_EXTENSIONS).registerDependencies({ 'meshopt.decoder': MeshoptDecoder });
const all = {};
for (const file of readdirSync(HOUSES).filter((f) => f.endsWith('.glb') && !f.includes('_within')).sort()) {
	const doc = await io.read(join(HOUSES, file));
	const tops = new Map();
	for (const node of doc.getRoot().listNodes()) {
		const into = new Matrix4().fromArray(node.getWorldMatrix());
		for (const prim of node.getMesh()?.listPrimitives() ?? []) {
			const [at, index] = [prim.getAttribute('POSITION'), prim.getIndices()];
			const corner = (i) => new Vector3(...at.getElement(index ? index.getScalar(i) : i, [])).applyMatrix4(into);
			for (let i = 0; i < (index ?? at).getCount(); i += 3) {
				const [a, b, c] = [corner(i), corner(i + 1), corner(i + 2)];
				const [ab, ac] = [b.sub(a), c.sub(a)];
				const n = Math.max(1, Math.ceil(Math.max(ab.length(), ac.length(), ab.distanceTo(ac)) / LOOKS));
				for (let u = 0; u <= n; u++)
					for (let v = 0; u + v <= n; v++) {
						const y = a.y + (ab.y * u + ac.y * v) / n;
						const key = `${Math.floor((a.x + (ab.x * u + ac.x * v) / n) / CELL)},${Math.floor((a.z + (ab.z * u + ac.z * v) / n) / CELL)}`;
						if (y > 0 && !(tops.get(key) >= y)) tops.set(key, y);
					}
			}
		}
	}
	const cells = [...tops.keys()].map((k) => k.split(',').map(Number));
	const [x, z] = [0, 1].map((k) => Math.min(...cells.map((c) => c[k])));
	const [w, d] = [x, z].map((from, k) => Math.max(...cells.map((c) => c[k])) - from + 1);
	const rows = Array.from({ length: d }, (_, j) => String.fromCharCode(...Array.from({ length: w }, (_, i) => NONE + Math.ceil((tops.get(`${x + i},${z + j}`) ?? 0) / STEP))));
	all[file.slice(0, -4)] = { x: x * CELL, z: z * CELL, rows };
}
writeFileSync(join(here, '../src/roofs.json'), `${JSON.stringify({ cell: CELL, step: STEP, none: NONE, houses: all })}\n`);
