import { type Object3D, Quaternion, Vector3 } from 'three';

const Q = new Quaternion();
const NONE = new Quaternion();
const smooth = (t: number) => t * t * (3 - 2 * t);

interface Joint {
	bone: Object3D;
	/** What the mixer last gave it, what was last shown before anything was added, and how far the one was from the other as the clip changed. */
	raw: { p: Vector3; q: Quaternion };
	shown: { p: Vector3; q: Quaternion };
	apart: { p: Vector3; q: Quaternion };
}
const pose = () => ({ p: new Vector3(), q: new Quaternion() });

/** Goes from clip to clip by closing the gap to what was last shown, as the mixer's own fades jump when one is cut short. */
export class Blend {
	private readonly joints: Joint[] = [];
	private t = 0;
	private long = 0;
	private fresh = false;

	constructor(root: Object3D) {
		root.traverse((bone) => {
			if (bone !== root && !('isMesh' in bone)) this.joints.push({ bone, raw: pose(), shown: pose(), apart: pose() });
		});
	}

	/** To be called once the old clip is stopped. */
	cut(long: number): void {
		[this.t, this.long, this.fresh] = [0, long, true];
		this.keeps();
	}

	/** Takes off what was added: the mixer leaves alone what a still clip does not change. */
	clears(): void {
		for (const { bone, raw } of this.joints) {
			bone.position.copy(raw.p);
			bone.quaternion.copy(raw.q);
		}
	}

	private keeps(): void {
		for (const { bone, raw } of this.joints) {
			raw.p.copy(bone.position);
			raw.q.copy(bone.quaternion);
		}
	}

	/** To be called once the mixer has posed it. */
	eases(dt: number): void {
		this.keeps();
		this.t += dt;
		const k = this.t < this.long ? 1 - smooth(this.t / this.long) : 0;
		for (const { bone, raw, shown, apart } of this.joints) {
			if (this.fresh) {
				apart.p.copy(shown.p).sub(raw.p);
				apart.q.copy(shown.q).multiply(Q.copy(raw.q).invert());
			}
			if (k) {
				bone.position.addScaledVector(apart.p, k);
				bone.quaternion.premultiply(Q.slerpQuaternions(NONE, apart.q, k));
			}
			shown.p.copy(bone.position);
			shown.q.copy(bone.quaternion);
		}
		this.fresh = false;
	}
}
