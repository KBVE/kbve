// Getting on a horse with the template's clip: the player's body and an ally's go through the same climb, from the horse's right.
import { Vector3, type Object3D } from 'three';

/** How far through the mount the body is drawn toward the seat rather than lifted by the clip alone. */
const DRAWN = 0.55;
/** Where the eyes are from the head bone, in its body's space: ahead of it and a little up. */
const EYES = new Vector3(0, 0.08, 0.1);
const UP = new Vector3(0, 1, 0);

/** How far toward the seat the body is drawn, `t` of the way through the mount. */
export function drawn(t: number): number {
	const k = Math.max(0, Math.min(1, (t - DRAWN) / (1 - DRAWN)));
	return k * k * (3 - 2 * k);
}

/** Where `figure`'s eyes are, into `out`. */
export function eyes(figure: Object3D, out: Vector3): Vector3 {
	figure.getObjectByName('head')!.getWorldPosition(out);
	return out.add(EYES.clone().applyAxisAngle(UP, figure.rotation.y));
}

/** The way `figure`'s hips face, as a camera's yaw. The character's left is its +x. */
export function facing(figure: Object3D): number {
	const left = figure.getObjectByName('thigh_l')!.getWorldPosition(new Vector3()).sub(figure.getObjectByName('thigh_r')!.getWorldPosition(new Vector3()));
	return Math.atan2(left.z, -left.x);
}
