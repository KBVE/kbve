import { BufferAttribute, Line3, Matrix3, Matrix4, Vector3, type Bone, type BufferGeometry, type Object3D, type Skeleton, type SkinnedMesh } from 'three';

/** The cloth below the hips as a sheet of points, across and down. */
export const [COLS, ROWS] = [7, 10];
const LEGS = /^(thigh|calf|foot|ball)_/;
/** Each leg as posts the cloth is pushed off, and how thick with what is worn on it, in metres. */
const POSTS = [
	['thigh_l', 'calf_l', 0.11],
	['calf_l', 'foot_l', 0.085],
	['foot_l', 'ball_l', 0.1],
	['thigh_r', 'calf_r', 0.11],
	['calf_r', 'foot_r', 0.085],
	['foot_r', 'ball_r', 0.1],
] as const;
/** How many balls along a post stand for it. */
const ALONG = 5;
/** How much of its swing it keeps each step, how fast it is drawn back to how it hangs, and how far the air holds it back. */
const KEEPS = 0.97;
const STIFF = 9;
const DRAG = 3;
const GRAVITY = 9.8;
/**
 * A horse as posts that cloth lies on: from one bone to another, each end moved right, up and ahead of it, and how thick, in metres.
 * Measured from `horse.glb`: its back, its croup, its haunches, and the edge of the saddle behind the rider, `lifts`, which cloth only goes over.
 */
const HORSE = [
	['spine_02_x', [0, -0.09, 0], 'spine_01_x', [0, -0.1, 0], 0.3, false],
	['spine_01_x', [0, -0.1, 0], 'root_x', [0, -0.24, 0], 0.29, false],
	['spine_02_x', [-0.13, 0.25, -0.28], 'spine_02_x', [0.13, 0.25, -0.28], 0.13, true],
	['c_thigh_b_l', [0, -0.05, 0], 'thigh_stretch_l', [0, -0.05, 0], 0.15, false],
	['c_thigh_b_r', [0, -0.05, 0], 'thigh_stretch_r', [0, -0.05, 0], 0.15, false],
] as const;
/** How far off the horse the cloth lies, in metres, and how much it goes back along it for each it goes down. */
const OFF = 0.03;
const TRAILS = 0.5;
/** How much of its slip over the horse is lost each time they touch. */
const RUBS = 0.6;
/** The longest step it takes, in seconds. */
const STEP = 1 / 60;

/** Where the sheet hangs on its geometry, and the bone it hangs from. */
interface Hang {
	bone: number;
	rest: Vector3[];
}

const hangs = new WeakMap<BufferGeometry, Hang>();
/** The horse someone rides, by the bone of their hips. */
const mounts = new WeakMap<Object3D, (readonly [Object3D, readonly number[], Object3D, readonly number[], number, boolean])[]>();
const barrels = new WeakMap<Object3D, NonNullable<ReturnType<typeof mounts.get>>>();

/** Has what hangs from `hips` lie over `horse`, or over nothing. */
export function astride(hips: Object3D, horse: Object3D | null): void {
	if (!horse) return void mounts.delete(hips);
	let posts = barrels.get(horse);
	if (!posts) {
		posts = HORSE.flatMap(([a, from, b, to, r, lifts]) => {
			const [one, two] = [horse.getObjectByName(a), horse.getObjectByName(b)];
			return one && two ? [[one, from, two, to, r, lifts] as const] : [];
		});
		barrels.set(horse, posts);
	}
	mounts.set(hips, posts);
}

/** What hangs from the hips as cloth. */
export const DRAPED = /cape|cloak/;

/**
 * Hangs a cloak or cape from the hips rather than the legs, and gives each corner below them its place on the sheet in `aDrape`.
 * Once a geometry; `skeleton` and `unbind` (a mesh's `bindMatrixInverse`) are any body's on the one rig.
 */
