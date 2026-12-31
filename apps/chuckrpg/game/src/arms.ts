import { Matrix4, Object3D, Quaternion, Vector3 } from 'three';

export type Triple = [number, number, number];

/** A right hand in the camera's space (metres, -Z ahead). The left uses the same numbers with x flipped. */
export interface Pose {
	/** The wrist. */
	at: Triple;
	/** The way the knuckles point. */
	point: Triple;
	/** The way the palm faces. */
	palm: Triple;
	/** 0 is an open hand, 1 a fist. */
	curl: number;
}

const FINGERS = ['index', 'middle', 'ring', 'pinky'] as const;
/** How each finger runs ahead of or behind a half-closed hand: the little finger closes first. */
const CASCADE = [1.5, 1.1, 0.85, 0.7];
/** How far each joint of a fist bends, knuckle first. */
const BEND = [1.2, 1.5, 0.9];
const THUMB_BEND = [0.25, 0.55, 0.7];

/** How far a wrist may leave the line of its forearm, in radians. */
export interface Wrist {
	/** Toward the palm. */
	flex: number;
	/** Toward the back of the hand. */
	extend: number;
	/** Toward the thumb. */
	radial: number;
	/** Toward the little finger. */
	ulnar: number;
}
const degrees = (flex: number, extend: number, radial: number, ulnar: number): Wrist => {
	const [f, e, r, u] = [flex, extend, radial, ulnar].map((d) => (d * Math.PI) / 180);
	return { flex: f, extend: e, radial: r, ulnar: u };
};
/** A fist round a handle is stiffer than an open hand. */
export const GRIPPING = degrees(15, 20, 10, 15);
export const OPEN = degrees(50, 60, 20, 30);
/** A cut throws the wrist as far as a fist can go. */
export const STRIKING = degrees(45, 50, 25, 40);
/** How much of a roll the upper arm takes, and how much the forearm's bones have taken by the last of them. The wrist has the rest. */
const SHOULDERED = 0.15;
const ROLLED = 0.9;
/** How far a forearm rolls either way. */
const ROLL = (95 * Math.PI) / 180;

/** The turn that points -Z along `ahead` with +Y as near `up` as it can be. */
export function facing(ahead: Vector3, up: Vector3): Quaternion {
	const z = ahead.clone().normalize().negate();
	const x = up.clone().cross(z).normalize();
	return new Quaternion().setFromRotationMatrix(new Matrix4().makeBasis(x, z.clone().cross(x), z));
}

const position = (o: Object3D) => o.getWorldPosition(new Vector3());
const turn = (o: Object3D) => o.getWorldQuaternion(new Quaternion());

interface Knuckle {
	bone: Object3D;
	rest: Quaternion;
	axis: Vector3;
	/** The joint's turn in a closed hand. */
	closed: Quaternion;
	cascade: number;
}

/** A hand closed on a handle: where that runs, in the space of a hand at its wrist, and how each joint is turned. */
export interface Grasp {
	at: Vector3;
	axis: Vector3;
	joints: Quaternion[];
}

/** How far the skin of `character.glb` stands off a finger's bones toward what they close on, knuckle first, off a thumb's tip, and off the palm's, in metres. */
const FINGER = [0.0105, 0.0085, 0.0065];
const THUMB = 0.008;
const PALM = 0.016;
/** A finger's width: how far apart they lie closed round a handle. */
const PITCH = 0.0145;
/** The length of a finger past its last joint. */
const TIP = 0.022;
/** The furthest each finger joint closes on a handle, knuckle first. */
const MOST = [1.7, 1.9, 1.3];

/** The least distance from the segment `a`-`b` to the endless line through `p` along `d`. */
export function clearance(a: Vector3, b: Vector3, p: Vector3, d: Vector3): number {
	const flat = (v: Vector3) => v.clone().sub(p).addScaledVector(d, -v.clone().sub(p).dot(d));
	const [from, to] = [flat(a), flat(b)];
	const along = to.clone().sub(from);
	const t = along.lengthSq() ? Math.min(1, Math.max(0, -from.dot(along) / along.lengthSq())) : 0;
	return from.addScaledVector(along, t).length();
}

