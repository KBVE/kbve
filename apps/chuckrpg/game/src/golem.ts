import { AnimationClip, AnimationMixer, Bone, BufferAttribute, Group, Matrix4, Mesh, Object3D, Quaternion, Skeleton, SkinnedMesh, Sphere, Vector3, type AnimationAction, type BufferGeometry, type ShaderMaterial } from 'three';
import { dice } from './dungeon';
import type { Figures } from './figures';
import { surface } from './psx';
import { Builder, Tile } from './room';
import { casts } from './shadow';
import { LANDS as MEETS, moment, style, type Blow } from './swing';

/** How tall one stands, and how wide it is on the floor, in metres. */
export const TALL = 1.1;
export const GIRTH = 0.32;
/** How far under the floor it begins. */
const DEEP = 1.3;
/** How long its legs are next to a man's, and how fast a man's walk and jog go, in metres a second. */
const LEGS = 0.45;
const WALK = 2.04;
/** How fast its pieces come down, and how long the heap of them lies and then sinks, in seconds. */
const FALLS = 9.8;
const LIES = 5;
const SINKS = 1.2;
/** When in a blow the fist comes down on what is before it, 0 to 1. */
export const LANDS = 0.56;

const ease = (t: number) => t * t * (3 - 2 * t);
const clamp = (t: number) => Math.min(1, Math.max(0, t));
const span = (t: number, from: number, to: number) => ease(clamp((t - from) / (to - from)));

/** One of its stones: a block knocked about with its edges broken off, `w` by `h` by `d` metres, about `at`. */
export function block(b: Builder, roll: (n: number) => number, tile: (typeof Tile)[keyof typeof Tile], [x, y, z]: number[], [w, h, d]: number[], rough = 0.13): Builder {
	const off = (s: number) => 1 - (roll(1000) / 1000) * rough * 2 * (0.12 / Math.max(0.12, s) + 0.5);
	const c = [0, 1, 2, 3, 4, 5, 6, 7].map((i) => new Vector3(x + (i & 1 ? 0.5 : -0.5) * w * off(w), y + (i & 2 ? 0.5 : -0.5) * h * off(h), z + (i & 4 ? 0.5 : -0.5) * d * off(d)));
	const middle = new Vector3(x, y, z);
	const broken = c.map(() => Math.min(w, h, d) * (0.1 + roll(100) / 700));
	/** Corner `i` as the faces across `axis` have it: in from the other two. */
	const corner = (i: number, axis: number) => [0, 1, 2].reduce((p, k) => (k === axis ? p : p.addScaledVector(c[i ^ (1 << k)].clone().sub(c[i]).normalize(), broken[i])), c[i].clone());
	const face = (points: Vector3[]) => {
		const out = points.reduce((sum, p) => sum.add(p), new Vector3()).divideScalar(points.length).sub(middle);
		const u = points[1].clone().sub(points[0]).normalize();
		const v = points[2].clone().sub(points[0]).addScaledVector(u, -points[2].clone().sub(points[0]).dot(u)).normalize();
		// Each face has its own bit of the wall it came out of.
		const from = points[0].clone().addScaledVector(u, -roll(100) / 90).addScaledVector(v, -roll(100) / 90);
		for (let i = 2; i < points.length; i++) b.face([points[0], points[i - 1], points[i]], out, from, u.clone().multiplyScalar(2.4), v.clone().multiplyScalar(2.4), tile);
	};
	for (const axis of [0, 1, 2]) {
		const [p, q, a] = [1 << ((axis + 1) % 3), 1 << ((axis + 2) % 3), 1 << axis];
		for (const i of [0, a]) face([i, i | p, i | p | q, i | q].map((k) => corner(k, axis)));
		for (const i of [0, p, q, p | q]) face([corner(i, (axis + 1) % 3), corner(i | a, (axis + 1) % 3), corner(i | a, (axis + 2) % 3), corner(i, (axis + 2) % 3)]);
	}
	for (let i = 0; i < 8; i++) face([0, 1, 2].map((axis) => corner(i, axis)));
	return b;
}

/** How long its bones are next to a man's, by the joint at the end of each. */
const LONG: [RegExp, number][] = [[/^pelvis|calf|foot|ball/, LEGS], [/thigh/, 1.2], [/spine/, 0.86], [/neck|head/, 0.6], [/clavicle/, 1], [/upperarm/, 1.75], [/lowerarm|hand/, 0.92], [/metacarpal|thumb_01/, 2.1], [/_01_/, 1.6], [/./, 1.55]];
const long = (name: string) => LONG.find(([of]) => of.test(name))![1];