export function hang(geometry: BufferGeometry, skeleton: Skeleton, unbind: Matrix4): void {
	if (hangs.has(geometry)) return;
	const bone = skeleton.bones.findIndex((b) => b.name === 'pelvis');
	const legs = new Set(skeleton.bones.flatMap((b, k) => (LEGS.test(b.name) ? [k] : [])));
	const [at, joints, weights] = ['position', 'skinIndex', 'skinWeight'].map((n) => geometry.getAttribute(n) as BufferAttribute);
	for (let i = 0; i < at.count; i++) {
		let to = [0, 1, 2, 3].find((k) => joints.getComponent(i, k) === bone && weights.getComponent(i, k) > 0) ?? -1;
		let moved = 0;
		for (let k = 0; k < 4; k++) {
			if (!legs.has(joints.getComponent(i, k))) continue;
			moved += weights.getComponent(i, k);
			weights.setComponent(i, k, 0);
			if (to >= 0) continue;
			to = k;
			joints.setComponent(i, k, bone);
		}
		if (to >= 0) weights.setComponent(i, to, weights.getComponent(i, to) + moved);
	}
	const hip = new Vector3().setFromMatrixPosition(skeleton.boneInverses[bone].clone().invert().premultiply(unbind));
	const p = new Vector3();
	let [left, right, low] = [Infinity, -Infinity, Infinity];
	for (let i = 0; i < at.count; i++) {
		p.fromBufferAttribute(at, i);
		if (p.y > hip.y) continue;
		[left, right, low] = [Math.min(left, p.x), Math.max(right, p.x), Math.min(low, p.y)];
	}
	const drape = new Float32Array(at.count * 2);
	const depth = Array.from({ length: COLS * ROWS }, () => ({ z: 0, n: 0 }));
	for (let i = 0; i < at.count; i++) {
		p.fromBufferAttribute(at, i);
		const [u, v] = [(p.x - left) / (right - left || 1), Math.max(0, (hip.y - p.y) / (hip.y - low || 1))];
		drape.set([Math.min(1, Math.max(0, u)), Math.min(1, v)], i * 2);
		if (v <= 0) continue;
		const d = depth[Math.round(Math.min(1, v) * (ROWS - 1)) * COLS + Math.round(Math.min(1, Math.max(0, u)) * (COLS - 1))];
		[d.z, d.n] = [d.z + p.z, d.n + 1];
	}
	geometry.setAttribute('aDrape', new BufferAttribute(drape, 2));
	weights.needsUpdate = joints.needsUpdate = true;
	const behind = depth.reduce((all, d) => all + d.z, 0) / Math.max(1, depth.reduce((all, d) => all + d.n, 0));
	const rest = depth.map(({ z, n }, k) => new Vector3(left + ((k % COLS) / (COLS - 1)) * (right - left), hip.y - (Math.floor(k / COLS) / (ROWS - 1)) * (hip.y - low), n ? z / n : behind));
	hangs.set(geometry, { bone, rest });
}

/** Cloth that swings as the hips move and that the legs push aside, for a mesh whose geometry has been `hang`ed. */
export class Drape {
	/** How far each point of the sheet is from where it hangs, in the mesh's own space: the shader's `uDrape`. */
	readonly offsets = Array.from({ length: COLS * ROWS }, () => new Vector3());
	private readonly at = Array.from({ length: COLS * ROWS }, () => new Vector3());
	private readonly was = Array.from({ length: COLS * ROWS }, () => new Vector3());
	private readonly rest = Array.from({ length: COLS * ROWS }, () => new Vector3());
	/** Where it is drawn to: how it hangs, but for the horse in its way. */
	private readonly lie = Array.from({ length: COLS * ROWS }, () => new Vector3());
	private barrel: { line: Line3; r: number; lifts: boolean }[] = [];
	private hips = new Vector3();
	private readonly back = new Vector3();
	private readonly along = new Vector3();
	private gap = 0;
	/** Whether they lie on the ground, which nothing else keeps the cloth out of. */
	private down = false;
	private posts: [Bone, Bone, number][] = [];
	private last = -1;
	private readonly hang: Hang | undefined;
	/** How far each point lies from the one over it, and from the one beside it. */
	private readonly falls = new Float64Array(COLS * ROWS);
	private readonly spans = new Float64Array(COLS * ROWS);

