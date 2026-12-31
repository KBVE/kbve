import { BufferAttribute, BufferGeometry, Matrix4, Mesh, Quaternion, Vector3, type Bone, type Object3D, type Texture } from 'three';
import { surface } from './psx';
import type { Remains } from './sever';
import { casts } from './shadow';
import type { Footing } from './walker';
import { tumble, type Tumbling } from './tumble';

/** How many lie about before the oldest goes, how long each lies, and how long it takes to sink away, in seconds. */
const MOST = 64;
const LIES = 40;
const SPLINTERS = 9;
/** How much paler bone is where it has just broken. */
const FRESH = 1.6;
const SINKS = 1.5;
/** How far from a blow a bone can be to be knocked out by it, in metres, and the longest that is. */
const REACH = 0.13;
const LONGEST = 0.34;
/** What can go and leave a body that still holds together: ribs, teeth, the jaw, and small bones of hands and feet. */
const GOES = /^(spine|clavicle|head|hand|thumb|index|middle|ring|pinky|foot|ball)/;
/** How near the middle of the body a bone is what the rest hangs from, in metres. */
const SPINE = 0.035;
/** The fewest triangles of a jaw, and of the skull it hangs from. */
const JAW = 200;
const SKULL = 500;
/** Where ribs are all one piece a length of one is broken out: of which bones, how much to either side, and from how far off. */
const RIBS: [RegExp, number, number][] = [[/^Bone00[236]$/, 0.17, 0.4], [/^spine_05$/, 0.06, 0.16]];
/** How much of a sheet such a length may be, 0 to 1. */
const SHEET = 0.4;
/** More triangles than this are several ribs. */
const CAGE = 200;

const key = (a: BufferAttribute, i: number) => `${a.getX(i).toFixed(4)},${a.getY(i).toFixed(4)},${a.getZ(i).toFixed(4)}`;

interface Part {
	triangles: number[];
	corners: number[];
	/** The bone of the rig it goes with. */
	joint: number;
}

/** What is known of a body's triangles, worked out once for all that share it. */
interface Plan {
	/** The place each corner is at, by number: corners that meet share one. */
	place: Int32Array;
	/** The joint that moves each triangle most. */
	joints: Int32Array;
	/** Each separate bone that can be knocked out. */
	parts: Part[];
}

const plans = new WeakMap<object, Plan>();

/** The triangles of each piece of a body that nothing joins to the rest, and the place of each corner by number: those that meet share one. */
export function pieces(position: BufferAttribute, corners: ArrayLike<number>): { place: Int32Array; all: number[][] } {
	const ids = new Map<string, number>();
	const place = Int32Array.from({ length: position.count }, (_, i) => {
		const k = key(position, i);
		if (!ids.has(k)) ids.set(k, ids.size);
		return ids.get(k)!;
	});
	const up = Int32Array.from({ length: ids.size }, (_, i) => i);
	const root = (a: number) => {
		while (up[a] !== a) a = up[a] = up[up[a]];
		return a;
	};
	for (let i = 0; i < corners.length; i += 3) for (const k of [1, 2]) up[root(place[corners[i]])] = root(place[corners[i + k]]);
	const all = new Map<number, number[]>();
	for (let t = 0; t < corners.length / 3; t++) {
		const r = root(place[corners[t * 3]]);
		if (!all.has(r)) all.set(r, []);
		all.get(r)!.push(t);
	}
	return { place, all: [...all.values()] };
}

/** Which joint moves a corner most. */
export function heaviest(skin: BufferAttribute, weight: BufferAttribute, i: number): number {
	let best = 0;
	for (let k = 1; k < 4; k++) if (weight.getComponent(i, k) > weight.getComponent(i, best)) best = k;
	return skin.getComponent(i, best);
}

