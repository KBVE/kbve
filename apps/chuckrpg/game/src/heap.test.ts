import { Bone, BufferAttribute, BufferGeometry, Matrix4, MeshBasicMaterial, Object3D, Skeleton, SkinnedMesh, Vector3 } from 'three';
import { describe, expect, it } from 'vitest';
import { PEACE } from './modules';
import { block } from './layout';
import { Warren } from './warren';
import { HEAPS, Ossuary, RISES } from './heap';

/** Eight boxes, each on a joint of its own, the last of them the head. */
function body(): SkinnedMesh {
	const joints = Array.from({ length: 8 }, (_, i) => Object.assign(new Bone(), { name: i === 7 ? 'head' : `part ${i}` }));
	joints.forEach((b, i) => b.position.set((i % 2) * 0.3, 0.2 + i * 0.2, 0));
	const [position, skin, index]: number[][] = [[], [], []];
	joints.forEach((b, i) => {
		const n = position.length / 3;
		for (let k = 0; k < 8; k++) position.push(b.position.x + (k & 1 ? 0.12 : -0.12), b.position.y + (k & 2 ? 0.04 : -0.04), k & 4 ? 0.02 : -0.02);
		for (let k = 0; k < 8; k++) skin.push(i, 0, 0, 0);
		for (const f of [0, 2, 1, 1, 2, 3, 4, 5, 6, 5, 7, 6, 0, 1, 4, 1, 5, 4, 2, 6, 3, 3, 6, 7, 0, 4, 2, 2, 4, 6, 1, 3, 5, 3, 7, 5]) index.push(n + f);
	});
	const g = new BufferGeometry();
	g.setAttribute('position', new BufferAttribute(Float32Array.from(position), 3));
	g.setAttribute('uv', new BufferAttribute(new Float32Array((position.length / 3) * 2), 2));
	g.setAttribute('skinIndex', new BufferAttribute(Uint16Array.from(skin), 4));
	g.setAttribute('skinWeight', new BufferAttribute(Float32Array.from(skin, (_, i) => (i % 4 ? 0 : 1)), 4));
	g.setIndex(index);
	g.computeVertexNormals();
	const mesh = new SkinnedMesh(g);
	new Object3D().add(mesh, ...joints).updateMatrixWorld(true);
	mesh.bind(new Skeleton(joints), new Matrix4());
	return mesh;
}

