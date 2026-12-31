import { BufferAttribute, BufferGeometry, Vector3 } from 'three';

/** A low, hard-edged splinter along +z, by where its rings lie: each how far along, in metres, and how wide. It comes to a point at both ends. */
export function needle(tail: number, rings: readonly (readonly [along: number, r: number])[], tip: number, sides: number): BufferGeometry {
	const at = ([z, r]: readonly [number, number], i: number, turn: number) => new Vector3(Math.cos(((i + turn) / sides) * Math.PI * 2) * r, Math.sin(((i + turn) / sides) * Math.PI * 2) * r, z);
	const [position, normal, uv]: number[][] = [[], [], []];
	const high = (z: number) => 0.04 + (0.92 * (z - tail)) / (tip - tail);
	const face = (i: number, ...corners: Vector3[]) => {
		const [a, b, c] = corners;
		const n = b.clone().sub(a).cross(c.clone().sub(a)).normalize();
		corners.forEach((p, k) => {
			position.push(...p.toArray());
			normal.push(...n.toArray());
			uv.push((i + (k === 1 ? 0.9 : 0.1)) / sides, high(p.z));
		});
	};
	const [back, front] = [new Vector3(0, 0, tail), new Vector3(0, 0, tip)];
	for (let i = 0; i < sides; i++) {
		// Each ring is turned a little on the last, or its facets would all flash at once.
		const ring = rings.map((r, k) => [at(r, i, k * 0.3), at(r, i + 1, k * 0.3)]);
		face(i, back, ring[0][1], ring[0][0]);
		for (let k = 1; k < ring.length; k++) {
			face(i, ring[k - 1][0], ring[k - 1][1], ring[k][0]);
			face(i, ring[k - 1][1], ring[k][1], ring[k][0]);
		}
		face(i, ring.at(-1)![0], ring.at(-1)![1], front);
	}
	const g = new BufferGeometry();
	for (const [name, all, n] of [['position', position, 3], ['normal', normal, 3], ['uv', uv, 2]] as const) g.setAttribute(name, new BufferAttribute(new Float32Array(all), n));
	return g;
}
