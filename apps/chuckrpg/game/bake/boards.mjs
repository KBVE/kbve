// Where on its wall each house's sign hangs, by its widest door: src/boards.json, from the houses as bake/houses.mjs made them. Run after it.
import { readFileSync, writeFileSync } from 'node:fs';
import { NodeIO } from '@gltf-transform/core';
import { ALL_EXTENSIONS } from '@gltf-transform/extensions';
import { MeshoptDecoder } from 'meshoptimizer';
import { DoubleSide, BufferAttribute, BufferGeometry, Matrix4, Mesh, MeshBasicMaterial, Raycaster, Vector3 } from 'three';

const at = (p) => new URL(p, import.meta.url).pathname;
const PLANS = JSON.parse(readFileSync(at('../src/houses.json')));
/** The board's half side, how uneven the wall behind it may be, and how far before the doorway the search begins, in metres. */
const HALF = 0.31;
const ROUGH = 0.12;
const FROM = 1.2;
/** How far about it ivy's leaves reach from where they grow. */
const LEAFY = 0.25;
const io = new NodeIO().registerExtensions(ALL_EXTENSIONS).registerDependencies({ 'meshopt.decoder': MeshoptDecoder });
const out = {};
for (const [name, plan] of Object.entries(PLANS)) {
	if (!plan.doors.length) continue;
	const all = [];
	const ivy = JSON.parse(readFileSync(at(`../src/climbs/${name}.json`))).flatMap(({ stems, sprays }) => [...stems.flatMap((s) => Array.from({ length: s.length / 4 }, (_, i) => new Vector3(s[i * 4], s[i * 4 + 1], s[i * 4 + 2]))), ...sprays.map((s) => new Vector3(...s))]);
	for (const node of (await io.read(at(`../public/models/houses/${name}.glb`))).getRoot().listNodes()) {
		const m = new Matrix4().fromArray(node.getWorldMatrix());
		for (const p of node.getMesh()?.listPrimitives() ?? []) {
			const a = p.getAttribute('POSITION');
			const index = p.getIndices().getArray();
			for (let i = 0; i < index.length; i += 3) all.push([0, 1, 2].map((k) => new Vector3(...a.getElement(index[i + k], [])).applyMatrix4(m)));
		}
	}
	const ray = new Raycaster();
	const found = [];
	for (const [x, z, nx, nz, wide, sill] of plan.doors) {
		// Only what is about the door is looked at, or a longhouse takes minutes.
		const near = all.filter((t) => t.some((v) => Math.hypot(v.x - x, v.z - z) < 4 && v.y > sill + 1 && v.y < sill + 3.6) || t[0].distanceTo(t[1]) > 2 || t[1].distanceTo(t[2]) > 2);
		const about = new Mesh(new BufferGeometry().setFromPoints(near.flat()), new MeshBasicMaterial({ side: DoubleSide }));
		for (const side of [-1, 1])
			for (let off = wide / 2 + HALF + 0.12; off < wide / 2 + 2; off += 0.1)
				for (const up of [1.95, 1.75, 2.15, 2.4, 2.7, 3]) {
					const c = new Vector3(x + nz * off * side + nx * FROM, sill + up, z - nx * off * side + nz * FROM);
					if (ivy.some((v) => Math.abs((v.x - c.x) * nz - (v.z - c.z) * nx) < HALF + LEAFY && Math.abs(v.y - c.y) < HALF + LEAFY && Math.abs((v.x - c.x) * nx + (v.z - c.z) * nz) < FROM + 0.8)) continue;
					const depths = [];
					for (const u of [-1, -0.5, 0, 0.5, 1])
						for (const v of [-1, -0.5, 0, 0.5, 1]) {
							ray.set(c.clone().add(new Vector3(nz * u * HALF, v * HALF, -nx * u * HALF)), new Vector3(-nx, 0, -nz));
							depths.push(ray.intersectObject(about)[0]?.distance ?? Infinity);
						}
					const [least, most] = [Math.min(...depths), Math.max(...depths)];
					if (least < 0.4 || most > FROM + 0.8 || most - least > ROUGH) continue;
					found.push({ at: [c.x - nx * least, c.y, c.z - nz * least, nx, nz], cost: off - wide / 2 + (most - least) * 4 - wide + Math.abs(up - 1.95) });
				}
	}
	found.sort((a, b) => a.cost - b.cost);
	console.log(name, found.length, 'places', found[0]?.at.map((v) => +v.toFixed(2)).join() ?? 'none');
	if (found[0]) out[name] = found[0].at.map((v) => Math.round(v * 100) / 100);
}
writeFileSync(at('../src/boards.json'), `${JSON.stringify(out, null, '\t')}\n`);
