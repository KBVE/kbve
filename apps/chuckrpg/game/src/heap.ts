import { Bone, BufferAttribute, BufferGeometry, CanvasTexture, Matrix4, Quaternion, Skeleton, SkinnedMesh, Vector3, type Material, type Texture } from 'three';
import { heaviest, lie, pieces } from './bones';
import { dice } from './dungeon';
import { unseen } from './shadow';
import type { Footing } from './walker';
import { sorts } from './sorts';
import { tumble, type Tumbling } from './tumble';

/** How wide a heap is and how wide a few bones lie, from the middle, in metres. */
const WIDE = 0.4;
const FEW = 0.24;
/** The side of the squares by which a heap keeps its height, in metres. */
const SQUARE = 0.02;
/** How many ways heaps lie, and few bones. */
export const HEAPS = 3;
const LITTERS = 6;

/** For how long a heap rattles before it stirs, over how long its bones set off, and how long each is on its way, in seconds. */
const RATTLES = 0.55;
const LEAVES = 1.1;
const FLIES = 0.6;
export const RISES = RATTLES + LEAVES + FLIES + 0.1;

/** How long bones lie where they were thrown, and how long they take to sink away, in seconds. */
const LIES = 40;
const SINKS = 1.5;

const UP = new Vector3(0, 1, 0);

/** A bone by itself, in metres: its middle is at the origin, it is longest along x and thinnest along z, but a skull looks along z with y up. */
interface Part {
	position: Float32Array;
	normal: Float32Array;
	uv: Float32Array;
	half: Vector3;
	joint: number;
	/** From its own axes to the body's. */
	home: Matrix4;
	/** How high up the body it belongs, in metres. */
	high: number;
	skull: boolean;
}

/** Takes a body of nothing but bones apart. */
function apart(geometry: BufferGeometry, { bones, boneInverses }: Skeleton, bind: Matrix4): Part[] {
	const [position, normal, uv, skin, weight] = ['position', 'normal', 'uv', 'skinIndex', 'skinWeight'].map((n) => geometry.getAttribute(n) as BufferAttribute);
	const corners = geometry.index!.array;
	const head = bones.findIndex((b) => b.name === 'head');
	const skull: number[] = [];
	// The teeth and the jaw stay with the skull.
	const all = pieces(position, corners).all.filter((triangles) => heaviest(skin, weight, corners[triangles[0] * 3]) !== head || !skull.push(...triangles));
	return [...all, skull].map((triangles) => {
		const own = triangles.flatMap((t) => [0, 1, 2].map((k) => corners[t * 3 + k]));
		const joint = heaviest(skin, weight, own[0]);
		const rest = new Matrix4().multiplyMatrices(bones[joint].matrixWorld, boneInverses[joint]).multiply(bind);
		const points = own.map((i) => new Vector3().fromBufferAttribute(position, i).applyMatrix4(rest));
		const { middle, turn } = lie(points);
		if (joint === head) turn.identity();
		const back = turn.clone().invert();
		const [lo, hi] = [new Vector3(Infinity, Infinity, Infinity), new Vector3(-Infinity, -Infinity, -Infinity)];
		for (const p of points) {
			p.sub(middle).applyQuaternion(back);
			lo.min(p);
			hi.max(p);
		}
		const off = lo.clone().add(hi).multiplyScalar(0.5);
		middle.add(off.clone().applyQuaternion(turn));
		const ways = own.map((i) => new Vector3().fromBufferAttribute(normal, i).transformDirection(rest).applyQuaternion(back));
		return {
			position: Float32Array.from(points.flatMap((p) => p.sub(off).toArray())),
			normal: Float32Array.from(ways.flatMap((n) => n.toArray())),
			uv: Float32Array.from(own.flatMap((i) => [uv.getX(i), uv.getY(i)])),
			half: hi.sub(lo).multiplyScalar(0.5),
			joint,
			home: rest.invert().multiply(new Matrix4().compose(middle, turn, new Vector3(1, 1, 1))),
			high: middle.y,
			skull: joint === head,
		};
	});
}

