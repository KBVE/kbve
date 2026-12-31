import { BufferAttribute, BufferGeometry, Mesh, MeshBasicMaterial, Raycaster, Vector3, type Object3D } from 'three';

/** What is seen from near `at`, no further than `far` from there: how far off that is, or Infinity. Only the faces about are looked through, or it would take a minute. */
export function looker(all: Object3D[], at: { x: number; z: number }, far: number): (from: Vector3, way: Vector3) => number {
	const kept: number[] = [];
	const c = [new Vector3(), new Vector3(), new Vector3()];
	for (const m of all) {
		if (!(m instanceof Mesh)) continue;
		m.updateMatrixWorld(true);
		const g = m.geometry as BufferGeometry;
		const p = g.getAttribute('position');
		for (let t = 0; t < g.index!.count; t += 3) {
			c.forEach((v, k) => v.fromBufferAttribute(p, g.index!.getX(t + k)).applyMatrix4(m.matrixWorld));
			if (c.some((v) => Math.hypot(v.x - at.x, v.z - at.z) < far)) for (const v of c) kept.push(v.x - at.x, v.y, v.z - at.z);
		}
	}
	const g = new BufferGeometry().setAttribute('position', new BufferAttribute(new Float32Array(kept), 3));
	const mesh = new Mesh(g, new MeshBasicMaterial());
	const ray = new Raycaster();
	return (from, way) => {
		ray.set(new Vector3(from.x - at.x, from.y, from.z - at.z), way);
		return ray.intersectObject(mesh)[0]?.distance ?? Infinity;
	};
}

/** Ways to look, evenly all round. */
export const round = (n: number) =>
	Array.from({ length: n }, (_, i) => {
		const y = 1 - (2 * (i + 0.5)) / n;
		const a = i * 2.39996;
		return new Vector3(Math.cos(a) * Math.sqrt(1 - y * y), y, Math.sin(a) * Math.sqrt(1 - y * y));
	});
