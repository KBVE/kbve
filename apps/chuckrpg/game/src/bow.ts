import { BufferAttribute, BufferGeometry, Mesh, Quaternion, Vector3, type ShaderMaterial } from 'three';
import { mergeGeometries } from 'three/examples/jsm/utils/BufferGeometryUtils.js';
import { inked, part, box, tube, type Ink } from './gear';

/** How long the hand takes to put an arrow to the string, to draw it all the way, and to come back from loosing it, in seconds. */
export const NOCKS = 0.62;
export const DRAWS = 0.75;
const LOOSES = 0.26;
/** How much of the first is the way to the quiver. */
export const TAKES = 0.42;
/** The least a string is drawn before it is let go, however short the press. */
const LEAST = 0.35;

/** What the hands are at with a bow. */
export class Archer {
	phase: 'rest' | 'nock' | 'draw' | 'loose' = 'rest';
	private t = 0;
	/** How far the string is drawn, 0 to 1. */
	pull = 0;

	/** How far through its phase it is, 0 to 1. */
	get done(): number {
		return this.phase === 'rest' ? 0 : Math.min(1, this.t / { nock: NOCKS, draw: DRAWS, loose: LOOSES }[this.phase]);
	}

	/** Whether an arrow is out of the quiver. */
	get nocked(): boolean {
		return this.phase === 'draw' || (this.phase === 'nock' && this.done > TAKES);
	}

	/** How far the next one is, for others to see: on the string at a half, and fully drawn at 1. */
	get shows(): number {
		return this.phase === 'nock' ? Math.max(0.01, this.done / 2) : this.phase === 'draw' ? 0.5 + this.pull / 2 : 0;
	}

	/** Lets the string down with the arrow still on it. */
	stop(): void {
		[this.phase, this.t, this.pull] = ['rest', 0, 0];
	}

	/** `held` says whether the string is to be drawn, and `fresh` whether that was asked since the last time. Returns how hard an arrow has just been loosed, 0 to 1, or null. */
	update(dt: number, held: boolean, fresh: boolean): number | null {
		if (this.phase === 'rest') {
			if (!held && !fresh) return null;
			[this.phase, this.t] = ['nock', 0];
		}
		this.t += dt;
		if (this.phase === 'nock' && this.t >= NOCKS) [this.phase, this.t] = ['draw', this.t - NOCKS];
		if (this.phase === 'draw') {
			// The last of it is the hardest.
			this.pull = 1 - (1 - this.done) ** 1.7;
			if (held || this.pull < LEAST) return null;
			const { pull } = this;
			[this.phase, this.t, this.pull] = ['loose', 0, 0];
			return pull;
		}
		if (this.phase === 'loose' && this.t >= LOOSES) this.stop();
		return null;
	}
}

/** Half the bow is this long along its curve, in metres, and its straight middle ends and its tip bends back at these shares of that. */
const LIMB = 0.5;
const RISER = 0.14;
const RECURVE = 0.74;
/** How far each limb is bent toward the string at rest and at full draw, and its tip away from it, in radians. */
const BRACED = 0.5;
const FULL = 1.12;
const TIP = 1.05;
const STEPS = 9;

/** Points up one limb, from the grip to where the string is tied, drawn by `pull`: y up, z toward the string. */
export function limb(pull: number): { y: number; z: number; way: number }[] {
	const bent = BRACED + (FULL - BRACED) * pull;
	const way = (s: number) => bent * Math.min(1, Math.max(0, (s - RISER) / (RECURVE - RISER))) - TIP * Math.max(0, (s - RECURVE) / (1 - RECURVE));
	const out = [{ y: 0, z: 0, way: 0 }];
	for (let i = 1; i <= STEPS; i++) {
		const last = out[i - 1];
		const mid = way((i - 0.5) / STEPS);
		out.push({ y: last.y + (Math.cos(mid) * LIMB) / STEPS, z: last.z + (Math.sin(mid) * LIMB) / STEPS, way: way(i / STEPS) });
	}
	return out;
}

const HALF = limb(0)[STEPS].y;