/** How bright a texel is, 0 to 255, below which it is the dark between two bones, and from which it is all bone. */
const BETWEEN = [60, 150];
const BONE = [128, 116, 92];

/** The picture for bones that lie apart: their ends are black in `skin`, where others met them. The skull stays as it is. */
export function aired(skin: Texture, geometry: BufferGeometry, { bones }: Skeleton): Texture {
	const image = skin.image as ImageBitmap;
	const canvas = document.createElement('canvas');
	[canvas.width, canvas.height] = [image.width, image.height];
	const g = canvas.getContext('2d')!;
	g.drawImage(image, 0, 0);
	const all = g.getImageData(0, 0, image.width, image.height);
	const { data } = all;
	for (let i = 0; i < data.length; i += 4) {
		const much = Math.min(1, Math.max(0, (Math.max(data[i], data[i + 1], data[i + 2]) - BETWEEN[0]) / (BETWEEN[1] - BETWEEN[0])));
		BONE.forEach((c, k) => (data[i + k] = c + (data[i + k] - c) * much));
	}
	g.putImageData(all, 0, 0);
	const [uv, joint, weight] = ['uv', 'skinIndex', 'skinWeight'].map((n) => geometry.getAttribute(n) as BufferAttribute);
	const head = bones.findIndex((b) => b.name === 'head');
	const corners = geometry.index!.array;
	g.beginPath();
	for (let i = 0; i < corners.length; i += 3) {
		if (heaviest(joint, weight, corners[i]) !== head) continue;
		for (const k of [0, 1, 2]) g[k ? 'lineTo' : 'moveTo'](uv.getX(corners[i + k]) * image.width, (skin.flipY ? 1 - uv.getY(corners[i + k]) : uv.getY(corners[i + k])) * image.height);
		g.closePath();
	}
	g.clip('nonzero');
	g.drawImage(image, 0, 0);
	const made = new CanvasTexture(canvas);
	made.flipY = skin.flipY;
	[made.wrapS, made.wrapT] = [skin.wrapS, skin.wrapT];
	made.userData = { ...skin.userData };
	return made;
}

interface Place {
	at: Vector3;
	turn: Quaternion;
}

/** Lets bones down one on another within `wide` of the origin, big ones first and the skull last. They sink into each other a little, as round things do. */
function settle(parts: Part[], wide: number, roll: (n: number) => number): Place[] {
	const chance = () => roll(4096) / 4096;
	const side = Math.ceil((wide + 0.4) / SQUARE);
	const tops = new Float32Array((side * 2) ** 2);
	const bulk = (p: Part) => (p.skull ? -1 : p.half.x * (0.7 + 0.6 * chance()));
	const order = parts.map((p, i) => ({ p, i, bulk: bulk(p) })).sort((a, b) => b.bulk - a.bulk);
	const places: Place[] = [];
	for (const { p, i } of order) {
		const small = Math.min(1, 0.08 / p.half.x);
		const r = p.skull ? wide * 0.25 : wide * Math.sqrt(chance()) * (0.45 + 0.55 * small);
		const a = chance() * Math.PI * 2;
		const at = new Vector3(Math.cos(a) * r, 0, Math.sin(a) * r);
		const way = chance() * Math.PI * 2;
		const [cos, sin] = [Math.cos(way), Math.sin(way)];
		const under: number[] = [];
		for (let x = -p.half.x; x <= p.half.x + SQUARE; x += SQUARE)
			for (let y = -p.half.y; y <= p.half.y + SQUARE; y += SQUARE) {
				const [u, v] = [at.x + x * cos + y * sin, at.z - x * sin + y * cos].map((c) => Math.floor(c / SQUARE) + side);
				if (u >= 0 && v >= 0 && u < side * 2 && v < side * 2) under.push(v * side * 2 + u);
			}
		const heights = under.map((k) => tops[k]);
		const [most, mean] = [Math.max(0, ...heights), heights.reduce((s, h) => s + h, 0) / Math.max(1, heights.length)];
		const floor = mean * 0.7 + most * 0.3;
		const high = p.skull ? p.half.y * 0.9 : p.half.z;
		at.y = floor + high;
		for (const k of under) tops[k] = Math.max(tops[k], floor + high * 1.2);
		const tilt = Math.min(0.35, floor * 2.5) * (chance() - 0.5);
		const turn = p.skull ? new Quaternion().setFromAxisAngle(new Vector3(0.3, 0, 1).normalize(), 0.5 - chance()) : new Quaternion().setFromAxisAngle(UP, way).multiply(new Quaternion().setFromAxisAngle(new Vector3(0, 0, 1), tilt)).multiply(new Quaternion().setFromAxisAngle(new Vector3(1, 0, 0), -Math.PI / 2));
		places[i] = { at, turn };
	}
	return places;
}