/** One arm of the character's skeleton, posed from where its hand should be. */
export class Arm {
	private readonly upper: Object3D;
	private readonly lower: Object3D;
	readonly hand: Object3D;
	/** A thing held: +Y out past the thumb, -Z along the knuckles. */
	readonly grip = new Object3D();
	private readonly lengths: [number, number];
	private readonly upperFix: Quaternion;
	private readonly lowerFix: Quaternion;
	private readonly handFix: Quaternion;
	private readonly knuckles: Knuckle[] = [];
	private readonly fingers: Knuckle[][];
	private readonly thumb: Knuckle[];
	private readonly mirror: number;
	/** The forearm's own bones between elbow and wrist, and how much of its roll each takes. */
	private readonly twists: { bone: Object3D; rest: Quaternion; axis: Vector3; share: number }[] = [];
	/** The way the palm faces at rest, in the forearm's frame. */
	private readonly restPalm: Vector3;
	/** What the last pose asked of the wrist before its limits, in degrees. */
	strain = { flex: 0, side: 0, roll: 0 };

	constructor(
		rig: Object3D,
		side: 'l' | 'r',
		public limits: Wrist = OPEN,
	) {
		rig.updateWorldMatrix(true, true);
		const bone = (name: string) => {
			const b = rig.getObjectByName(`${name}_${side}`);
			if (!b) throw new Error(`the rig has no ${name}_${side}`);
			return b;
		};
		this.mirror = side === 'r' ? 1 : -1;
		this.upper = bone('upperarm');
		this.lower = bone('lowerarm');
		this.hand = bone('hand');
		const [shoulder, elbow, wrist] = [this.upper, this.lower, this.hand].map(position);
		this.lengths = [shoulder.distanceTo(elbow), elbow.distanceTo(wrist)];

		const along = (a: string, b: string) => position(bone(b)).sub(position(bone(a))).normalize();
		// A relaxed finger is already bent a little, which says which way it closes.
		const closes = along('middle_01', 'middle_02').cross(along('middle_02', 'middle_03')).normalize();
		const knuckles = along('hand', 'middle_01');
		const palm = closes.clone().cross(knuckles).normalize();

		const upper = elbow.clone().sub(shoulder).normalize();
		const fore = wrist.clone().sub(elbow).normalize();
		const hinge = upper.clone().cross(fore).normalize();
		const fix = (b: Object3D, ahead: Vector3, up: Vector3) => facing(ahead, up).invert().multiply(turn(b));
		this.upperFix = fix(this.upper, upper, hinge);
		this.lowerFix = fix(this.lower, fore, hinge);
		this.handFix = fix(this.hand, knuckles, palm);
		this.restPalm = palm.clone().applyQuaternion(facing(fore, hinge).invert());
		for (const n of [1, 2]) {
			const b = rig.getObjectByName(`lowerarm_twist_0${n}_${side}`);
			if (!b) continue;
			const share = position(b).sub(elbow).dot(fore) / this.lengths[1];
			this.twists.push({ bone: b, rest: b.quaternion.clone(), axis: fore.clone().applyQuaternion(turn(b).invert()), share });
		}
		const last = Math.max(...this.twists.map((t) => t.share));
		for (const t of this.twists) t.share *= (ROLLED - SHOULDERED) / last;

		const joint = (name: string, axis: Vector3, bend: number, cascade = 1) => {
			const b = bone(name);
			const own = axis.clone().applyQuaternion(turn(b).invert()).normalize();
			const rest = b.quaternion.clone();
			const k = { bone: b, rest, axis: own, closed: rest.clone().multiply(new Quaternion().setFromAxisAngle(own, bend)), cascade };
			this.knuckles.push(k);
			return k;
		};
		this.fingers = FINGERS.map((f, n) => BEND.map((bend, i) => joint(`${f}_0${i + 1}`, closes, bend, CASCADE[n])));
		const thumb = along('thumb_01', 'thumb_02').cross(along('thumb_02', 'thumb_03')).normalize();
		this.thumb = THUMB_BEND.map((bend, i) => joint(`thumb_0${i + 1}`, thumb, bend));

		const scale = this.hand.getWorldScale(new Vector3()).x;
		const middle = position(bone('middle_01')).lerp(position(bone('ring_01')), 0.5);
		const at = middle.lerp(wrist, 0.12).addScaledVector(palm, 0.03);
		const across = along('pinky_01', 'index_01');
		this.hand.add(this.grip);
		this.grip.position.copy(this.hand.worldToLocal(at));
		this.grip.quaternion.copy(turn(this.hand).invert().multiply(facing(knuckles, across)));
		this.grip.scale.setScalar(1 / scale);
	}