/** Works out how a body falls into bones. */
export function plan({ anatomy, body }: Pick<Remains, 'anatomy' | 'body'>): Plan {
	const known = plans.get(anatomy);
	if (known) return known;
	const [position, skin, weight] = ['position', 'skinIndex', 'skinWeight'].map((n) => body.geometry.getAttribute(n) as BufferAttribute);
	const { corners } = anatomy;
	const { place, all } = pieces(position, corners);
	const joints = Int32Array.from({ length: corners.length / 3 }, (_, t) => heaviest(skin, weight, corners[t * 3]));
	const { bones, boneInverses } = body.skeleton;
	const parts: Part[] = [];
	for (const triangles of all) {
		const own = [...new Set(triangles.flatMap((t) => [0, 1, 2].map((k) => corners[t * 3 + k])))];
		const joint = joints[triangles[0]];
		const { name } = bones[joint];
		const scale = new Vector3().setFromMatrixColumn(boneInverses[joint], 0).length();
		const [lo, hi, p] = [new Vector3(Infinity, Infinity, Infinity), new Vector3(-Infinity, -Infinity, -Infinity), new Vector3()];
		for (const i of own) {
			p.fromBufferAttribute(position, i);
			lo.min(p);
			hi.max(p);
		}
		const jaw = name === 'head' && triangles.length >= JAW;
		const size = hi.clone().sub(lo).multiplyScalar(scale > 10 ? scale / 100 : 1);
		const aside = Math.abs(lo.x + hi.x) / 2;
		if (!GOES.test(name) || triangles.length >= SKULL || (triangles.length > CAGE && !jaw) || size.length() > LONGEST || (aside < SPINE && !jaw && name !== 'head')) continue;
		parts.push({ triangles, corners: own, joint });
	}
	const made = { place, joints, parts };
	plans.set(anatomy, made);
	return made;
}

/** The whole bone nearest a blow at `at`, or the length of rib there, as triangles; null if nothing there would come out. */
export function struck(of: Remains, at: Vector3, gone: number): number[] | null {
	const { anatomy, body, shed } = of;
	const { place, joints, parts } = plan(of);
	const { bones, boneInverses } = body.skeleton;
	const position = body.geometry.getAttribute('position') as BufferAttribute;
	const { corners } = anatomy;
	const stands = new Map<number, Matrix4>();
	const posed = (joint: number) => {
		if (!stands.has(joint)) stands.set(joint, new Matrix4().multiplyMatrices(bones[joint].matrixWorld, boneInverses[joint]).multiply(body.bindMatrix));
		return stands.get(joint)!;
	};
	const p = new Vector3();
	const far = (i: number, joint: number) => p.fromBufferAttribute(position, i).applyMatrix4(posed(joint)).distanceTo(at);
	const there = (t: number) => !shed.has(t) && anatomy.has(t, gone);

	let [best, least]: [Part | null, number] = [null, REACH];
	for (const part of parts) {
		if (!there(part.triangles[0])) continue;
		for (let i = 0; i < part.corners.length; i += 3) {
			const d = far(part.corners[i], part.joint);
			if (d < least) [best, least] = [part, d];
		}
	}
	if (best) return best.triangles.filter(there);

	const near: number[] = [];
	const ribs = RIBS.find(([name]) => bones.some((b) => name.test(b.name)));
	if (!ribs) return null;
	const [name, snap, within] = ribs;
	let [first, close] = [-1, within];
	for (let t = 0; t < joints.length; t++) {
		if (!name.test(bones[joints[t]].name) || !there(t)) continue;
		const d = far(corners[t * 3], joints[t]);
		if (d < within + snap * 2) near.push(t);
		if (d < close) [first, close] = [t, d];
	}
	if (first < 0) return null;
	const middle = p.fromBufferAttribute(position, corners[first * 3]).clone();
	const by = new Map<number, number[]>();
	const centre = new Vector3();
	for (const t of near) {
		centre.setScalar(0);
		for (let k = 0; k < 3; k++) centre.add(p.fromBufferAttribute(position, corners[t * 3 + k]));
		if (centre.divideScalar(3).distanceTo(middle) > snap) continue;
		for (let k = 0; k < 3; k++) {
			const at = place[corners[t * 3 + k]];
			if (!by.has(at)) by.set(at, []);
			by.get(at)!.push(t);
		}
	}
	const piece = new Set([first]);
	for (const t of piece) for (let k = 0; k < 3; k++) for (const other of by.get(place[corners[t * 3 + k]]) ?? []) piece.add(other);
	// All the way round a rib the faces look every way; a sheet's look one.
	const [sum, a, b] = [new Vector3(), new Vector3(), new Vector3()];
	let all = 0;
	for (const t of piece) {
		const [i, j, k] = [0, 1, 2].map((n) => corners[t * 3 + n]);
		p.fromBufferAttribute(position, i);
		a.fromBufferAttribute(position, j).sub(p).cross(b.fromBufferAttribute(position, k).sub(p));
		all += a.length();
		sum.add(a);
	}
	return piece.size >= 6 && piece.size <= 90 && sum.length() < all * SHEET ? [...piece] : null;
}