/** Bones lying as `places` has them, as one. */
function laid(parts: Part[], places: Place[]): BufferGeometry {
	const g = new BufferGeometry();
	const p = new Vector3();
	const turned = (of: 'position' | 'normal') => {
		const out = new Float32Array(parts.reduce((n, b) => n + b[of].length, 0));
		let n = 0;
		parts.forEach((b, i) => {
			for (let k = 0; k < b[of].length; k += 3, n += 3) {
				p.fromArray(b[of], k).applyQuaternion(places[i].turn);
				if (of === 'position') p.add(places[i].at);
				p.toArray(out, n);
			}
		});
		return new BufferAttribute(out, 3);
	};
	g.setAttribute('position', turned('position'));
	g.setAttribute('normal', turned('normal'));
	g.setAttribute('uv', new BufferAttribute(Float32Array.from(parts.flatMap((b) => [...b.uv])), 2));
	return g;
}

/** As much of a bone as its shadow needs: two sheets across each other, a little narrower than the box it fills. */
function sheets(part: Part): Part {
	const { x, y, z } = part.half.clone().multiplyScalar(0.8);
	const sheet = (q: number, r: number) => [[-x, -q, -r], [x, -q, -r], [x, q, r], [-x, -q, -r], [x, q, r], [-x, q, r]].flat();
	const position = Float32Array.from([...sheet(y, 0), ...sheet(0, z)]);
	return { ...part, position, normal: position, uv: new Float32Array((position.length / 3) * 2) };
}

/** Bones that each have a joint of their own, all at the origin. */
function jointed(parts: Part[]): BufferGeometry {
	const g = laid(parts, parts.map(() => ({ at: new Vector3(), turn: new Quaternion() })));
	const joints = parts.flatMap((p, i) => Array.from({ length: p.position.length / 3 }, () => [i, 0, 0, 0]).flat());
	g.setAttribute('skinIndex', new BufferAttribute(Uint16Array.from(joints), 4));
	g.setAttribute('skinWeight', new BufferAttribute(Float32Array.from(joints, (_, i) => (i % 4 ? 0 : 1)), 4));
	return g;
}

/** The skeletons' own bones, lying about: some by themselves, and all of one in a heap. */
export class Ossuary {
	readonly heaps: BufferGeometry[];
	/** What throws the shadow of each. */
	readonly shades: BufferGeometry[];
	readonly litter: BufferGeometry[];
	private readonly parts: Part[];
	private readonly places: Place[][];
	/** Every bone with a joint of its own. */
	private readonly loose: BufferGeometry;
	private readonly shade: BufferGeometry;