	/** The ends of each bone of a finger, its tip last. */
	private static points(finger: Knuckle[]): Vector3[] {
		finger[0].bone.updateWorldMatrix(false, true);
		const p = finger.map((k) => position(k.bone));
		const last = p[2].clone().sub(p[1]).normalize();
		// The last bone's own direction: the one before it, carried through the last joint's turn from rest.
		last.applyQuaternion(turn(finger[2].bone.parent!).multiply(finger[2].bone.quaternion).multiply(finger[2].rest.clone().invert()).multiply(turn(finger[2].bone.parent!).invert()));
		return [...p, p[2].clone().addScaledVector(last, TIP)];
	}

	/** How each finger bone is turned in a closed hand, by name. */
	get fist(): Map<string, Quaternion> {
		return new Map(this.knuckles.map((k) => [k.bone.name, k.closed]));
	}

	/**
	 * Puts a handle of this radius across the palm and closes the hand on it: each joint turns until its bone
	 * touches. `slant` leans the handle's +Y toward the knuckles. Call it before the arm is posed.
	 */
	hold(item: Object3D, radius: number, slant: number): void {
		const { at, joints } = this.grasp(radius, slant);
		const own = turn(this.hand).multiply(this.handFix.clone().invert());
		this.grip.position.copy(this.hand.worldToLocal(at.applyQuaternion(own).add(position(this.hand))));
		this.grip.rotateX(-slant);
		this.grip.add(item);
		this.knuckles.forEach((k, i) => k.closed.copy(joints[i]));
		this.hand.updateWorldMatrix(false, true);
	}