/** How far each joint of a fist and of its thumb bends, knuckle first, in radians, and how much of that its hands are shut at rest. */
const SHUTS = [1.15, 1.35, 0.7];
const THUMB = [0.2, 0.5, 0.6];
const LOOSE = 0.3;
const FINGERS = ['index', 'middle', 'ring', 'pinky'];
/** The stones of its hands: a knuckle and two joints to each finger. */
const FISTS = Object.fromEntries([...FINGERS.map((f, i) => [f, 0.07 - Math.abs(i - 1) * 0.005] as const), ['thumb', 0.075] as const].flatMap(([f, w]) => [[`${f}_01`, [[[0, -0.03, 0], [w, 0.085, w]]]], [`${f}_02`, [[[0, -0.022, 0], [w * 0.94, 0.07, w * 0.94]]]], [`${f}_03`, [[[0, -0.02, 0], [w * 0.86, 0.068, w * 0.84]]]]]));
/** Its stones, by the bone they are on: the middle of each from that joint, and its size. On a limb y runs back up along the bone, elsewhere up; x is to its left and z ahead, or across a hand and out of its back. */
const STONES: Record<string, number[][][]> = {
	pelvis: [[[0, 0, -0.01], [0.26, 0.17, 0.24]], [[0.13, -0.01, -0.01], [0.12, 0.16, 0.21]], [[-0.13, 0, -0.01], [0.12, 0.17, 0.2]], [[0, -0.06, 0.1], [0.13, 0.15, 0.08]]],
	spine_01: [[[0, 0.045, 0.015], [0.25, 0.1, 0.2]]],
	spine_03: [[[0.07, 0, 0.05], [0.16, 0.13, 0.18]], [[-0.07, 0.005, 0.045], [0.15, 0.12, 0.18]], [[0, 0, -0.07], [0.24, 0.14, 0.14]]],
	spine_04: [[[0.115, 0.1, 0.085], [0.22, 0.21, 0.17]], [[-0.105, 0.135, 0.085], [0.21, 0.14, 0.17]], [[-0.11, 0.025, 0.085], [0.17, 0.1, 0.15]], [[0.17, 0.05, -0.03], [0.14, 0.2, 0.22]], [[-0.17, 0.055, -0.03], [0.14, 0.19, 0.22]], [[0, 0.06, -0.1], [0.25, 0.18, 0.16]]],
	spine_05: [[[0, 0.075, -0.1], [0.28, 0.17, 0.2]], [[0.14, 0.1, -0.03], [0.16, 0.12, 0.2]], [[-0.14, 0.095, -0.03], [0.16, 0.13, 0.2]], [[0.03, 0.17, -0.15], [0.12, 0.13, 0.12]], [[-0.08, 0.15, -0.16], [0.1, 0.1, 0.1]]],
	neck_01: [[[0, 0.03, 0.02], [0.18, 0.16, 0.18]]],
	head: [[[0, 0.07, 0.04], [0.2, 0.17, 0.2]], [[0, 0.115, 0.115], [0.25, 0.07, 0.13]], [[0, -0.015, 0.105], [0.17, 0.075, 0.15]], [[0.1, 0.045, 0.075], [0.06, 0.11, 0.13]], [[-0.1, 0.045, 0.075], [0.06, 0.1, 0.13]], [[0.025, 0.15, 0], [0.15, 0.06, 0.17]]],
	upperarm: [[[0.0, 0.0, 0], [0.22, 0.22, 0.24]], [[0.045, 0.075, 0], [0.2, 0.1, 0.23]], [[0, -0.15, 0], [0.17, 0.24, 0.18]]],
	lowerarm: [[[0, -0.04, 0], [0.16, 0.2, 0.17]]],
	lowerarm_twist_01: [[[0, 0.02, 0], [0.21, 0.23, 0.21]], [[0.07, 0.04, 0.05], [0.12, 0.17, 0.13]]],
	hand: [[[0, -0.07, 0], [0.24, 0.17, 0.13]], [[0, -0.06, 0.06], [0.18, 0.12, 0.06]]],
	...FISTS,
	thigh: [[[0, -0.09, 0], [0.17, 0.19, 0.18]]],
	calf: [[[0, 0.005, 0.045], [0.12, 0.1, 0.09]], [[0, -0.09, 0], [0.15, 0.16, 0.16]]],
	foot: [[[0, 0.025, 0.01], [0.18, 0.12, 0.2]]],
	ball: [[[0.055, 0.025, 0.045], [0.06, 0.075, 0.12]], [[0, 0.027, 0.055], [0.06, 0.08, 0.13]], [[-0.055, 0.024, 0.04], [0.06, 0.07, 0.11]]],
};
/** Which joint a limb's bone runs to, or that it hangs from, if it is the last. */
const RUNS: Record<string, string> = { upperarm: 'lowerarm', lowerarm: 'hand', lowerarm_twist_01: 'hand', hand: 'middle_01', thigh: 'calf', calf: 'foot', ...Object.fromEntries([...FINGERS, 'thumb'].flatMap((f) => [[`${f}_01`, `${f}_02`], [`${f}_02`, `${f}_03`]])) };
const HANGS: Record<string, string> = Object.fromEntries([...FINGERS, 'thumb'].map((f) => [`${f}_03`, `${f}_02`]));
/** What it can be raised out of. */
const MADE = { hewn: Tile.stone, rock: Tile.rock } as const;
export type Made = keyof typeof MADE;

