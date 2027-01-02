import { DoubleSide, Mesh, MeshBasicMaterial, Raycaster, Vector3 } from 'three';
import { wild } from './cavern';
import { BLOCK, CELL, type Spot } from './dungeon';
import { masonry } from './masonry';
import type { Warren } from './warren';

/** The built faces of a dungeon, each block made as it is first asked about: how high those overhead are at a place, the lowest first, and whether any is between two places. */
export function faces(w: Warren) {
	const made = new Map<string, Mesh>();
	const ray = new Raycaster();
	const block = ({ x, z }: Spot): Mesh => {
		const [bx, bz] = [Math.floor(x / CELL / BLOCK), Math.floor(z / CELL / BLOCK)];
		const id = `${bx},${bz}`;
		if (!made.has(id)) made.set(id, new Mesh(masonry(w.open, w.filled, w.taken, bx * BLOCK, bz * BLOCK, BLOCK, undefined, w.high, undefined, undefined, w.stair, wild(bx * BLOCK, 0), w.fails, w.lift), new MeshBasicMaterial({ side: DoubleSide })));
		return made.get(id)!;
	};
	const meets = (from: Vector3, to: Vector3, all: Mesh[]) => {
		ray.set(from, to.clone().sub(from).normalize());
		ray.far = from.distanceTo(to);
		return ray.intersectObjects(all).map((hit) => hit.point.y);
	};
	return {
		over: ({ x, z }: Spot): number[] => meets(new Vector3(x, 1.5, z), new Vector3(x, 9, z), [block({ x, z })]),
		between: (from: Vector3, to: Vector3): boolean => meets(from, to, [...new Set([from, to, { x: from.x, z: to.z }, { x: to.x, z: from.z }].map(block))]).length > 0,
	};
}
