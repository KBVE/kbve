// How wide and high each way into a house of the village is between what stands about it: src/gaps.json, from the houses as bake/houses.mjs made them. Run after it.
import { readFileSync, writeFileSync } from 'node:fs';
import { NodeIO } from '@gltf-transform/core';
import { ALL_EXTENSIONS } from '@gltf-transform/extensions';
import { MeshoptDecoder } from 'meshoptimizer';
import { BufferGeometry, DoubleSide, Matrix4, Mesh, MeshBasicMaterial, Raycaster, Vector3 } from 'three';

const at = (p) => new URL(p, import.meta.url).pathname;
const PLANS = JSON.parse(readFileSync(at('../src/houses.json')));
/** How far before a wall and behind it is looked through, how fine, how far to either side and how high, in metres. */
const [DEEP, FINE, ASIDE, HIGH] = [0.45, 0.02, 1.8, 4.2];
const io = new NodeIO().registerExtensions(ALL_EXTENSIONS).registerDependencies({ 'meshopt.decoder': MeshoptDecoder });
const out = {};
for (const [name, plan] of Object.entries(PLANS)) {
	if (!plan.doors.length) continue;
	const all = [];
	for (const node of (await io.read(at(`../public/models/houses/${name}.glb`))).getRoot().listNodes()) {
		const m = new Matrix4().fromArray(node.getWorldMatrix());
		for (const p of node.getMesh()?.listPrimitives() ?? []) {
			const a = p.getAttribute('POSITION');
			const index = p.getIndices().getArray();
			for (let i = 0; i < index.length; i += 3) all.push([0, 1, 2].map((k) => new Vector3(...a.getElement(index[i + k], [])).applyMatrix4(m)));
		}
	}
	const ray = new Raycaster();
	ray.far = DEEP * 2;
	out[name] = plan.doors.map(([x, z, nx, nz, , sill]) => {
		const near = all.filter((t) => {
			const [us, ds] = [t.map((v) => (v.x - x) * nz - (v.z - z) * nx), t.map((v) => (v.x - x) * nx + (v.z - z) * nz)];
			return Math.min(...us) < ASIDE && Math.max(...us) > -ASIDE && Math.min(...ds) < DEEP && Math.max(...ds) > -DEEP;
		});
		const about = new Mesh(new BufferGeometry().setFromPoints(near.flat()), new MeshBasicMaterial({ side: DoubleSide }));
		const clear = (u, y) => {
			ray.set(new Vector3(x + nz * u + nx * DEEP, y, z - nx * u + nz * DEEP), new Vector3(-nx, 0, -nz));
			return !ray.intersectObject(about).length;
		};
		const open = (u) => [0.5, 1, 1.5].every((up) => clear(u, sill + up));
		let [from, to] = [0, 0];
		while (to < ASIDE && open(to + FINE)) to += FINE;
		while (from > -ASIDE && open(from - FINE)) from -= FINE;
		let head = 1.5;
		while (head < HIGH && clear((from + to) / 2, sill + head + FINE)) head += FINE;
		return [from, to, head].map((v) => Math.round(v * 100) / 100);
	});
	console.log(name, JSON.stringify(out[name]));
}
writeFileSync(at('../src/gaps.json'), `${JSON.stringify(out, null, '\t')}\n`);