/** How far behind the grip the middle of the string is. The string does not stretch, so that follows from how the limbs bend. */
export function nock(pull: number): number {
	const { y, z } = limb(pull)[STEPS];
	return z + Math.sqrt(Math.max(0, HALF * HALF - y * y));
}

/** The bow's corners with its string drawn by `pull`: the grip at the origin, its stave up +Y, and the string toward +Z. */
function build(pull: number, back = nock(pull)) {
	const position: number[] = [];
	const normal: number[] = [];
	const uv: number[] = [];
	const [e, f, n] = [new Vector3(), new Vector3(), new Vector3()];
	const face = (corners: Vector3[], ink: Ink, from: number, to: number) => {
		const [a, b, c, d] = corners;
		n.crossVectors(e.subVectors(c, a), f.subVectors(d, b)).normalize();
		const places = [[0, from], [1, from], [1, to], [0, to]];
		for (const i of [0, 1, 2, 0, 2, 3]) {
			position.push(corners[i].x, corners[i].y, corners[i].z);
			normal.push(n.x, n.y, n.z);
			uv.push(...inked(ink, places[i][0], places[i][1]));
		}
	};
	const spine = limb(pull);
	for (const side of [1, -1]) {
		const rings = spine.map(({ y, z, way }, i) => {
			const s = i / STEPS;
			const [w, d] = [0.0115 - 0.007 * s, i < 2 ? 0.013 : 0.0085 - 0.0045 * s];
			// Across the limb, toward the string.
			const [ay, az] = [-Math.sin(way) * d, Math.cos(way) * d];
			return [[1, 1], [-1, 1], [-1, -1], [1, -1]].map(([k, out]) => new Vector3(k * w * side, (y + ay * out) * side, z + az * out));
		});
		for (let i = 0; i < STEPS; i++)
			for (let k = 0; k < 4; k++) {
				const j = (k + 1) % 4;
				face([rings[i][k], rings[i][j], rings[i + 1][j], rings[i + 1][k]], i === 0 ? 'hide' : k === 0 ? 'horn' : 'yew', i / STEPS, (i + 1) / STEPS);
			}
		const end = rings[STEPS];
		face(end, 'horn', 0, 1);
		// The string, from the tip to its middle.
		const tip = spine[STEPS];
		const [top, middle] = [new Vector3(0, tip.y * side, tip.z), new Vector3(0, 0, back)];
		const thin = 0.0009;
		const round = [0, 1, 2].map((k) => new Vector3(Math.cos((k * Math.PI * 2) / 3) * thin * side, 0, Math.sin((k * Math.PI * 2) / 3) * thin));
		for (let k = 0; k < 3; k++) {
			const [p, q] = [round[k], round[(k + 1) % 3]];
			face([middle.clone().add(q), middle.clone().add(p), top.clone().add(p), top.clone().add(q)], 'linen', 0, 1);
		}
	}
	return { position, normal, uv };
}

export function bow(pull = 0): BufferGeometry {
	const { position, normal, uv } = build(pull);
	const g = new BufferGeometry();
	g.setAttribute('position', new BufferAttribute(Float32Array.from(position), 3));
	g.setAttribute('normal', new BufferAttribute(Float32Array.from(normal), 3));
	g.setAttribute('uv', new BufferAttribute(Float32Array.from(uv), 2));
	return g;
}

/** A bow that bends. */
export class Bow {
	readonly mesh: Mesh;
	private now = [0, nock(0)];

	constructor(material: ShaderMaterial) {
		this.mesh = new Mesh(bow(), material);
		this.mesh.frustumCulled = false;
	}

	/** `back` is how far back the string is held, if not where it would be of itself. */
	bend(pull: number, back = nock(pull)): void {
		if (Math.abs(pull - this.now[0]) < 1e-3 && Math.abs(back - this.now[1]) < 1e-3) return;
		this.now = [pull, back];
		const { position, normal } = build(pull, back);
		const { attributes } = this.mesh.geometry;
		(attributes.position as BufferAttribute).copyArray(position).needsUpdate = true;
		(attributes.normal as BufferAttribute).copyArray(normal).needsUpdate = true;
	}
}