	/** `mesh` still has the geometry that was hung. */
	constructor(private readonly mesh: SkinnedMesh) {
		this.hang = hangs.get(mesh.geometry);
		const named = (name: string) => mesh.skeleton.bones.find((b) => b.name === name);
		for (const [a, b, r] of POSTS) {
			const [from, to] = [named(a), named(b)];
			if (from && to) this.posts.push([from, to, r]);
		}
		mesh.onBeforeRender = () => this.update(performance.now() / 1000);
	}

	/** Moves the cloth on to `now`, in seconds; more than once at the same time does nothing. */
	update(now: number): void {
		const { mesh, hang } = this;
		if (!hang) return;
		const { skeleton } = mesh;
		const carry = new Matrix4().multiplyMatrices(mesh.matrixWorld, mesh.bindMatrixInverse).multiply(skeleton.bones[hang.bone].matrixWorld).multiply(skeleton.boneInverses[hang.bone]).multiply(mesh.bindMatrix);
		this.rest.forEach((r, k) => r.copy(hang.rest[k]).applyMatrix4(carry));
		this.back.set(0, 0, -1).transformDirection(carry);
		this.down = new Vector3(0, 1, 0).transformDirection(carry).y < 0.5;
		this.gap = Math.max(this.rest[0].distanceTo(this.rest[1]), this.rest[0].distanceTo(this.rest[COLS])) / 2;
		this.settle(skeleton.bones[hang.bone]);
		const hips = new Vector3().setFromMatrixPosition(skeleton.bones[hang.bone].matrixWorld);
		const dt = Math.min(STEP, now - this.last);
		const fresh = this.last < 0 || now - this.last > 0.5 || hips.distanceToSquared(this.hips) > 1;
		const moved = fresh ? new Vector3() : hips.clone().sub(this.hips).divideScalar(Math.max(dt, 1e-4));
		[this.last, this.hips] = [now, hips];
		if (fresh) {
			this.at.forEach((a, k) => a.copy(this.lie[k]));
			this.push();
			this.was.forEach((w, k) => w.copy(this.at[k]));
		} else if (dt > 1e-4) this.step(dt, moved);
		const into = new Matrix3().setFromMatrix4(mesh.matrixWorld.clone().invert());
		this.offsets.forEach((o, k) => o.copy(this.at[k]).sub(this.rest[k]).applyMatrix3(into));
	}

	/** Finds how it lies over the horse under `hips`: each strip down it goes on over what it meets. */
	private settle(hips: Object3D): void {
		const { lie, rest, back } = this;
		const ahead = new Vector3(-back.x, 0, -back.z).normalize();
		const across = new Vector3(ahead.z, 0, -ahead.x);
		const end = (bone: Object3D, [x, y, z]: readonly number[]) => {
			const p = new Vector3().setFromMatrixPosition(bone.matrixWorld).addScaledVector(across, x).addScaledVector(ahead, z);
			p.y += y;
			return p;
		};
		this.barrel = (mounts.get(hips) ?? []).map(([a, from, b, to, r, lifts]) => ({ line: new Line3(end(a, from), end(b, to)), r: r + OFF, lifts }));
		lie.forEach((l, k) => l.copy(rest[k]));
		if (!this.barrel.length) return;
		const [p, way, out] = [new Vector3(), new Vector3(), new Vector3()];
		for (let k = COLS; k < lie.length; k++) {
			const from = lie[k - COLS];
			const long = rest[k].distanceTo(rest[k - COLS]);
			way.subVectors(rest[k], rest[k - COLS]).normalize().addScaledVector(ahead, -TRAILS).normalize();
			p.copy(from).addScaledVector(way, long);
			if (this.off(out.copy(p))) {
				out.sub(p).normalize();
				way.addScaledVector(out, -way.dot(out)).normalize();
				p.copy(from).addScaledVector(way, long);
				for (let n = 0; n < 6 && this.off(p); n++) p.sub(from).setLength(long).add(from);
				this.off(p);
			}
			lie[k].copy(p);
		}
	}

	/** Moves `p` out of the horse, and says whether it was in it. */
	private off(p: Vector3): boolean {
		const c = new Vector3();
		let was = false;
		for (const { line, r, lifts } of this.barrel) {
			line.closestPointToPoint(p, true, c);
			const far = c.distanceTo(p);
			if (far >= r - 1e-4) continue;
			was = true;
			if (lifts) p.y = c.y + Math.sqrt(r * r - (p.x - c.x) ** 2 - (p.z - c.z) ** 2);
			else if (far > 1e-4) p.sub(c).multiplyScalar(r / far).add(c);
			else p.y += r;
		}
		return was;
	}

