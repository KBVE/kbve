import { Matrix4, Quaternion, Vector3, type Object3D } from 'three';
import { short } from './sever';
import { Loose, type Stick } from './verlet';
import type { Footing } from './walker';

interface Joint {
	bone: string;
	r: number;
	/** Goes this much past the bone, from the one before it. */
	past?: string;
}

const HIPS = ['thigh_l', 'thigh_r'];
const SHOULDERS = ['upperarm_l', 'upperarm_r'];
const TRUNK = [...HIPS, ...SHOULDERS];
/** Each limb from the trunk out: the bones that turn, and where the last one ends. */
const LIMBS = ['l', 'r'].flatMap((s) => [
	[`upperarm_${s}`, `lowerarm_${s}`, `hand_${s}`],
	[`thigh_${s}`, `calf_${s}`, `foot_${s}`],
]);
const JOINTS: Joint[] = [...HIPS.map((bone) => ({ bone, r: 0.1 })), ...SHOULDERS.map((bone) => ({ bone, r: 0.07 })), { bone: 'head', r: 0.1, past: 'neck_01' }, ...LIMBS.flatMap(([, mid, end]) => [{ bone: mid, r: 0.05 }, { bone: end, r: 0.04 }])];

/** The limb each joint goes with when it is cut off: a stump keeps the joint it hangs from. */
const GOES: Record<string, string> = { head: 'head' };
for (const s of ['l', 'r']) Object.assign(GOES, { [`lowerarm_${s}`]: `upperarm_${s}`, [`hand_${s}`]: `forearm_${s}`, [`calf_${s}`]: `thigh_${s}`, [`foot_${s}`]: `shin_${s}` });

/** Turns a bone by `turn`, given in the room's axes. */
export function bend(bone: Object3D, turn: Quaternion): void {
	const parent = bone.parent!.getWorldQuaternion(new Quaternion());
	bone.quaternion.premultiply(turn.clone().multiply(parent).premultiply(parent.clone().invert()));
}

/** A body nobody holds up any more. It takes the pose it has, and falls from there. */
export class Ragdoll {
	private readonly loose: Loose;
	private readonly held: { bone: Object3D; own: Quaternion }[];
	private readonly frame: Quaternion;
	private readonly root: { turn: Quaternion; off: Vector3 };
	private readonly bones: Map<string, Object3D>;
	private gone = 0;

	/** `way` is how fast it was knocked, in metres a second. */
	constructor(
		private readonly figure: Object3D,
		way: Vector3,
		level: Footing,
		gone = 0,
	) {
		figure.updateWorldMatrix(true, true);
		this.bones = new Map([...JOINTS.map((j) => j.bone), 'neck_01'].map((name) => [name, figure.getObjectByName(name)!]));
		const place = (name: string) => this.bones.get(name)!.getWorldPosition(new Vector3());
		const points = JOINTS.map(({ bone, r, past }) => ({ at: past ? place(bone).multiplyScalar(2).sub(place(past)) : place(bone), r }));
		const n = (name: string) => JOINTS.findIndex((j) => j.bone === name);
		const sticks: Stick[] = TRUNK.flatMap((a, i) => TRUNK.slice(i + 1).map((b) => ({ a: n(a), b: n(b) })));
		for (const s of SHOULDERS) sticks.push({ a: n('head'), b: n(s) });
		// Necks, knees and elbows fold only so far.
		for (const h of HIPS) sticks.push({ a: n('head'), b: n(h), least: 0.8 });
		for (const [top, mid, end] of LIMBS) sticks.push({ a: n(top), b: n(mid) }, { a: n(mid), b: n(end) }, { a: n(top), b: n(end), least: 0.45 });
		sticks.push({ a: n('calf_l'), b: n('calf_r'), least: 0.6 });
		const low = points.reduce((m, p) => Math.min(m, p.at.y), Infinity);
		// What stands on the floor stays behind, so the body goes over rather than sliding away.
		const throws = points.map((p) => way.clone().multiplyScalar(Math.min(1, (p.at.y - low) / 1.2)).add(new Vector3((Math.random() - 0.5) * 0.3, 0, (Math.random() - 0.5) * 0.3)));
		this.loose = new Loose(points, sticks, throws, level);
		this.lose(gone);
		this.held = [...LIMBS.flatMap(([a, b]) => [a, b]), 'neck_01'].map((name) => ({ bone: this.bones.get(name)!, own: this.bones.get(name)!.quaternion.clone() }));
		this.frame = this.trunk();
		this.root = { turn: figure.quaternion.clone(), off: figure.position.clone().sub(this.middle()) };
	}

	private at(bone: string): Vector3 {
		return this.loose.points[JOINTS.findIndex((j) => j.bone === bone)].at;
	}

	/** Between the hips. */
	middle(): Vector3 {
		return this.at(HIPS[0]).clone().add(this.at(HIPS[1])).multiplyScalar(0.5);
	}

	private trunk(): Quaternion {
		const up = this.at(SHOULDERS[0]).clone().add(this.at(SHOULDERS[1])).multiplyScalar(0.5).sub(this.middle()).normalize();
		const side = this.at(SHOULDERS[0]).clone().sub(this.at(SHOULDERS[1])).add(this.at(HIPS[0])).sub(this.at(HIPS[1]));
		side.addScaledVector(up, -side.dot(up)).normalize();
		return new Quaternion().setFromRotationMatrix(new Matrix4().makeBasis(side, up, side.clone().cross(up)));
	}

	private has(bone: string): boolean {
		return !short(this.gone, GOES[bone] ?? '');
	}

	/** Nothing that is gone holds the body up or is dragged by it. */
	lose(gone: number): void {
		this.gone = gone;
		this.loose.part((i) => !this.has(JOINTS[i].bone));
	}

	/** Falls again if what held it up may be gone. */
	wake(): void {
		this.loose.wake();
	}

	get still(): boolean {
		return this.loose.still;
	}

	/** Knocks it about where it lies, hardest by `at`. */
	push(way: Vector3, at: Vector3): void {
		this.loose.points.forEach((p, i) => this.loose.push(way.clone().multiplyScalar(Math.max(0.15, 1 - p.at.distanceTo(at) / 0.8)), i));
	}

	update(dt: number): void {
		if (this.loose.still) return;
		this.loose.update(dt);
		const { figure } = this;
		const turn = this.trunk().multiply(this.frame.clone().invert());
		figure.quaternion.copy(turn).multiply(this.root.turn);
		figure.position.copy(this.root.off).applyQuaternion(turn).add(this.middle());
		for (const { bone, own } of this.held) bone.quaternion.copy(own);
		figure.updateWorldMatrix(true, true);
		const [from, to] = [new Vector3(), new Vector3()];
		const aim = (name: string, end: string, target: Vector3) => {
			const bone = this.bones.get(name)!;
			bone.getWorldPosition(from);
			this.bones.get(end)!.getWorldPosition(to).sub(from).normalize();
			bend(bone, new Quaternion().setFromUnitVectors(to.clone(), target.clone().sub(from).normalize()));
		};
		if (this.has('head')) aim('neck_01', 'head', this.at('head'));
		for (const [a, b, c] of LIMBS) {
			if (this.has(b)) aim(a, b, this.at(b));
			if (this.has(c)) aim(b, c, this.at(c));
		}
	}
}