/** An arrow's length, from its nock to its point, in metres. */
export const LONG = 0.56;

/** How far from its nock a broken one ends. */
export const SNAPS = 0.3;

/** What is left of an arrow's shape once it has broken. */
export function snapped(g: BufferGeometry): BufferGeometry {
	const at = g.getAttribute('position');
	for (let i = 0; i < at.count; i++) if (at.getY(i) < SNAPS) at.setY(i, SNAPS);
	return g;
}

/** The parts of an arrow with its nock at the origin and its point along +Y. */
export function arrow(thick = 1): BufferGeometry[] {
	const shaft = LONG - 0.05;
	return [
		part(tube(0.0042, 0.0042, shaft, 4), 'crumb', [0, shaft / 2, 0], [0, 0, 0], [thick, 1, thick]),
		part(tube(0, 0.0105, 0.055, 4), 'iron', [0, shaft + 0.0225, 0], [0, 0, 0], [thick, 1, thick]),
		...[0, 1, 2].map((k) => {
			const a = (k * Math.PI * 2) / 3;
			return part(box(0.013, 0.08, 0.0012), k ? 'linen' : 'red', [Math.cos(a) * 0.0095 * thick, 0.07, -Math.sin(a) * 0.0095 * thick], [0, a, 0], [thick, 1, thick]);
		}),
	];
}

const UP = new Vector3(0, 1, 0);

/** A quiver with arrows in it or none, its mouth up +Y and its back to what it hangs on at -Z. */
export function quiver(full = true): BufferGeometry {
	const nocks = !full ? [] : [[-0.02, 0.015], [0.018, 0.02], [0.002, -0.02], [-0.028, -0.012], [0.026, -0.01]];
	return mergeGeometries([
		part(tube(0.052, 0.04, 0.42), 'leather'),
		part(tube(0.056, 0.056, 0.035), 'hide', [0, 0.2, 0]),
		part(tube(0.045, 0.045, 0.03), 'hide', [0, -0.2, 0]),
		part(tube(0.046, 0.046, 0.006), 'dark', [0, 0.218, 0]),
		...nocks.flatMap(([x, z], i) => [
			part(tube(0.004, 0.004, 0.12, 5), 'yew', [x, 0.27, z]),
			part(box(0.002, 0.07, 0.026), i % 2 ? 'linen' : 'red', [x, 0.285, z], [0, i, 0]),
			part(box(0.026, 0.07, 0.002), 'linen', [x, 0.285, z], [0, i, 0]),
		]),
	])!;
}

/** How much larger a bow others carry is than the player's, which is close to their eye. */
const LARGER = 1.4;

/** The bow of someone who is seen with it, with the arrow on its string. */
export class Longbow extends Bow {
	private readonly arrow: Mesh;

	constructor(material: ShaderMaterial) {
		super(material);
		this.mesh.scale.setScalar(LARGER);
		this.arrow = new Mesh((Longbow.shape ??= mergeGeometries(arrow())!), material);
		this.arrow.rotation.x = -Math.PI / 2;
		this.arrow.visible = false;
		this.mesh.add(this.arrow);
	}

	private static shape: BufferGeometry | undefined;

	/** Has the arrow in a hand at `at`, not yet on the string, pointing `way`. */
	bring(at: Vector3, way: Vector3): void {
		this.mesh.updateWorldMatrix(true, false);
		this.arrow.visible = true;
		this.mesh.worldToLocal(this.arrow.position.copy(at));
		this.arrow.quaternion.setFromUnitVectors(UP, way).premultiply(this.mesh.getWorldQuaternion(new Quaternion()).invert());
	}

	/** Has the string in a hand `far` from the grip, in metres, or at rest. */
	draw(far: number | null): void {
		const rest = nock(0);
		const back = Math.max(rest, (far ?? 0) / LARGER);
		this.bend(Math.min(1, (back - rest) / 0.35), back);
		this.arrow.visible = far !== null;
		this.arrow.position.set(0.012, 0.03, back);
		this.arrow.rotation.set(-Math.PI / 2, 0, 0);
	}
}