/** Every stone with the bone it is on, right after left. */
const ALL = Object.entries(STONES).flatMap(([on, stones]) => (/^(pelvis|spine|neck|head)/.test(on) ? [on] : [`${on}_l`, `${on}_r`]).flatMap((bone) => stones.map(([at, size]) => ({ bone, at: bone.endsWith('_r') ? [-at[0], at[1], at[2]] : at, size }))));

let shapes: Record<Made, BufferGeometry> | null = null;
/** All its stones as one shape, each about its own middle and moved by a bone of its own. */
const shaped = () =>
	(shapes ??= Object.fromEntries(
		Object.entries(MADE).map(([made, tile]) => {
			const [b, roll, on] = [new Builder(), dice(tile + 40), [] as number[]];
			ALL.forEach(({ size }, i) => {
				block(b, roll, tile, [0, 0, 0], size);
				while (on.length < b.corners) on.push(i);
			});
			const g = b.build();
			g.setAttribute('skinIndex', new BufferAttribute(Uint16Array.from(on.flatMap((i) => [i, 0, 0, 0])), 4));
			g.setAttribute('skinWeight', new BufferAttribute(Float32Array.from(on.flatMap(() => [1, 0, 0, 0])), 4));
			return [made, g];
		}),
	) as Record<Made, BufferGeometry>);

const lean = new WeakMap<AnimationClip, AnimationClip>();
/** A clip of everyone's for its shorter legs. */
function fits(clip: AnimationClip): AnimationClip {
	if (!lean.has(clip)) {
		const tracks = clip.tracks.map((t) => {
			const own = t.clone();
			if (own.name.endsWith('.position')) own.values = own.values.map((v) => v * 0.01 * LEGS);
			return own;
		});
		lean.set(clip, new AnimationClip(clip.name, clip.duration, tracks));
	}
	return lean.get(clip)!;
}

/** What it does: how far it is out of the floor, how far it has walked, in metres, how much of that it does now, and how much of that is at a run, and how far the blow it strikes has got, with which hand; each 0 to 1. */
export interface Stance {
	out: number;
	gone: number;
	walks: number;
	fast: number;
	blow: number | null;
	left: boolean;
	now: number;
}

/** How it gets out of the floor: how high it is, how far each fist is through it, how far each leans on it, how much it heaves itself up, and how far it has got to its feet. */
export function heaves(out: number, now: number): { y: number; first: number; second: number; plants: [number, number]; pushes: number; stands: number } {
	if (out >= 1) return { y: 0, first: 1, second: 1, plants: [1, 1], pushes: 1, stands: 1 };
	const [first, second, pushes, stands] = [span(out, 0.05, 0.16), span(out, 0.2, 0.32), span(out, 0.34, 0.62), span(out, 0.62, 0.96)];
	return { y: -DEEP + 0.42 * first + 0.14 * second + 0.4 * pushes + 0.34 * stands + 0.012 * Math.sin(now * 43) * (1 - stands), first, second, plants: [span(out, 0.3, 0.44), span(out, 0.36, 0.5)], pushes, stands };
}

const UP = new Vector3(0, 1, 0);
const SIDE = new Vector3(1, 0, 0);
const AHEAD = new Vector3(0, 0, 1);

