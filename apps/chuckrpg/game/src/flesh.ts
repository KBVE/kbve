/** A skinned body's flesh as a capsule about each bone, fitted to the vertices that bone moves: what strikes it, and where. */
import { Matrix4, Vector3, type Object3D, type SkinnedMesh } from 'three';

/** How much of a bone's vertices its capsule takes in: the rest are the odd few that stick out. */
const TAKES = 0.8;
/** The fewest vertices a bone moves for it to have flesh of its own. */
const FEWEST = 24;

/** One bone's capsule: from the bone to the middle of its children, `r` about that, in the body's own units. */
export interface Limb {
	bone: string;
	to: string[];
	r: number;
}

/** Fits a capsule to each bone of the body with the most vertices under `scene`, in its bind pose. */
export function fit(scene: Object3D): { limbs: Limb[]; body: string } | null {
	let body: SkinnedMesh | null = null;
	scene.traverse((o) => {
		const m = o as SkinnedMesh;
		if (m.isSkinnedMesh && (!body || m.geometry.attributes.position.count > body.geometry.attributes.position.count)) body = m;
	});
	if (!body) return null;
	const { geometry, skeleton, bindMatrix } = body as SkinnedMesh;
	const bones = skeleton.bones;
	const at = skeleton.boneInverses.map((inv) => new Vector3().setFromMatrixPosition(new Matrix4().copy(inv).invert()));
	const kids = bones.map((b) => b.children.flatMap((c) => (bones.includes(c as never) ? [bones.indexOf(c as never)] : [])));
	const ends = kids.map((k, i) => (k.length ? k.reduce((s, j) => s.add(at[j]), new Vector3()).divideScalar(k.length) : at[i]));
	const far: number[][] = bones.map(() => []);
	const [pos, index, weight] = [geometry.attributes.position, geometry.attributes.skinIndex, geometry.attributes.skinWeight];
	const v = new Vector3();
	for (let i = 0; i < pos.count; i++) {
		let [best, most] = [0, -1];
		for (let k = 0; k < 4; k++) if (weight.getComponent(i, k) > most) [best, most] = [index.getComponent(i, k), weight.getComponent(i, k)];
		v.fromBufferAttribute(pos, i).applyMatrix4(bindMatrix);
		far[best].push(apart(v, at[best], ends[best]));
	}
	const limbs = bones.flatMap((b, i) => {
		if (far[i].length < FEWEST) return [];
		const sorted = far[i].sort((x, y) => x - y);
		return [{ bone: b.name, to: kids[i].map((j) => bones[j].name), r: sorted[Math.floor(sorted.length * TAKES)] }];
	});
	return { limbs, body: (body as SkinnedMesh).name };
}

/** How far `p` is from the segment `a` to `b`. */
function apart(p: Vector3, a: Vector3, b: Vector3): number {
	const ab = b.clone().sub(a);
	const t = ab.lengthSq() > 1e-12 ? Math.max(0, Math.min(1, p.clone().sub(a).dot(ab) / ab.lengthSq())) : 0;
	return p.distanceTo(a.clone().addScaledVector(ab, t));
}

/** The test for one copy of the body: which bone's flesh `at` is in, if any. */
export function flesh(root: Object3D, { limbs, body }: { limbs: Limb[]; body: string }): (at: Vector3) => Object3D | null {
	const mesh = root.getObjectByName(body) as SkinnedMesh;
	const parts = limbs.flatMap(({ bone, to, r }) => {
		const b = root.getObjectByName(bone);
		return b ? [{ b, to: to.flatMap((n) => root.getObjectByName(n) ?? []), r }] : [];
	});
	const [a, e, s] = [new Vector3(), new Vector3(), new Vector3()];
	const toWorld = new Matrix4();
	return (at) => {
		const scale = s.setFromMatrixScale(toWorld.multiplyMatrices(mesh.matrixWorld, mesh.bindMatrixInverse)).x;
		let [hit, least] = [null as Object3D | null, Infinity];
		for (const { b, to, r } of parts) {
			b.getWorldPosition(a);
			if (to.length) e.set(0, 0, 0);
			for (const c of to) e.add(c.getWorldPosition(s.clone()));
			if (to.length) e.divideScalar(to.length);
			else e.copy(a);
			const d = apart(at, a, e) - r * scale;
			if (d < 0 && d < least) [hit, least] = [b, d];
		}
		return hit;
	};
}
