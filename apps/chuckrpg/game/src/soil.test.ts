import { BatchedMesh, MeshBasicMaterial, PerspectiveCamera, type Camera, type Object3D } from 'three';
import { expect, it } from 'vitest';
import { Soil } from './soil';
import { PIECE, PIECES, height, land, recentred, shape } from './valley';

/** What the graphics card would be told to draw of it: where each piece begins, by its first corner. */
function drawn(mesh: BatchedMesh, camera: Camera): string[] {
	if (!mesh.visible) return [];
	const all = mesh as unknown as { _multiDrawStarts: Int32Array; _multiDrawCounts: Int32Array; _multiDrawCount: number };
	mesh.onBeforeRender({} as never, null as never, camera, mesh.geometry, mesh.material as never, null as never);
	const [index, position] = [mesh.geometry.getIndex()!, mesh.geometry.getAttribute('position')];
	return Array.from({ length: all._multiDrawCount }, (_, i) => {
		expect(all._multiDrawCounts[i]).toBe(PIECE * PIECE * 6);
		const v = index.getX(all._multiDrawStarts[i] / index.array.BYTES_PER_ELEMENT);
		return `${position.getX(v)},${position.getZ(v)}`;
	}).sort();
}
const corner = ({ position }: { position: Float32Array }) => `${position[0]},${position[2]}`;
const above = new PerspectiveCamera(179, 1, 0.1, 1e5);
above.position.set(0, 9000, 0);
above.lookAt(0, 0, 0.01);
above.updateMatrixWorld();

it('the ground is drawn whole, in one go, and is what is laid about a new centre only once that is turned up', () => {
	const [here, there] = [[...land({ x: 0, z: 0 })], [...land(recentred(400, 400)!)]];
	expect([here.length, there.length]).toEqual([PIECES, PIECES]);
	const soil = new Soil(PIECES, PIECE, new MeshBasicMaterial());
	const seen = () => soil.meshes.flatMap((m) => drawn(m, above));
	soil.lay(here[0]);
	expect(soil.meshes.map((m) => m.geometry.getAttribute('position')?.count), 'both have their room from the start').toEqual([PIECES * 17 * 17, PIECES * 17 * 17]);
	here.slice(1, 5).forEach((p) => soil.lay(p));
	expect(seen()).toEqual(here.slice(0, 5).map(corner).sort());
	here.slice(5).forEach((p) => soil.lay(p));
	expect(seen()).toEqual(here.map(corner).sort());
	for (const [next, was] of [[there, here], [here, there], [there, here]]) {
		next.forEach((p) => {
			soil.spare(p);
		});
		expect(seen()).toEqual(was.map(corner).sort());
		soil.turn();
		expect(seen()).toEqual(next.map(corner).sort());
		const { mesh } = { mesh: soil.meshes.find((m) => m.visible)! };
		const at = mesh.geometry.getAttribute('position');
		for (let i = 0; i < at.count; i += 9001) if (i % (17 * 17) === 0) expect(at.getY(i)).toBeCloseTo(height(at.getX(i), at.getZ(i)), 3);
	}
	expect(() => soil.lay(there[0])).toThrow('more ground');
});

it('a piece is left out just when it would be were it drawn by itself, and nothing is drawn to hand it over', () => {
	const pieces = [...land({ x: 0, z: 0 })];
	const soil = new Soil(PIECES, PIECE, new MeshBasicMaterial());
	pieces.forEach((p) => soil.lay(p));
	const eye = new PerspectiveCamera(70, 1.8, 0.1, 3000);
	for (let k = 0; k < 8; k++) {
		eye.position.set(k * 13, 20, -k * 9);
		eye.rotation.set(0, k * 0.8, 0);
		eye.updateMatrixWorld();
		const planes = eye.projectionMatrix.clone().multiply(eye.matrixWorldInverse).elements;
		const row = (i: number, s: number) => [0, 1, 2, 3].map((c) => planes[c * 4 + 3] + s * planes[c * 4 + i]);
		const sides = [0, 1, 2].flatMap((i) => [row(i, 1), row(i, -1)]).map((p) => p.map((v) => v / Math.hypot(p[0], p[1], p[2])));
		const sees = pieces.filter((p) => {
			const { center: c, radius } = shape(p).boundingSphere!;
			return sides.every(([a, b, d, e]) => a * c.x + b * c.y + d * c.z + e >= -radius);
		});
		expect(drawn(soil.meshes[0], eye)).toEqual(sees.map(corner).sort());
		expect(sees.length).toBeLessThan(PIECES * 0.7);
	}
	const handed: [Object3D, number][] = [];
	soil.upload({ render: (o: BatchedMesh, c: Camera) => handed.push([o, drawn(o, c).length]) } as never);
	expect(handed).toEqual(soil.meshes.map((m) => [m, 0]));
	expect(soil.meshes.map((m) => m.visible)).toEqual([true, false]);
});