/** The body of a golem: stones on everyone's skeleton, moved by everyone's clips, which come apart. */
export class Golem {
	readonly group = new Group();
	readonly mesh: SkinnedMesh<BufferGeometry, ShaderMaterial>;
	/** What glows: its eyes, and what is in its chest. */
	private readonly eyes: Mesh<BufferGeometry, ShaderMaterial>;
	private readonly heart: Mesh<BufferGeometry, ShaderMaterial>;
	private readonly glow = surface({ tint: 0xffb648, glow: 1 });
	private readonly bones = new Map<string, Bone>();
	/** What carries each stone, the joint that is on, and how it sits there. */
	private readonly stones: { bone: Bone; on: Bone; rest: Matrix4; low: number }[];
	/** How the bones that are bent were before that: the mixer leaves alone what its clips have not moved since. */
	private readonly bent = new Map<Bone, Quaternion>();
	private readonly mixer: AnimationMixer;
	private readonly does: Record<'idle' | 'walk' | 'jog', AnimationAction>;
	private readonly knuckles: { bone: Bone; shut: Quaternion }[];
	private readonly blows: Record<'left' | 'right', { blow: Blow; action: AnimationAction }>;
	private readonly jog: number;
	/** How long it has lain in pieces, in seconds, and how each of them flies. */
	private fell: { t: number; all: { bone: Bone; speed: Vector3; spin: Vector3; floor: number; low: number }[] } | null = null;

	constructor(look: ShaderMaterial, { body, clip }: Pick<Figures, 'body' | 'clip'>) {
		const { group, bones } = this;
		for (const from of body.skeleton.bones) {
			const bone = new Bone();
			bone.name = from.name;
			bone.position.copy(from.position).multiplyScalar(0.01 * long(from.name));
			bone.quaternion.copy(from.quaternion);
			bones.set(from.name, bone);
			(bones.get(from.parent!.name) ?? group).add(bone);
		}
		group.updateMatrixWorld(true);
		const where = (name: string) => new Vector3().setFromMatrixPosition(bones.get(name)!.matrixWorld);
		this.stones = ALL.map(({ bone: name, at, size }) => {
			const [, part, side] = /^(.*?)(_[lr])?$/.exec(name)!;
			const [on, turn] = [bones.get(name)!, new Quaternion()];
			const [from, to] = HANGS[part] ? [HANGS[part], part] : [part, RUNS[part]];
			if (to) {
				const y = where(from + side).sub(where(to + side)).normalize();
				// A hand lies flat across its knuckles, and a leg or an arm keeps its front ahead.
				const x = /hand|_0\d$/.test(part) ? where(`index_01${side}`).sub(where(`pinky_01${side}`)) : SIDE.clone();
				x.addScaledVector(y, -x.dot(y)).normalize();
				turn.setFromRotationMatrix(new Matrix4().makeBasis(x, y, x.clone().cross(y)));
			}
			const sits = new Matrix4().compose(where(name).add(new Vector3(...at).applyQuaternion(turn)), turn, new Vector3(1, 1, 1));
			const bone = new Bone();
			return { bone, on, rest: on.matrixWorld.clone().invert().multiply(sits), low: Math.min(...size) * 0.42 };
		});
		this.knuckles = ['l', 'r'].flatMap((s) => {
			const along = (from: string, to: string) => where(`${to}_${s}`).sub(where(`${from}_${s}`)).normalize();
			const across = along('pinky_01', 'index_01');
			// Its arms hang out from it a little, with the palms in and down.
			if (across.clone().cross(along('hand', 'middle_01')).dot(new Vector3(s === 'l' ? -1 : 1, -1, 0)) < 0) across.negate();
			const thumb = along('thumb_01', 'thumb_02').cross(along('thumb_02', 'thumb_03')).normalize();
			return [...FINGERS, 'thumb'].flatMap((f) => (f === 'thumb' ? THUMB : SHUTS).map((bend, i) => {
				const bone = bones.get(`${f}_0${i + 1}_${s}`)!;
				const axis = (f === 'thumb' ? thumb : across).clone().applyQuaternion(this.turned(bone).invert());
				return { bone, shut: bone.quaternion.clone().multiply(new Quaternion().setFromAxisAngle(axis, bend)) };
			}));
		});
		this.mesh = casts(new SkinnedMesh(shaped().hewn, look));
		this.mends();
		this.mesh.bind(new Skeleton(this.stones.map((s) => s.bone), this.stones.map(() => new Matrix4())), new Matrix4());
		// Wide enough for what flies off it.
		this.mesh.boundingSphere = new Sphere(new Vector3(0, 0.6, 0), 3);
		group.add(this.mesh);

		const glows = (on: string, b: Builder) => {
			const mesh = new Mesh(b.build(), this.glow);
			const bone = bones.get(on)!;
			bone.matrixWorld.clone().invert().multiply(new Matrix4().setPosition(where(on))).decompose(mesh.position, mesh.quaternion, mesh.scale);
			bone.add(mesh);
			return mesh;
		};
		const shard = (b: Builder, points: number[][]) => b.face(points.map((p) => new Vector3(...p)), AHEAD, new Vector3(), SIDE, UP, Tile.stone);
		this.eyes = glows('head', [-0.05, 0.05].reduce((b, x) => shard(b, [[x - 0.024, 0.045, 0.149], [x + 0.024, 0.045, 0.149], [x + 0.022, 0.078, 0.149], [x - 0.022, 0.078, 0.149]]), new Builder()));
		this.heart = glows('spine_04', shard(new Builder(), [[0.006, -0.01, 0.166], [0.024, 0.09, 0.172], [0.004, 0.2, 0.166], [-0.016, 0.08, 0.172]]));

		this.mixer = new AnimationMixer(group);
		const action = (of: AnimationClip) => {
			const a = this.mixer.clipAction(fits(of)).setEffectiveWeight(0).play();
			a.timeScale = 0;
			return a;
		};
		const { bare, jog } = style(clip);
		this.jog = jog!.stride;
		this.does = { idle: action(clip('idle')), walk: action(clip('walk')), jog: action(jog!.clip) };
		const [left, right] = [true, false].map((l) => bare.find((b) => !!b.left === l)!).map((blow) => ({ blow, action: action(blow.clip) }));
		this.blows = { left, right };
		group.visible = false;
	}