describe('heaps of bones', () => {
	const whole = body();
	const dead = new Ossuary(whole.geometry, whole.skeleton, whole.bindMatrix, new MeshBasicMaterial());

	it('get up from where a fallen body has them', () => {
		const [fallen, up] = [body(), body()];
		const at = new Vector3(4, 0, -3);
		fallen.parent!.position.copy(at);
		fallen.parent!.rotation.x = Math.PI / 2;
		fallen.parent!.updateMatrixWorld(true);
		up.parent!.position.copy(at);
		up.parent!.updateMatrixWorld(true);
		const rising = dead.rouse(fallen, at, up);
		const skull = rising.mesh.skeleton.bones.at(-1)!;
		const where = () => new Vector3().setFromMatrixPosition(skull.matrixWorld);
		const lies = fallen.skeleton.bones.at(-1)!.getWorldPosition(new Vector3());
		expect(where().distanceTo(lies)).toBeLessThan(0.02);
		for (let t = 0; t < RISES; t += 1 / 60) rising.update(1 / 60);
		expect(rising.done).toBe(true);
		expect(where().distanceTo(up.skeleton.bones.at(-1)!.getWorldPosition(new Vector3()))).toBeLessThan(0.02);
	});

	it('lie on the floor, with all the bones of one body in each', () => {
		expect(dead.heaps).toHaveLength(HEAPS);
		dead.shades.forEach((g, i) => expect(g.getAttribute('position').count).toBeLessThan(dead.heaps[i].getAttribute('position').count / 2));
		for (const g of dead.heaps) {
			expect(g.getAttribute('position').count).toBe(8 * 36);
			g.computeBoundingBox();
			expect(g.boundingBox!.min.y).toBeGreaterThan(-0.04);
			expect(g.boundingBox!.max.y).toBeLessThan(0.6);
		}
	});

	it('start where the heap lay and end as the body stands, wherever it has gone by then', () => {
		const other = body();
		const at = new Vector3(5, 0, -3);
		const rising = dead.raise(1, at, 0.7, other);
		const p = new Vector3();
		const spot = (i: number) => rising.mesh.getVertexPosition(i, p.clone());
		const lay = new Vector3().fromBufferAttribute(dead.heaps[1].getAttribute('position') as BufferAttribute, 50).applyAxisAngle(new Vector3(0, 1, 0), 0.7).add(at);
		expect(spot(50).distanceTo(lay)).toBeLessThan(1e-4);

		other.parent!.position.set(4, 0, -2);
		other.parent!.updateMatrixWorld(true);
		other.skeleton.bones[3].rotation.z = 0.6;
		other.parent!.updateMatrixWorld(true);
		for (let t = 0; t < RISES; t += 1 / 60) rising.update(1 / 60);
		rising.update(1 / 60);
		expect(rising.done).toBe(true);
		const ends = Array.from({ length: other.geometry.getAttribute('position').count }, (_, i) => other.localToWorld(other.getVertexPosition(i, new Vector3())));
		for (let i = 0; i < 8 * 36; i++) expect(Math.min(...ends.map((e) => e.distanceTo(spot(i))))).toBeLessThan(1e-3);
	});

	it('fly apart when struck, come to lie on the floor, and sink away', () => {
		const rising = dead.raise(0, new Vector3(1, 0, 1), 0, whole);
		rising.update(0.9);
		rising.burst(new Vector3(1, 0, 1), new Vector3(1, 0, 0));
		const level = { collide: () => {}, ground: () => 0 };
		for (let t = 0; t < 6; t += 1 / 60) rising.fall(1 / 60, level);
		const places = rising.mesh.skeleton.bones.map((b) => new Vector3().setFromMatrixPosition(b.matrixWorld));
		for (const p of places) {
			expect(p.y).toBeGreaterThan(0);
			expect(p.y).toBeLessThan(0.15);
			expect(p.distanceTo(new Vector3(1, 0, 1))).toBeLessThan(5);
		}
		expect(places.reduce((n, p) => n + p.x, 0) / 8).toBeGreaterThan(1.1);
		expect(rising.done).toBe(false);
		for (let t = 0; t < 40; t += 1 / 30) rising.fall(1 / 30, level);
		expect(rising.done).toBe(true);
	});

	it('are in some blocks and get up in some, but not near the start, nor in what stands there', () => {
		let [all, traps] = [0, 0];
		for (let seed = 0; seed < 60; seed++)
			for (const bx of [0, 1]) {
				const b = block(seed, bx, 0);
				const { start } = new Warren(seed);
				for (const h of b.heaps) {
					all++;
					for (const p of b.props) if (p.kind !== 'painting') expect(Math.hypot(p.x - h.x, p.z - h.z)).toBeGreaterThan(1.2);
					if (!h.trap) continue;
					traps++;
					if (!bx) expect(Math.hypot(h.x - start.x, h.z - start.z)).toBeGreaterThanOrEqual(PEACE);
				}
			}
		expect(all).toBeGreaterThan(30);
		expect(traps).toBeGreaterThan(all / 3);
		expect(traps).toBeLessThan(all);
	});

	it('are gone from where they lay once they have got up', () => {
		const w = Array.from({ length: 20 }, (_, i) => new Warren(i)).find((one) => one.block(1, 0).heaps.length)!;
		const [h] = w.block(1, 0).heaps;
		expect(w.heaps(h, 1).map((x) => x.id)).toContain(h.id);
		w.risen.add(h.id);
		expect(w.heaps(h, 1)).toHaveLength(0);
	});
});
