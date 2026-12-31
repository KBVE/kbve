import { Vector3 } from 'three';

const GRAVITY = 9.8;
const STEP = 1 / 120;
const PASSES = 8;
/** How much of its swing a point keeps from one step to the next. */
const KEEPS = 0.993;
/** How far it may be pulled in one frame before it is laid out afresh, in metres. */
const JUMP = 2;

/** Something round a rope cannot pass into: a tapering tube from `a` to `b`, `ra` and `rb` across at its ends. */
export interface Tube {
	a: Vector3;
	b: Vector3;
	ra: number;
	rb: number;
}

/** A rope held at both ends that hangs, swings and lies on the ground between them. */
export class Rope {
	readonly at: Vector3[];
	private readonly old: Vector3[];
	/** How long each piece of it is, in metres. */
	private piece: number;
	/** How long it was made, in metres. */
	readonly rest: number;
	private owed = 0;

	/** `slack` is how much longer than the gap between its ends it is. */
	constructor(from: Vector3, to: Vector3, n: number, slack = 1) {
		this.at = Array.from({ length: n }, (_, i) => from.clone().lerp(to, i / (n - 1)));
		this.old = this.at.map((p) => p.clone());
		this.piece = (from.distanceTo(to) * slack) / (n - 1);
		this.rest = this.piece * (n - 1);
	}

	/** Lays it straight from one end to the other, at rest. */
	lay(from: Vector3, to: Vector3): void {
		this.at.forEach((p, i) => p.copy(from).lerp(to, i / (this.at.length - 1)));
		this.old.forEach((o, i) => o.copy(this.at[i]));
	}

	/** Steps it on with its ends at `from` and `to`, kept off the ground `floor` gives and out of `tubes`; `long`, if given, is how long it is now. */
	update(dt: number, from: Vector3, to: Vector3, floor: (at: Vector3) => number, long?: number, tubes: Tube[] = []): void {
		const { at, old } = this;
		const last = at.length - 1;
		if (long !== undefined) this.piece = long / last;
		const { piece } = this;
		if (at[0].distanceTo(from) > JUMP || at[last].distanceTo(to) > JUMP) this.lay(from, to);
		this.owed = Math.min(0.05, this.owed + dt);
		const steps = Math.floor(this.owed / STEP);
		this.owed -= steps * STEP;
		for (let s = 1; s <= steps; s++) {
			const t = s / steps;
			for (let i = 1; i < last; i++) {
				const p = at[i];
				const o = old[i];
				const x = p.x + (p.x - o.x) * KEEPS;
				const y = p.y + (p.y - o.y) * KEEPS - GRAVITY * STEP * STEP;
				const z = p.z + (p.z - o.z) * KEEPS;
				o.copy(p);
				p.x = x;
				p.y = y;
				p.z = z;
			}
			// The ends go where they are held smoothly through the frame's steps.
			at[0].lerp(from, t);
			at[last].lerp(to, t);
			for (let pass = 0; pass < PASSES; pass++)
				for (let i = 0; i < last; i++) {
					const a = at[i];
					const b = at[i + 1];
					const x = b.x - a.x;
					const y = b.y - a.y;
					const z = b.z - a.z;
					const far = Math.sqrt(x * x + y * y + z * z);
					if (far <= piece) continue;
					const off = (far - piece) / far;
					// An end that is held leaves all of it to the other.
					const mine = i === 0 ? 0 : i + 1 === last ? off : off / 2;
					const theirs = i === 0 ? off : i + 1 === last ? 0 : off / 2;
					a.x += x * mine;
					a.y += y * mine;
					a.z += z * mine;
					b.x -= x * theirs;
					b.y -= y * theirs;
					b.z -= z * theirs;
				}
			for (let i = 1; i < last; i++) {
				for (const tube of tubes) out(at[i], tube);
				at[i].y = Math.max(at[i].y, floor(at[i]) + 0.02);
			}
		}
		at[0].copy(from);
		at[last].copy(to);
	}
}

/** Pushes `at` out of `tube`, to its side or, from its middle, over its top. */
function out(at: Vector3, { a, b, ra, rb }: Tube): void {
	const bx = b.x - a.x;
	const by = b.y - a.y;
	const bz = b.z - a.z;
	const t = Math.min(1, Math.max(0, ((at.x - a.x) * bx + (at.y - a.y) * by + (at.z - a.z) * bz) / (bx * bx + by * by + bz * bz || 1)));
	const x = a.x + bx * t;
	const y = a.y + by * t;
	const z = a.z + bz * t;
	const r = ra + (rb - ra) * t;
	const dx = at.x - x;
	const dy = at.y - y;
	const dz = at.z - z;
	const far = Math.sqrt(dx * dx + dy * dy + dz * dz);
	if (far >= r) return;
	const k = far < 1e-4 ? 0 : r / far;
	at.x = x + dx * k;
	at.y = y + (k ? dy * k : r);
	at.z = z + dz * k;
}