	/** How the hand would close on such a handle, without its doing so. */
	grasp(radius: number, slant: number): Grasp {
		const toHand = (v: Vector3) => v.applyQuaternion(turn(this.grip));
		const ahead = toHand(new Vector3(0, 0, -1));
		const across = toHand(new Vector3(0, 1, 0));
		const palm = toHand(new Vector3(-this.mirror, 0, 0));
		const base = (f: number) => position(this.fingers[f][0].bone);
		const middle = base(1).lerp(base(2), 0.5).addScaledVector(ahead, -0.011).addScaledVector(palm, PALM + radius);
		const axis = across.clone().multiplyScalar(Math.cos(slant)).addScaledVector(ahead, Math.sin(slant)).normalize();

		const spin = new Quaternion();
		const bend = (k: Knuckle, angle: number, from = k.rest) => k.bone.quaternion.copy(from).multiply(spin.setFromAxisAngle(k.axis, angle));
		const along = (p: Vector3) => p.clone().sub(middle).dot(axis);
		const centre = (along(base(1)) + along(base(2))) / 2 + 0.003;
		// Open fingers fan out, each with its own hinge; closed ones all hinge along the handle.
		const gathered = (k: Knuckle, lean: number) => {
			k.bone.quaternion.copy(k.rest);
			k.bone.updateWorldMatrix(true, false);
			const own = turn(k.bone);
			const hinge = k.axis.clone().applyQuaternion(own);
			const line = axis.clone().multiplyScalar(Math.sign(hinge.dot(axis)));
			const way = position(k.bone.children[0]).sub(position(k.bone));
			const side = way.cross(axis).normalize();
			const align = new Quaternion().setFromUnitVectors(hinge, line).premultiply(new Quaternion().setFromAxisAngle(side, lean));
			return turn(k.bone.parent!).invert().multiply(align).multiply(own);
		};
		const close = (finger: Knuckle[], i: number, from: Quaternion) => {
			for (let angle = -0.2; angle < MOST[i]; angle += 0.02) {
				bend(finger[i], angle, from);
				const p = Arm.points(finger);
				// A bone starts where the last one touched, so only its far part says whether it has closed.
				if (clearance(p[i].lerp(p[i + 1], 0.45), p[i + 1], middle, axis) < radius + FINGER[i]) break;
			}
		};
		this.fingers.forEach((finger, n) => {
			// The first bone leans until the finger lies against its neighbours; the next runs straight round.
			const place = centre + (1.5 - n) * PITCH;
			let [low, high] = [-0.9, 0.9];
			for (let i = 0; i < 12; i++) {
				const lean = (low + high) / 2;
				close(finger, 0, gathered(finger[0], lean));
				if (along(Arm.points(finger)[1]) < place) low = lean;
				else high = lean;
			}
			close(finger, 1, gathered(finger[1], 0));
			close(finger, 2, finger[2].rest);
		});

		// The thumb comes over the other side, beside the first finger, and has to swing as well as bend.
		const rest = turn(this.thumb[0].bone).invert();
		const swing = ahead.clone().applyQuaternion(rest);
		const spread = across.clone().applyQuaternion(rest);
		// It lies on the last bones of the first two fingers.
		const [first, next] = [0, 1].map((f) => Arm.points(this.fingers[f])).map((p) => p[2].lerp(p[3], 0.3));
		const under = first.lerp(next, 0.35);
		const off = under.clone().sub(middle);
		off.addScaledVector(axis, -off.dot(axis));
		const target = under.add(off.setLength(FINGER[2] + THUMB));
		const second = new Quaternion();
		const cost = (v: number[]): number => {
			const [a, b, c] = this.thumb;
			a.bone.quaternion.copy(a.rest).multiply(spin.setFromAxisAngle(swing, v[0])).multiply(second.setFromAxisAngle(spread, v[1]));
			bend(b, v[2]);
			bend(c, v[3]);
			const p = Arm.points(this.thumb);
			let sum = p[3].distanceToSquared(target) * 1e4;
			for (let i = 0; i < 3; i++) sum += Math.max(0, radius + THUMB - clearance(p[i], p[i + 1], middle, axis)) ** 2 * 4e4;
			return sum + (v[0] ** 2 + v[1] ** 2 + v[2] ** 2 + v[3] ** 2) * 0.05;
		};
		const within = [1.1, 1.1, 1, 1.3];
		const best = [0, 0, 0.2, 0.2];
		let least = cost(best);
		for (let size = 0.3; size > 0.01; size *= 0.7)
			for (let round = 0; round < 4; round++)
				for (let i = 0; i < 4; i++)
					for (const way of [size, -size]) {
						const tried = best.slice();
						tried[i] = Math.min(within[i], Math.max(i < 2 ? -within[i] : -0.2, tried[i] + way));
						const c = cost(tried);
						if (c < least) [least, best[i]] = [c, tried[i]];
					}
		cost(best);
		const joints = this.knuckles.map((k) => k.bone.quaternion.clone());
		for (const k of this.knuckles) k.bone.quaternion.copy(k.rest);
		this.hand.updateWorldMatrix(false, true);
		const back = turn(this.hand).multiply(this.handFix.clone().invert()).invert();
		return { at: middle.sub(position(this.hand)).applyQuaternion(back), axis: axis.applyQuaternion(back), joints };
	}

	/** Where the arm hangs from, and how far from there its wrist can be. */
	get shoulder(): Vector3 {
		return position(this.upper);
	}

	get reach(): number {
		return this.lengths[0] + this.lengths[1];
	}

	/** The wrist and hand turn a pose asks for, on this side. */
	aim(p: Pose): { at: Vector3; turn: Quaternion; curl: number } {
		const flip = (v: Triple) => new Vector3(v[0] * this.mirror, v[1], v[2]);
		return { at: flip(p.at), turn: facing(flip(p.point), flip(p.palm)), curl: p.curl };
	}

	/** Where the wrist of a hand turned so has to be for what it holds to be `at`. */
	wristFor(at: Vector3, hand: Quaternion): Vector3 {
		const off = this.grip.position.clone().divideScalar(this.grip.scale.x).applyQuaternion(hand.clone().multiply(this.handFix));
		return at.clone().sub(off);
	}

