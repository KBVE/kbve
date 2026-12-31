import { Quaternion, Vector3, type Bone, type Object3D } from 'three';

/** How a body lies: each bone's own turn, and where its hips are and how the whole of it is turned. */
export interface Pose {
	hips: Vector3;
	turn: Quaternion;
	bones: Map<string, Quaternion>;
}

/** How long one takes to be hauled up, in seconds. */
export const HAULS = 2.1;
/** How far off the floor it hangs on its way, in metres, and how hard it jerks before it leaves it, in radians. */
const HANGS = 0.16;
const JERKS = 0.09;
/** How late each part comes to life, as a share of all of it, and how long it takes to. */
const LATE = [
	[/neck|head|jaw/, 0.45],
	[/clavicle|arm|hand|thumb|index|middle|ring|pinky/, 0.32],
	[/thigh|calf|foot|ball/, 0.12],
] as const;
const EACH = 0.5;
/** What may touch the floor first. */
const ENDS = ['head', 'hand_l', 'hand_r', 'foot_l', 'foot_r', 'ball_l', 'ball_r'];

const smooth = (t: number) => ((c) => c * c * (3 - 2 * c))(Math.min(1, Math.max(0, t)));
const late = (name: string) => LATE.find(([of]) => of.test(name))?.[1] ?? 0;

const bonesOf = (figure: Object3D): Bone[] => {
	const all: Bone[] = [];
	figure.traverse((o) => (o as Bone).isBone && all.push(o as Bone));
	return all;
};
const hipsOf = (figure: Object3D) => figure.getObjectByName('pelvis') ?? figure;

export function poseOf(figure: Object3D): Pose {
	figure.updateWorldMatrix(true, true);
	return { hips: hipsOf(figure).getWorldPosition(new Vector3()), turn: figure.quaternion.clone(), bones: new Map(bonesOf(figure).map((b) => [b.name, b.quaternion.clone()])) };
}

/** Someone dragged from how a body lay up into how they stand, as if by strings: hips first, and the head last. */
export class Haul {
	private t = 0;
	private readonly bones: { bone: Bone; from: Quaternion; own: Quaternion; late: number }[];
	private readonly hips: Object3D;
	private readonly ends: Object3D[];
	private own: { at: Vector3; turn: Quaternion } | null = null;

	constructor(
		private readonly figure: Object3D,
		private readonly from: Pose,
	) {
		this.bones = bonesOf(figure).flatMap((bone) => {
			const was = from.bones.get(bone.name);
			return was ? [{ bone, from: was, own: bone.quaternion.clone(), late: late(bone.name) }] : [];
		});
		this.hips = hipsOf(figure);
		this.ends = ENDS.flatMap((name) => figure.getObjectByName(name) ?? []);
	}

	get done(): boolean {
		return this.t >= HAULS;
	}

	/** Puts back how it stands, which has to be before it is posed again. */
	rest(): void {
		if (!this.own) return;
		for (const { bone, own } of this.bones) bone.quaternion.copy(own);
		this.figure.position.copy(this.own.at);
		this.figure.quaternion.copy(this.own.turn);
		this.own = null;
	}

	/** Runs once it is posed: has it hang between the two. */
	bend(dt: number): void {
		this.t += dt;
		if (this.done) return;
		const { figure, from, hips } = this;
		const t = this.t / HAULS;
		this.own = { at: figure.position.clone(), turn: figure.quaternion.clone() };
		const floor = figure.position.y;
		figure.updateWorldMatrix(true, true);
		const to = hips.getWorldPosition(new Vector3());
		const jerk = JERKS * Math.max(0, 1 - t / 0.3) * Math.min(1, t * 12);
		const twist = new Quaternion();
		this.bones.forEach((b, i) => {
			b.own.copy(b.bone.quaternion);
			b.bone.quaternion.copy(b.from).slerp(b.own, smooth((t - b.late) / EACH));
			if (jerk > 1e-3) b.bone.quaternion.multiply(twist.setFromAxisAngle(AXIS, Math.sin(this.t * 43 + i * 2.1) * jerk));
		});
		const up = smooth((t - 0.1) / 0.7);
		figure.quaternion.copy(from.turn).slerp(this.own.turn, up);
		figure.updateWorldMatrix(false, true);
		const at = from.hips.clone().lerp(to, up);
		at.y += HANGS * Math.sin(Math.PI * up);
		figure.position.add(at.sub(hips.getWorldPosition(new Vector3())));
		figure.updateWorldMatrix(false, true);
		const low = Math.min(...this.ends.map((b) => b.getWorldPosition(at).y));
		if (low < floor) figure.position.y += floor - low;
	}
}
const AXIS = new Vector3(0.6, 0.2, 0.77).normalize();
