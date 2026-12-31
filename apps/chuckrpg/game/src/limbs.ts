import { Line3, Ray, Vector3, type Object3D } from 'three';
import { GIRTH, REACH, type Blade } from './foe';

export interface Plan {
	name: string;
	/** The bones it lies between; the first is the joint it bends at, and would come off at. */
	from: string;
	to: string;
	/** How much further than `to` it goes, as a share of the way there. */
	past?: number;
	/** In metres. */
	r: number;
	health: number;
}

const sided = (p: Plan): Plan[] => ['l', 'r'].map((s) => ({ ...p, name: `${p.name}_${s}`, from: `${p.from}_${s}`, to: `${p.to}_${s}` }));

/** Radii measured from the skin about each bone. */
const PLANS: Plan[] = [
	{ name: 'head', from: 'neck_01', to: 'head', past: 1, r: 0.1, health: 3 },
	{ name: 'chest', from: 'spine_03', to: 'neck_01', r: 0.14, health: 5 },
	{ name: 'hips', from: 'pelvis', to: 'spine_03', r: 0.13, health: 5 },
	...sided({ name: 'upperarm', from: 'upperarm', to: 'lowerarm', r: 0.055, health: 3 }),
	...sided({ name: 'forearm', from: 'lowerarm', to: 'hand', r: 0.042, health: 2 }),
	...sided({ name: 'hand', from: 'hand', to: 'middle_03', r: 0.035, health: 1 }),
	...sided({ name: 'thigh', from: 'thigh', to: 'calf', r: 0.085, health: 4 }),
	...sided({ name: 'shin', from: 'calf', to: 'foot', r: 0.055, health: 3 }),
	...sided({ name: 'foot', from: 'foot', to: 'ball', r: 0.045, health: 2 }),
];
/** Their names in that order, as the zone counts them, and the health of each when whole. */
export const NAMES: readonly string[] = PLANS.map((p) => p.name);
export const WHOLE: readonly number[] = PLANS.map((p) => p.health);

/** One part of a body, as a blade meets it: a capsule that follows the bones. */
export class Limb {
	readonly name: string;
	readonly r: number;
	readonly a = new Vector3();
	readonly b = new Vector3();
	health: number;
	/** How much of its length is left. */
	left = 1;

	constructor(
		private readonly plan: Plan,
		readonly bone: Object3D,
		private readonly end: Object3D,
	) {
		this.name = plan.name;
		this.r = plan.r;
		this.health = plan.health;
	}

	/** Its health when whole. */
	get most(): number {
		return this.plan.health;
	}

	/** 0 whole, 1 past use. */
	get hurt(): number {
		return 1 - this.health / this.plan.health;
	}

	/** Puts the capsule where the bones are. */
	follow(): this {
		this.bone.getWorldPosition(this.a);
		this.end.getWorldPosition(this.b);
		this.b.lerpVectors(this.a, this.b, (1 + (this.plan.past ?? 0)) * this.left);
		return this;
	}

	/** How far along its whole length the point beside it nearest `at` is, 0 to 1. */
	along(at: Vector3): number {
		this.follow();
		const way = this.b.clone().sub(this.a);
		return Math.min(1, Math.max(0, at.clone().sub(this.a).dot(way) / (way.lengthSq() || 1))) * this.left;
	}
}

export function limbs(figure: Object3D): Limb[] {
	return PLANS.flatMap((p) => {
		const [bone, end] = [p.from, p.to].map((name) => figure.getObjectByName(name));
		return bone && end ? [new Limb(p, bone, end)] : [];
	});
}

export interface Crossing {
	limb: Limb;
	/** On the side the eye sees. */
	at: Vector3;
	/** How far the eye's line passes from the skin; under 0 goes through it. */
	gap: number;
}

/** Whether nothing of the level hides a point from the eye. */
export type Sees = (at: Vector3) => boolean;
const all: Sees = () => true;

const ray = new Ray();
const on = new Vector3();
const near = new Vector3();

function sight(eye: Vector3, through: Vector3, limb: Limb): Crossing | null {
	ray.origin.copy(eye);
	ray.direction.copy(through).sub(eye).normalize();
	// Rounding can take a line through the middle below zero.
	const gap = Math.sqrt(Math.max(0, ray.distanceSqToSegment(limb.a, limb.b, on, near))) - limb.r;
	const far = on.distanceTo(eye);
	// What is thicker than a body is reached at its skin.
	if (Math.max(far, near.distanceTo(eye)) > REACH + Math.max(GIRTH, limb.r)) return null;
	// The line comes nearest to what is behind the eye at the eye itself.
	if (gap > 0 && far < 1e-6) return null;
	return { limb, gap, at: eye.clone().addScaledVector(ray.direction, Math.max(0, far - limb.r)) };
}

/** Less than a hand is wide at full reach, so nothing slips between two of them. */
const APART = 0.03;
const ALONG = 24;

/**
 * Where on the blade, 0 at its base, the cut is made: what will pass nearest the middle of the view as it goes
 * `across`. A blade is as long as a body is tall, so if all of it cut, every swing would cut everything.
 */
