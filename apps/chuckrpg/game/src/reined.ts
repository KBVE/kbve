import { Bone, Skeleton, Vector3, type BufferAttribute, type Object3D, type SkinnedMesh } from 'three';

/** How many bones each rein is hung from. */
export const LINKS = 8;
const SIDES = ['l', 'r'] as const;

export const link = (side: 'l' | 'r', i: number) => `rope_${side}_${i}`;

/** Where each rein starts at the bit, in the jaw bone's own space, and the name of that bone. */
export interface Rig {
	jaw: string;
	bits: [Vector3, Vector3];
}

/** Hangs a loaded horse's reins from chains of bones of their own, so that they can swing: each vertex goes to the two links either side of where it lies along its rein. */
export function rerig(scene: Object3D, jaw = 'c_jawbone_x'): Rig | null {
	scene.updateMatrixWorld(true);
	let tack: SkinnedMesh | null = null;
	scene.traverse((o) => {
		if ((o as SkinnedMesh).isSkinnedMesh && o.name.startsWith('tack')) tack = o as SkinnedMesh;
	});
	const mesh = tack as SkinnedMesh | null;
	const chin = scene.getObjectByName(jaw);
	if (!mesh || !chin) return null;
	const { bones, boneInverses } = mesh.skeleton;
	const ends = SIDES.map((s) => bones.findIndex((b) => b.name === `cc_rein_${s}`));
	if (ends.includes(-1)) return null;
	const g = mesh.geometry;
	const [where, index, weight] = (['position', 'skinIndex', 'skinWeight'] as const).map((n) => g.getAttribute(n) as BufferAttribute);
	const p = new Vector3();
	const all = [...bones];
	const inverses = [...boneInverses];
	const bits: Vector3[] = [];
	SIDES.forEach((side, s) => {
		const verts: { i: number; at: Vector3; on: number }[] = [];
		for (let i = 0; i < where.count; i++) {
			let on = 0;
			for (let k = 0; k < 4; k++) if (index.getComponent(i, k) === ends[s]) on += weight.getComponent(i, k);
			if (on > 0.01) verts.push({ i, at: p.fromBufferAttribute(where, i).applyMatrix4(mesh.matrixWorld).clone(), on });
		}
		const mean = (pick: (on: number) => boolean) => {
			const some = verts.filter((v) => pick(v.on));
			return some.reduce((m, v) => m.add(v.at), new Vector3()).divideScalar(Math.max(1, some.length));
		};
		const [from, to] = [mean((on) => on < 0.15), mean((on) => on > 0.85)];
		const along = to.clone().sub(from);
		const long = along.length() || 1;
		along.divideScalar(long);
		const first = all.length;
		for (let k = 0; k < LINKS; k++) {
			const bone = new Bone();
			bone.name = link(side, k);
			bone.position.copy(scene.worldToLocal(from.clone().lerp(to, k / (LINKS - 1))));
			scene.add(bone);
			bone.updateMatrixWorld(true);
			all.push(bone);
			inverses.push(bone.matrixWorld.clone().invert());
		}
		for (const { i, at } of verts) {
			const f = Math.min(1, Math.max(0, at.clone().sub(from).dot(along) / long)) * (LINKS - 1);
			const k = Math.min(LINKS - 2, Math.floor(f));
			index.setXYZW(i, first + k, first + k + 1, 0, 0);
			weight.setXYZW(i, 1 - (f - k), f - k, 0, 0);
		}
		bits.push(chin.worldToLocal(from.clone()));
	});
	index.needsUpdate = weight.needsUpdate = true;
	mesh.bind(new Skeleton(all, inverses), mesh.bindMatrix);
	return { jaw, bits: [bits[0], bits[1]] };
}