	constructor(
		geometry: BufferGeometry,
		skeleton: Skeleton,
		bind: Matrix4,
		readonly look: Material,
	) {
		for (const b of skeleton.bones) if (!(b.parent as Bone | null)?.isBone) b.updateWorldMatrix(true, true);
		this.parts = apart(geometry, skeleton, bind);
		const { parts } = this;
		this.places = Array.from({ length: HEAPS }, (_, k) => settle(parts, WIDE, dice(40 + k)));
		this.heaps = this.places.map((places) => laid(parts, places));
		const thin = parts.map(sheets);
		this.shades = this.places.map((places) => laid(thin, places));
		const bodied = parts.filter((p) => !p.skull && p.half.x > 0.03);
		this.litter = Array.from({ length: LITTERS }, (_, k) => {
			const roll = dice(70 + k);
			const few = Array.from({ length: 4 + roll(4) }, () => bodied[roll(bodied.length)]);
			if (k % 3 === 0) few.push(...parts.filter((p) => p.skull));
			return laid(few, settle(few, FEW, roll));
		});
		this.loose = jointed(parts);
		this.shade = jointed(thin);
	}

	/** Heap `which`, lying at `at` and turned by `turn`, about to become `body`. */
	raise(which: number, at: Vector3, turn: number, body: SkinnedMesh): Rising {
		return new Rising(this.parts, this.places[which], this.loose, this.shade, this.look, at, turn, body);
	}

	/** The bones of `fallen`, which lies at `at`, about to become `body`. */
	rouse(fallen: SkinnedMesh, at: Vector3, body: SkinnedMesh): Rising {
		fallen.updateWorldMatrix(true, true);
		for (const b of fallen.skeleton.bones) if (!(b.parent as Bone | null)?.isBone) b.updateWorldMatrix(true, true);
		const places = strewn(this.parts, fallen).map((p) => ({ ...p, at: p.at.sub(at) }));
		return new Rising(this.parts, places, this.loose, this.shade, this.look, at, 0, body);
	}
}

/** Where each bone of a body is in the room. */
function strewn(parts: Part[], { skeleton: { bones, boneInverses }, bindMatrix }: SkinnedMesh): Place[] {
	const to = new Matrix4();
	return parts.map((part) => {
		const [at, turn] = [new Vector3(), new Quaternion()];
		to.multiplyMatrices(bones[part.joint].matrixWorld, boneInverses[part.joint]).multiply(bindMatrix).multiply(part.home).decompose(at, turn, new Vector3());
		return { at, turn };
	});
}

/** A heap pulling itself together: each bone goes to where the body that stands unseen over it has it. */
export class Rising {
	readonly mesh: SkinnedMesh;
	private t = 0;
	/** Once it is struck: each bone by itself, and how big it is. */
	private flung: (Tumbling & { scale: Vector3; half: Vector3 })[] | null = null;
	private readonly bones: Bone[];
	private readonly from: Place[];
	private readonly leaves: number[];

	constructor(
		private readonly parts: Part[],
		places: Place[],
		geometry: BufferGeometry,
		shade: BufferGeometry,
		look: Material,
		readonly at: Vector3,
		turn: number,
		private readonly body: SkinnedMesh,
	) {
		const round = new Quaternion().setFromAxisAngle(UP, turn);
		this.from = places.map((p) => ({ at: p.at.clone().applyQuaternion(round).add(at), turn: round.clone().multiply(p.turn) }));
		const tall = Math.max(...parts.map((p) => p.high));
		// From the feet up, and the skull when all else stands.
		this.leaves = parts.map((p, i) => RATTLES + LEAVES * (p.skull ? 1 : Math.min(0.85, 0.75 * (Math.max(0, p.high) / tall) + 0.1 * ((i * 0.618) % 1))));
		this.bones = parts.map(() => new Bone());
		this.mesh = sorts(new SkinnedMesh(geometry, look));
		const shadow = unseen(sorts(new SkinnedMesh(shade, look)));
		const skeleton = new Skeleton(this.bones, parts.map(() => new Matrix4()));
		for (const m of [this.mesh, shadow]) {
			m.frustumCulled = false;
			m.bind(skeleton, new Matrix4());
		}
		this.mesh.add(shadow);
		this.update(0);
	}