export function bite(eye: Vector3, look: Vector3, blade: Blade, across: Vector3): number {
	const flat = (v: Vector3) => v.addScaledVector(look, -v.dot(look));
	const way = flat(across.clone()).normalize();
	const off = new Vector3();
	let [best, least] = [1, Infinity];
	for (let k = ALONG / 4; k <= ALONG; k++) {
		off.lerpVectors(blade.base, blade.tip, k / ALONG).sub(eye).normalize();
		const miss = flat(off).addScaledVector(way, -off.dot(way)).length();
		if (miss < least) [best, least] = [k / ALONG, miss];
	}
	return best;
}

/**
 * How near the point `k` along a blade going from `a` to `b` is seen to pass to each limb in reach: where it first
 * goes through, or else its nearest. Judged from the eye for the reason contact() is.
 */
export function passes(eye: Vector3, a: Blade, b: Blade, k: number, body: Limb[], sees: Sees = all): Crossing[] {
	const [from, to, p] = [a, b].map((x) => x.base.clone().lerp(x.tip, k)).concat(new Vector3());
	const steps = Math.max(1, Math.ceil(from.distanceTo(to) / APART));
	return body.flatMap((limb) => {
		let best: Crossing | null = null;
		for (let i = 0; i <= steps && !(best && best.gap < 0); i++) {
			const c = sight(eye, p.lerpVectors(from, to, i / steps), limb);
			if (c && (!best || c.gap < best.gap) && sees(c.at)) best = c;
		}
		return best ? [best] : [];
	});
}

/** The limb someone looking along `way` is looking at. */
export function aimed(eye: Vector3, way: Vector3, body: Limb[]): Limb | null {
	const p = eye.clone().add(way);
	const seen = body.map((limb) => sight(eye, p, limb)).filter((c) => c !== null);
	return seen.length ? seen.reduce((x, y) => (y.gap < x.gap ? y : x)).limb : null;
}

const line = new Line3();
/** The limb a ball of radius `r` first meets going between two points, and of several the one it meets most squarely. */
export function touched(from: Vector3, to: Vector3, r: number, body: Limb[]): Crossing | null {
	for (const l of body) l.follow();
	const p = new Vector3();
	const steps = Math.max(1, Math.ceil(from.distanceTo(to) / APART));
	for (let i = 0; i <= steps; i++) {
		p.lerpVectors(from, to, i / steps);
		let best: Crossing | null = null;
		for (const limb of body) {
			line.set(limb.a, limb.b).closestPointToPoint(p, true, on);
			const gap = on.distanceTo(p) - limb.r - r;
			if (gap < (best?.gap ?? 0)) best = { limb, gap, at: on.clone().lerp(p, limb.r / (limb.r + r)) };
		}
		if (best) return best;
	}
	return null;
}

/** The limb something from `base` to `tip`, `r` thick, first meets going from `a` to `b`, and of several the one it meets most squarely. */
export function swept<T extends { a: Vector3; b: Vector3; r: number }>(a: Blade, b: Blade, r: number, body: T[]): { limb: T; at: Vector3 } | null {
	const [edge, part, p, q] = [new Line3(), new Line3(), new Vector3(), new Vector3()];
	const steps = Math.max(1, Math.ceil(Math.max(a.tip.distanceTo(b.tip), a.base.distanceTo(b.base)) / APART));
	for (let i = 1; i <= steps; i++) {
		edge.start.lerpVectors(a.base, b.base, i / steps);
		edge.end.lerpVectors(a.tip, b.tip, i / steps);
		let best: { limb: T; at: Vector3 } | null = null;
		let least = 0;
		for (const limb of body) {
			const gap = Math.sqrt(edge.distanceSqToLine3(part.set(limb.a, limb.b), p, q)) - limb.r - r;
			if (gap < least) [best, least] = [{ limb, at: q.clone().lerp(p, Math.min(1, limb.r / Math.max(1e-6, p.distanceTo(q)))) }, gap];
		}
		if (best) return best;
	}
	return null;
}

/** One swing. It can land once, and cut each limb once. */
export class Slash {
	private readonly cut = new Set<Limb>();
	private aim: Limb | null = null;
	private k = 1;
	/** The nearest it has been to a limb without going through any. */
	private close: Crossing | null = null;

	constructor(readonly move: object) {}

	get landed(): boolean {
		return this.cut.size > 0;
	}

	/** Whether it has come to anyone, though it may have cut nothing yet. */
	get met(): boolean {
		return this.landed || this.close !== null;
	}

	/** The limbs it newly goes through, and how hard. */
	through(eye: Vector3, look: Vector3, a: Blade, b: Blade, body: Limb[], sees: Sees = all): (Crossing & { harm: number })[] {
		for (const l of body) l.follow();
		if (!this.landed) {
			this.aim = aimed(eye, look, body);
			this.k = bite(eye, look, b, b.tip.clone().sub(a.tip));
		}
		const near = passes(eye, a, b, this.k, body, sees);
		const hit = near.filter((c) => c.gap < 0 && !this.cut.has(c.limb));
		for (const c of near) if (!this.close || c.gap < this.close.gap) this.close = c;
		return this.count(hit);
	}

	/** What one that met a body, and is past it without going through any limb, cuts after all: the limb it came nearest. */
	settle(): (Crossing & { harm: number })[] {
		return this.landed || !this.close ? [] : this.count([this.close]);
	}

	private count(hit: Crossing[]): (Crossing & { harm: number })[] {
		return hit.map((c) => {
			this.cut.add(c.limb);
			return { ...c, harm: c.limb === this.aim ? 1 : 0.5 };
		});
	}
}