	/** Makes it of what it is raised out of. */
	hewn(of: Made): void {
		this.mesh.geometry = shaped()[of];
	}

	get lies(): boolean {
		return this.fell !== null;
	}

	/** Which way a bone is turned in the golem's own space. */
	private turned(bone: Object3D): Quaternion {
		const q = bone.quaternion.clone();
		for (let o = bone.parent!; o !== this.group; o = o.parent!) q.premultiply(o.quaternion);
		return q;
	}

	/** Turns a bone by `q` in the golem's own space. */
	private bends(name: string, q: Quaternion): void {
		const bone = this.bones.get(name)!;
		if (!this.bent.has(bone)) this.bent.set(bone, bone.quaternion.clone());
		const under = this.turned(bone.parent!);
		bone.quaternion.premultiply(under.clone().invert().multiply(q).multiply(under));
	}

	/** Has the bone that ends at joint `to` point `way`, as far as `much`. */
	private aims(name: string, to: string, way: Vector3, much: number): void {
		if (much <= 0) return;
		const is = this.bones.get(to)!.position.clone().applyQuaternion(this.turned(this.bones.get(name)!)).normalize();
		this.bends(name, new Quaternion().slerp(new Quaternion().setFromUnitVectors(is, way.normalize()), much));
	}

	/** Stands it at `at`, turned `yaw`. */
	stand(at: Vector3, yaw: number, { out, gone, walks, fast, blow, left, now }: Stance): void {
		if (this.fell) this.mends();
		const { does, blows, group } = this;
		const { y, first, second, plants, pushes, stands } = heaves(out, now);
		group.visible = out > 0;
		group.position.copy(at).y += y;
		group.rotation.y = yaw;
		const strikes = blow === null ? 0 : span(blow, 0, 0.18) * (1 - span(blow, 0.78, 1));
		const rest = 1 - strikes;
		const holds = (a: AnimationAction, t: number, much: number) => {
			a.time = t % a.getClip().duration;
			a.setEffectiveWeight(much);
		};
		holds(does.idle, now, rest * (1 - walks));
		holds(does.walk, gone / (WALK * LEGS), rest * walks * (1 - fast));
		holds(does.jog, gone / (this.jog * LEGS), rest * walks * fast);
		for (const [hand, { blow: of, action }] of Object.entries(blows)) {
			const much = (hand === 'left') === left ? strikes : 0;
			// Its fist lands later than a man's would.
			holds(action, much ? moment(of, blow! < LANDS ? (blow! / LANDS) * MEETS : MEETS + ((blow! - LANDS) / (1 - LANDS)) * (1 - MEETS)) : 0, much);
		}
		for (const [bone, own] of this.bent) bone.quaternion.copy(own);
		this.bent.clear();
		this.mixer.update(0);
		for (const { bone, shut } of this.knuckles) {
			this.bent.set(bone, bone.quaternion.clone());
			bone.quaternion.slerp(shut, Math.max(LOOSE, strikes, 1 - stands));
		}
		if (stands < 1) {
			// One fist breaks the floor, and the other; it leans on both, and pulls itself out in heaves.
			const stoops = 0.75 * pushes * (1 - stands);
			this.bends('spine_01', new Quaternion().setFromAxisAngle(SIDE, stoops).multiply(new Quaternion().setFromAxisAngle(AHEAD, 0.16 * Math.sin(out * 34) * (1 - stands))));
			this.bends('neck_01', new Quaternion().setFromAxisAngle(SIDE, -stoops));
			for (const [s, k, up, plant] of [['r', -1, first, plants[0]], ['l', 1, second, plants[1]]] as const) {
				const on = up * (1 - stands);
				const shake = 0.06 * Math.sin(now * 9 + k) * (1 - plant);
				this.aims(`upperarm_${s}`, `lowerarm_${s}`, new Vector3(0.1 * k + shake, 1, 0.1).lerp(new Vector3(0.75 * k, -0.25 + 0.2 * (1 - pushes), 0.6), plant), on);
				this.aims(`lowerarm_${s}`, `hand_${s}`, new Vector3(shake, 1, 0.15).lerp(new Vector3(0.12 * k, -1, 0.15), plant), on);
			}
		}
		this.eyes.visible = this.heart.visible = out > 0.5;
	}

