import { Object3D, Skeleton, type Bone } from 'three';

/** Which run of pictures of things that stay where they are is being made, and whether one is. */
let [run, still] = [0, false];
/** Makes several pictures while nothing moves: each skeleton is worked out for the first of them alone. */
export function holding(draws: () => void): void {
	const was = still;
	run++;
	still = true;
	try {
		draws();
	} finally {
		still = was;
		run++;
	}
}

const known = new WeakMap<Skeleton, number>();
/** Whether there is anything but bones on a bone. */
const bears = (bone: Object3D): boolean => bone.children.some((c) => !(c as Bone).isBone || c.visible);
/** The renderer goes through all that is `visible`, and there are more bones than all else: those that hold nothing are not. */
function held(on: Object3D, o: Object3D): void {
	const bone = (o as Bone).isBone;
	if (bone) o.visible = bears(o);
	if (bone && !o.visible) return;
	for (let up: Object3D | null = on; up && (up as Bone).isBone && !up.visible; up = up.parent) up.visible = true;
}

/** Has three do less for the same. Call it before anything is made. */
export function quicken(): void {
	const { add, attach } = Object3D.prototype;
	Object3D.prototype.add = function (...all) {
		for (const o of all) {
			add.call(this, o);
			if (o?.parent === this) held(this, o);
		}
		return this;
	};
	Object3D.prototype.attach = function (o) {
		attach.call(this, o);
		held(this, o);
		return this;
	};
	const { update } = Skeleton.prototype;
	let was = new Float32Array(0);
	Skeleton.prototype.update = function () {
		if (still && known.get(this) === run) return;
		known.set(this, run);
		const { boneMatrices: now, boneTexture } = this;
		if (!boneTexture || !now) return update.call(this);
		if (was.length < now.length) was = new Float32Array(now.length);
		was.set(now);
		const { version } = boneTexture;
		update.call(this);
		// Sent to the graphics card only when it is not what is there.
		for (let i = 0; i < now.length; i++) if (now[i] !== was[i]) return;
		boneTexture.version = version;
	};
}