/** The way most of `points` run and the way fewest do, as a turn from x and z, about their middle. */
export function lie(points: Vector3[]): { middle: Vector3; turn: Quaternion } {
	const middle = points.reduce((a, p) => a.add(p), new Vector3()).divideScalar(points.length);
	const most = (not?: Vector3) => {
		const way = new Vector3(0.31, 0.83, 0.46);
		const next = new Vector3();
		const d = new Vector3();
		for (let n = 0; n < 24; n++) {
			if (not) way.addScaledVector(not, -way.dot(not));
			next.setScalar(0);
			for (const p of points) next.addScaledVector(d.copy(p).sub(middle), d.dot(way));
			if (next.lengthSq() < 1e-16) break;
			way.copy(next).normalize();
		}
		if (not) way.addScaledVector(not, -way.dot(not));
		return way.normalize();
	};
	const x = most();
	const y = most(x);
	return { middle, turn: new Quaternion().setFromRotationMatrix(new Matrix4().makeBasis(x, y, x.clone().cross(y))) };
}

interface Loose extends Tumbling {
	mesh: Mesh;
	half: Vector3;
	age: number;
	lasts: number;
}

/** Bones, and splinters of them, knocked out of those that are nothing but bones. Each is drawn with the picture of whom it came from. */
export class Bones {
	private readonly loose: Loose[] = [];
	private readonly looks = new Map<Texture, ReturnType<typeof surface>>();

	constructor(
		private readonly world: { add(o: Object3D): unknown },
		private readonly level: Pick<Footing, 'collide' | 'ground'>,
	) {}

	get count(): number {
		return this.loose.length;
	}

	/** What a picture's bones are drawn with. */
	look(map: Texture): ReturnType<typeof surface> {
		let look = this.looks.get(map);
		if (!look) {
			this.looks.set(map, (look = surface({ map, smooth: true, cut: true })));
			look.uniforms.uTint.value.setScalar(FRESH);
		}
		return look;
	}

	/** Knocks out of `of`, which has lost `gone`, the bone nearest `at`. Returns whether one went. */
	knock(of: Remains, gone: number, at: Vector3, way: Vector3, map: Texture): boolean {
		for (const b of of.body.skeleton.bones) if (!b.parent || !(b.parent as Bone).isBone) b.updateWorldMatrix(true, true);
		const triangles = struck(of, at, gone);
		if (!triangles) return false;
		const { body, anatomy } = of;
		const uv = body.geometry.getAttribute('uv') as BufferAttribute;
		const corners = triangles.flatMap((t) => [0, 1, 2].map((k) => anatomy.corners[t * 3 + k]));
		const points = corners.map((i) => body.localToWorld(body.getVertexPosition(i, new Vector3())));
		this.add(points, corners.flatMap((i) => [uv.getX(i), uv.getY(i)]), way, map, LIES);
		of.lose(triangles);
		return true;
	}