	private mends(): void {
		this.fell = null;
		for (const { bone, on, rest } of this.stones) {
			on.add(bone);
			rest.decompose(bone.position, bone.quaternion, bone.scale);
		}
	}

	/** Has it come apart, thrown `way`. `floor` says how high the ground is. */
	crumble(way: Vector3, floor: (at: Vector3) => number): void {
		if (this.fell || !this.group.visible) return;
		this.group.updateWorldMatrix(true, true);
		this.eyes.visible = this.heart.visible = false;
		this.fell = { t: 0, all: [] };
		const any = () => Math.random() - 0.5;
		for (const { bone, low } of this.stones) {
			this.group.attach(bone);
			const at = bone.getWorldPosition(new Vector3());
			this.fell.all.push({ bone, low, speed: new Vector3(any() * 1.6, Math.random() * 1.3, any() * 1.6).addScaledVector(way, 0.6 + Math.random()), spin: new Vector3(any(), any(), any()).multiplyScalar(7), floor: floor(at) });
		}
		// Pieces fly in the room's own axes.
		const yaw = -this.group.rotation.y;
		for (const p of this.fell.all) p.speed.applyAxisAngle(UP, yaw);
	}

	/** Has what fell go on falling, and sink away in the end. */
	update(dt: number): void {
		const { fell, group } = this;
		if (!fell) return;
		fell.t += dt;
		if (fell.t > LIES + SINKS) return void (group.visible = false);
		for (const p of fell.all) {
			const { position, rotation } = p.bone;
			const low = p.floor + p.low - group.position.y;
			if (fell.t > LIES) {
				position.y -= (dt / SINKS) * 0.4;
				continue;
			}
			p.speed.y -= FALLS * dt;
			position.addScaledVector(p.speed, dt);
			for (const [k, a] of (['x', 'y', 'z'] as const).entries()) rotation[a] += p.spin.getComponent(k) * dt;
			if (position.y > low) continue;
			position.y = low;
			p.speed.set(p.speed.x * 0.4, p.speed.y < -1 ? p.speed.y * -0.22 : 0, p.speed.z * 0.4);
			p.spin.multiplyScalar(0.25);
		}
	}

	/** Where its fist is that strikes. */
	fist(left: boolean): Vector3 {
		return this.stones[ALL.findIndex(({ bone }) => bone === (left ? 'hand_l' : 'hand_r'))].bone.getWorldPosition(new Vector3());
	}

	dispose(): void {
		this.mesh.skeleton.dispose();
		for (const { geometry } of [this.eyes, this.heart]) geometry.dispose();
		this.glow.dispose();
	}
}