	private step(dt: number, moved: Vector3): void {
		const { at, was, rest, lie } = this;
		const pull = 1 - Math.exp(-dt * STIFF);
		const fall = this.down ? 0 : GRAVITY * dt * dt;
		for (let k = 0; k < at.length; k++) {
			const row = Math.floor(k / COLS);
			if (row === 0) {
				at[k].copy(rest[k]);
				was[k].copy(rest[k]);
				continue;
			}
			const low = row / (ROWS - 1);
			const [p, o, l] = [at[k], was[k], lie[k]];
			const drag = DRAG * low * dt * dt;
			const near = pull * (1 - 0.6 * low);
			const x = p.x + (p.x - o.x) * KEEPS - moved.x * drag;
			const y = p.y + (p.y - o.y) * KEEPS - moved.y * drag - fall;
			const z = p.z + (p.z - o.z) * KEEPS - moved.z * drag;
			o.copy(p);
			p.x = x + (l.x - x) * near;
			p.y = y + (l.y - y) * near;
			p.z = z + (l.z - z) * near;
		}
		for (let k = COLS; k < at.length; k++) {
			this.falls[k] = lie[k - COLS].distanceTo(lie[k]);
			if (k % COLS) this.spans[k] = lie[k - 1].distanceTo(lie[k]);
		}
		this.along.copy(moved).multiplyScalar(dt);
		for (let pass = 0; pass < 3; pass++) {
			for (let k = COLS; k < at.length; k++) {
				this.keep(k - COLS, k, this.falls, row0(k - COLS));
				if (k % COLS) this.keep(k - 1, k, this.spans, false);
			}
			this.push(this.along);
		}
	}

	/** Keeps two points of the sheet as far apart as `lengths` has it for the second; `pinned` the first does not move. The list itself is passed, as each number would be made anew. */
	private keep(a: number, b: number, lengths: Float64Array, pinned: boolean): void {
		const length = lengths[b];
		const p = this.at[a];
		const q = this.at[b];
		const x = q.x - p.x;
		const y = q.y - p.y;
		const z = q.z - p.z;
		const far = Math.sqrt(x * x + y * y + z * z);
		if (far < 1e-6) return;
		const off = ((far - length) / far) * (pinned ? 1 : 0.5);
		if (!pinned) {
			p.x += x * off;
			p.y += y * off;
			p.z += z * off;
		}
		q.x -= x * off;
		q.y -= y * off;
		q.z -= z * off;
	}

	/** Pushes the sheet back off the legs, far enough that what lies between its points clears them too, and off the horse, which goes `along` with the rider and takes what lies on it with it. */
	private push(along?: Vector3): void {
		if (this.down) return;
		const { back, gap } = this;
		const [a, b, c] = [new Vector3(), new Vector3(), new Vector3()];
		for (const [from, to, r] of this.posts) {
			a.setFromMatrixPosition(from.matrixWorld);
			b.setFromMatrixPosition(to.matrixWorld);
			const reach = r + gap;
			for (let s = 0; s < ALONG; s++) {
				c.lerpVectors(a, b, s / (ALONG - 1));
				for (let k = COLS; k < this.at.length; k++) {
					const p = this.at[k];
					const x = p.x - c.x;
					const y = p.y - c.y;
					const z = p.z - c.z;
					const behind = x * back.x + y * back.y + z * back.z;
					const u = x - back.x * behind;
					const v = y - back.y * behind;
					const w = z - back.z * behind;
					const aside = u * u + v * v + w * w;
					if (aside >= reach * reach) continue;
					const clear = Math.sqrt(reach * reach - aside);
					if (behind < clear) p.addScaledVector(back, clear - behind);
				}
			}
		}
		if (this.barrel.length) for (let k = COLS; k < this.at.length; k++) if (this.off(this.at[k]) && along) this.was[k].lerp(a.subVectors(this.at[k], along), RUBS);
	}
}

const row0 = (k: number) => k < COLS;