	/** `many` splinters off a bone at `at`, the biggest `size` metres long, in the colours it has there. */
	splinter(of: Remains, at: Vector3, way: Vector3, many: number, size: number, map: Texture): void {
		const { body, anatomy } = of;
		const uv = body.geometry.getAttribute('uv') as BufferAttribute;
		for (let n = 0; n < many; n++) {
			const t = Math.floor(Math.random() * (anatomy.corners.length / 3));
			const [u, v] = [0, 1].map((k) => [0, 1, 2].reduce((s, c) => s + uv.getComponent(anatomy.corners[t * 3 + c], k) / 3, 0));
			const long = size * (0.35 + 0.65 * Math.random() ** 2);
			const wide = long * (0.1 + 0.1 * Math.random());
			// Broken off long, along the grain, and thin at both ends.
			const ring = [0, 1, 2].map((k) => {
				const a = (k / 3) * Math.PI * 2 + Math.random();
				return new Vector3((Math.random() - 0.5) * long * 0.5, Math.cos(a) * wide, Math.sin(a) * wide * 0.6);
			});
			const turn = new Quaternion().setFromAxisAngle(new Vector3(Math.random() - 0.5, Math.random() - 0.5, Math.random() - 0.5).normalize(), Math.random() * 6);
			const from = at.clone().add(new Vector3(Math.random() - 0.5, Math.random() - 0.5, Math.random() - 0.5).multiplyScalar(size));
			const ends = [-0.5, 0.5].map((e) => new Vector3(e * long, 0, 0));
			const points = ends.flatMap((end, e) => ring.flatMap((p, k) => (e ? [p, ring[(k + 1) % 3], end] : [ring[(k + 1) % 3], p, end]))).map((p) => p.clone().applyQuaternion(turn).add(from));
			this.add(points, points.flatMap((_, i) => [u + (i % 3) * 0.002, v + (i % 2) * 0.002]), way, map, SPLINTERS);
		}
	}

	/** Every three `points` are a face, in the room. */
	private add(points: Vector3[], uv: number[], way: Vector3, map: Texture, lasts: number): void {
		const { middle, turn } = lie(points);
		const back = turn.clone().invert();
		const own = points.map((p) => p.clone().sub(middle).applyQuaternion(back));
		// A scan's faces may be wound to look inward, and their normals are made from that.
		let bulk = 0;
		for (let i = 0; i < own.length; i += 3) bulk += own[i].dot(own[i + 1].clone().cross(own[i + 2]));
		if (bulk < 0)
			for (let i = 0; i < own.length; i += 3) {
				[own[i + 1], own[i + 2]] = [own[i + 2], own[i + 1]];
				for (const k of [0, 1]) [uv[(i + 1) * 2 + k], uv[(i + 2) * 2 + k]] = [uv[(i + 2) * 2 + k], uv[(i + 1) * 2 + k]];
			}
		const g = new BufferGeometry();
		g.setAttribute('position', new BufferAttribute(Float32Array.from(own.flatMap((p) => p.toArray())), 3));
		g.setAttribute('uv', new BufferAttribute(Float32Array.from(uv), 2));
		g.computeVertexNormals();
		g.computeBoundingBox();
		const box = g.boundingBox!;
		const off = box.getCenter(new Vector3());
		g.translate(-off.x, -off.y, -off.z);
		const half = box.getSize(new Vector3()).multiplyScalar(0.5);
		const mesh = new Mesh(g, this.look(map));
		if (lasts === LIES) casts(mesh);
		this.world.add(mesh);
		const kick = (s: number) => (Math.random() - 0.5) * s;
		const speed = way.clone().multiplyScalar(0.8 + Math.random() * 1.4).add(new Vector3(kick(1.6), 0.8 + Math.random() * 1.6, kick(1.6)));
		this.loose.push({ mesh, half, age: 0, lasts, at: mesh.position, turn: mesh.quaternion.copy(turn), speed, spin: new Vector3(kick(18), kick(18), kick(18)), state: 'flying' });
		mesh.position.copy(off.applyQuaternion(turn).add(middle));
		if (this.loose.length > MOST) this.drop(0);
	}

	private drop(i: number): void {
		const [{ mesh }] = this.loose.splice(i, 1);
		mesh.removeFromParent();
		mesh.geometry.dispose();
	}

	/** Lets what lay on something that is gone fall. */
	stir(): void {
		for (const b of this.loose) if (b.state === 'lying' && b.age < b.lasts) b.state = 'flying';
	}

	update(dt: number): void {
		for (let i = this.loose.length - 1; i >= 0; i--) {
			const b = this.loose[i];
			b.age += dt;
			if (b.state !== 'lying') tumble(b, b.half, 0.003, dt, this.level);
			else if (b.age > b.lasts) b.at.y -= (dt / SINKS) * 0.12;
			if (b.age > b.lasts + SINKS) this.drop(i);
		}
	}
}