	/** Whether the body stands, or what was thrown about is gone. */
	get done(): boolean {
		return this.t >= (this.flung ? LIES + SINKS : RISES);
	}

	/** Throws its bones about, from a blow at `at` that goes `way`. It will not get up again. */
	burst(at: Vector3, way: Vector3): void {
		const kick = (s: number) => (Math.random() - 0.5) * s;
		this.t = 0;
		this.flung = this.bones.map((b, i) => {
			const [from, turn, scale] = [new Vector3(), new Quaternion(), new Vector3()];
			b.matrixWorld.decompose(from, turn, scale);
			const out = from.clone().sub(at).setY(0);
			const near = Math.max(0.25, 1 - out.length());
			const speed = way.clone().multiplyScalar((1.2 + Math.random() * 1.8) * near).addScaledVector(out.normalize(), 0.5 + Math.random()).add(new Vector3(kick(1), (0.8 + Math.random() * 2) * near, kick(1)));
			return { at: from, turn, scale, speed, spin: new Vector3(kick(16), kick(16), kick(16)), state: 'flying', half: this.parts[i].half };
		});
	}

	/** Lets what lay on something that is gone fall. */
	stir(): void {
		if (this.t < LIES) for (const b of this.flung ?? []) if (b.state === 'lying') b.state = 'flying';
	}

	/** Moves the bones that were thrown about. */
	fall(dt: number, level: Pick<Footing, 'collide' | 'ground'>): void {
		this.t += dt;
		this.flung!.forEach((b, i) => {
			if (b.state !== 'lying') tumble(b, b.half, 0.003, dt, level);
			else if (this.t > LIES) b.at.y -= (dt / SINKS) * 0.2;
			else return;
			this.bones[i].matrixWorld.compose(b.at, b.turn, b.scale);
		});
	}

	/** Runs once the body is posed. */
	update(dt: number): void {
		this.t += dt;
		const { bones, boneInverses } = this.body.skeleton;
		const to = new Matrix4();
		const [there, way, scale, at, turn, shake] = [new Vector3(), new Quaternion(), new Vector3(), new Vector3(), new Quaternion(), new Quaternion()];
		this.parts.forEach((part, i) => {
			const from = this.from[i];
			const go = Math.min(1, Math.max(0, (this.t - this.leaves[i]) / FLIES));
			to.multiplyMatrices(bones[part.joint].matrixWorld, boneInverses[part.joint]).multiply(this.body.bindMatrix).multiply(part.home);
			if (go < 1) {
				to.decompose(there, way, scale);
				const s = go * go * (3 - 2 * go);
				at.copy(from.at).lerp(there, s);
				// Round the middle and up on its way, not straight through the rest.
				const out = Math.sin(Math.PI * s) * 0.22;
				const a = i * 2.4 + s * 3;
				at.x += Math.cos(a) * out;
				at.z += Math.sin(a) * out;
				const rattle = go > 0 ? 0 : Math.min(1, this.t / RATTLES) ** 2;
				at.y += Math.abs(Math.sin(this.t * 47 + i * 1.7)) * 0.012 * rattle;
				turn.copy(from.turn).slerp(way, s).premultiply(shake.setFromAxisAngle(UP, Math.sin(this.t * 61 + i * 2.3) * 0.09 * rattle));
				to.compose(at, turn, scale);
			}
			this.bones[i].matrixWorld.copy(to);
		});
	}

	dispose(): void {
		this.mesh.removeFromParent();
		this.mesh.skeleton.dispose();
	}
}

/** What a heap is drawn as where it lies. */
export type Dead = Pick<Ossuary, 'heaps' | 'shades' | 'litter' | 'look'>;