	private set(bone: Object3D, world: Quaternion): void {
		bone.quaternion.copy(turn(bone.parent!).invert().multiply(world));
		bone.updateWorldMatrix(false, false);
	}

	/** `fit` is how far the hand closes as `round` has it rather than as its own fist. */
	apply(at: Vector3, hand: Quaternion, curl: number, round?: Grasp, fit = 0): void {
		const [a, b] = this.lengths;
		const shoulder = position(this.upper);
		const reach = at.clone().sub(shoulder);
		const far = Math.min(reach.length(), (a + b) * 0.995);
		reach.normalize();
		const knuckles = new Vector3(0, 0, -1).applyQuaternion(hand);
		const palm = new Vector3(0, 1, 0).applyQuaternion(hand);
		// The elbow hangs down and out, drawn toward the place straight behind the hand so the wrist bends less.
		const out = at.clone().addScaledVector(knuckles, -b).sub(shoulder).normalize();
		out.add(new Vector3(0.42 * this.mirror, -0.78, 0.15));
		out.addScaledVector(reach, -out.dot(reach)).normalize();
		const along = (a * a - b * b + far * far) / (2 * far);
		const aside = Math.sqrt(Math.max(0, a * a - along * along));
		const upper = reach.clone().multiplyScalar(along).addScaledVector(out, aside).normalize();
		const elbow = shoulder.clone().addScaledVector(upper, a);
		const fore = shoulder.addScaledVector(reach, far).sub(elbow).normalize();
		const hinge = upper.clone().cross(fore).normalize();
		const base = facing(fore, hinge);

		// The palm's roll about the forearm, shared along it as the two forearm bones do.
		const flat = (v: Vector3) => v.addScaledVector(fore, -v.dot(fore)).normalize();
		const from = flat(this.restPalm.clone().applyQuaternion(base));
		// A hand bent hard back points its palm along the arm, so the roll is read from its side as well.
		const thumb = new Vector3(1, 0, 0).applyQuaternion(hand);
		const to = flat(palm.clone().add(thumb.cross(fore)));
		const asked = Math.atan2(from.clone().cross(to).dot(fore), from.dot(to));
		const roll = Math.min(ROLL, Math.max(-ROLL, asked));
		const turned = new Quaternion();
		const rolled = (about: Vector3, way: Quaternion) => way.premultiply(turned.setFromAxisAngle(about, roll * SHOULDERED));
		this.set(this.upper, rolled(upper, facing(upper, hinge)).multiply(this.upperFix));
		this.set(this.lower, rolled(fore, base.clone()).multiply(this.lowerFix));
		for (const t of this.twists) t.bone.quaternion.copy(t.rest).multiply(turned.setFromAxisAngle(t.axis, roll * t.share));

		const straight = facing(fore, from.applyAxisAngle(fore, roll));
		const ahead = knuckles.applyQuaternion(straight.clone().invert());
		const flex = Math.atan2(ahead.y, Math.hypot(ahead.x, ahead.z));
		const side = Math.atan2(ahead.x, -ahead.z) * this.mirror;
		const deg = (r: number) => Math.round((r * 180) / Math.PI);
		this.strain = { flex: deg(flex), side: deg(side), roll: deg(asked) };
		const f = Math.min(this.limits.flex, Math.max(-this.limits.extend, flex));
		const s = Math.min(this.limits.radial, Math.max(-this.limits.ulnar, side)) * this.mirror;
		const bend = facing(new Vector3(Math.sin(s) * Math.cos(f), Math.sin(f), -Math.cos(s) * Math.cos(f)), new Vector3(0, 1, 0));
		this.set(this.hand, straight.multiply(bend).multiply(this.handFix));

		const closed = new Quaternion();
		this.knuckles.forEach((k, i) => {
			closed.copy(k.closed);
			if (round) closed.slerp(round.joints[i], fit);
			k.bone.quaternion.copy(k.rest).slerp(closed, curl ** k.cascade);
		});
	}
}
