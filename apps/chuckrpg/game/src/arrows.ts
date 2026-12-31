import { BufferAttribute, BufferGeometry, DynamicDrawUsage, Matrix4, Mesh, Quaternion, Vector3, type Object3D, type ShaderMaterial } from 'three';
import { mergeGeometries } from 'three/examples/jsm/utils/BufferGeometryUtils.js';
import { LONG, SNAPS, arrow } from './bow';
import type { Thing } from './lying';
import type { Tip } from './pack';
import { Loose } from './verlet';
import type { Footing } from './walker';

/** How many there can be about before the oldest goes. */
export const MOST = 48;
/** How fast one leaves a string that is hardly drawn and one that is drawn all the way, in metres a second, and how fast it falls: less than a stone, so that it goes where it is aimed. */
const SPEEDS = [13, 34];
const GRAVITY = 5;
const fast = (pull: number) => SPEEDS[0] + (SPEEDS[1] - SPEEDS[0]) * pull;
/** How far one loosed so hard falls in going `far`, in metres. */
export const drop = (far: number, pull: number) => (GRAVITY * (far / fast(pull)) ** 2) / 2;
/** How deep one goes into what it hits, in metres. */
const DEEP = 0.07;
/** Further off than this one is forgotten, in metres. */
const FAR = 45;
const UP = new Vector3(0, 1, 0);

/** What an arrow is in. */
export interface Held {
	/** What it moves with, if that moves. */
	bone?: Object3D;
	/** Whether it is still there. */
	holds(): boolean;
	/** Whether it can be pulled out. */
	frees?(): boolean;
}

export interface Arrow {
	/** Where its point is, and which way it goes, in metres a second. */
	at: Vector3;
	way: Vector3;
	/** How hard it was loosed, 0 to 1. */
	pull: number;
	/** Who loosed it: a body by its number, or null for the player. */
	by: number | null;
	place: Matrix4;
	/** Where it is in the bone that has it. */
	own: Matrix4 | null;
	held: Held | null;
	body: Loose | null;
	age: number;
	/** Whether only its front half is left. */
	broken: boolean;
	/** What is on its point yet, if anything. */
	tipped: Tip | null;
	/** What it is to the zone, if it is there or on its way there, or is called if the player laid it for themselves alone. */
	of?: Thing;
	pile?: string;
}

/** What an arrow has met between two points, if anything: it stops at `at`, in what `held` says, or falls from it, and is broken as often as `breaks` says, 0 to 1. */
export type Meets = (a: Arrow, from: Vector3, to: Vector3) => { at: Vector3; held: Held | null; breaks?: number } | null;

/** Where an arrow that flies between two points goes into another place, if it does: where and which way it goes there, and whose it is then. */
export type Passes = (from: Vector3, to: Vector3) => { at: Vector3; out: Vector3; turns: (way: Vector3) => Vector3; to: Arrows } | null;

/** Every arrow that has left a string, in one draw. */
export class Arrows {
	readonly mesh: Mesh;
	private readonly all: (Arrow | null)[] = Array.from({ length: MOST }, () => null);
	/** How many there have been, and which of them each was. */
	private count = 0;
	private readonly born: number[] = Array.from({ length: MOST }, () => 0);
	private readonly shape: { position: Float32Array; normal: Float32Array; corners: number };

	constructor(
		material: ShaderMaterial,
		private readonly level: Footing,
		private readonly random: () => number = Math.random,
	) {
		const one = mergeGeometries(arrow(1.35))!;
		const [position, normal, uv] = ['position', 'normal', 'uv'].map((name) => one.getAttribute(name).array as Float32Array);
		this.shape = { position, normal, corners: position.length / 3 };
		const g = new BufferGeometry();
		for (const [name, from, size] of [['position', position, 3], ['normal', normal, 3], ['uv', uv, 2]] as const) {
			const all = new Float32Array(from.length * MOST);
			if (name === 'uv') for (let i = 0; i < MOST; i++) all.set(from, i * from.length);
			g.setAttribute(name, new BufferAttribute(all, size).setUsage(DynamicDrawUsage));
		}
		this.mesh = new Mesh(g, material);
		this.mesh.frustumCulled = false;
	}

	/** The same for another place, which has its own. */
	elsewhere(level: Footing): Arrows {
		return new Arrows(this.mesh.material as ShaderMaterial, level);
	}

	/** Those there are. */
	get list(): Arrow[] {
		return this.all.filter((a) => a !== null);
	}

	/** Looses one with its point at `at`, toward `to`. */
	loose(at: Vector3, to: Vector3, pull: number, by: number | null = null, tipped: Tip | null = null): Arrow {
		const way = to.clone().sub(at).normalize().multiplyScalar(fast(pull));
		return this.put({ at: at.clone(), way, pull, by, place: new Matrix4(), own: null, held: null, body: null, age: 0, broken: false, tipped });
	}

	/** Has one lie where it is, on ground that is `y` high. */
	lay({ x, z }: { x: number; z: number }, broken: boolean, y = 0, of?: Thing, pile?: string): void {
		const round = this.random() * Math.PI * 2;
		const a = this.put({ at: new Vector3(x, y + 0.05, z), way: new Vector3(Math.cos(round), 0, Math.sin(round)), pull: 0, by: null, place: new Matrix4(), own: null, held: null, body: null, age: 0, broken, tipped: null, ...(of && { of }), ...(pile && { pile }) });
		this.fall(a, new Vector3());
	}

	/** Whether the next would take the place of another. */
	get full(): boolean {
		return !this.all.includes(null);
	}

	private put(a: Arrow): Arrow {
		const n = this.full ? this.born.indexOf(Math.min(...this.born)) : this.all.indexOf(null);
		[this.all[n], this.born[n]] = [a, ++this.count];
		this.point(a);
		this.write(n);
		return a;
	}

	/** Whether one can be taken from where it is. */
	frees({ held, body, age }: Arrow): boolean {
		return held ? age > 0.4 && (held.frees?.() ?? true) : !!body && age > 0.6;
	}

	/** Where the middle of what is left of one is. */
	middle(a: Arrow): Vector3 {
		return new Vector3(0, (LONG + (a.broken ? SNAPS : 0)) / 2, 0).applyMatrix4(a.place);
	}

	/** Takes one away. Returns whether it was still there. */
	take(a: Arrow): boolean {
		const n = this.all.indexOf(a);
		if (n < 0) return false;
		this.all[n] = null;
		this.write(n);
		return true;
	}

	private point(a: Arrow): void {
		const along = a.way.clone().normalize();
		a.place.compose(a.at.clone().addScaledVector(along, -LONG), new Quaternion().setFromUnitVectors(UP, along), new Vector3(1, 1, 1));
	}

	private write(n: number): void {
		const a = this.all[n];
		const { attributes } = this.mesh.geometry;
		const [position, normal] = [attributes.position, attributes.normal] as BufferAttribute[];
		const { corners } = this.shape;
		const v = new Vector3();
		for (let i = 0; i < corners; i++) {
			v.fromArray(this.shape.position, i * 3);
			if (a?.broken) v.y = Math.max(v.y, SNAPS);
			if (a) v.applyMatrix4(a.place);
			else v.setScalar(0);
			position.setXYZ(n * corners + i, v.x, v.y, v.z);
			if (!a) continue;
			v.fromArray(this.shape.normal, i * 3).transformDirection(a.place);
			normal.setXYZ(n * corners + i, v.x, v.y, v.z);
		}
		for (const b of [position, normal]) {
			b.addUpdateRange(n * corners * 3, corners * 3);
			b.needsUpdate = true;
		}
	}

	/** Has one fall from where it is, going `way`. */
	private fall(a: Arrow, way: Vector3): void {
		const ends = [LONG, a.broken ? SNAPS : 0].map((y) => ({ at: new Vector3(0, y, 0).applyMatrix4(a.place), r: 0.012 }));
		a.held = a.own = null;
		a.age = 0;
		// Its point is the heavier end.
		a.body = new Loose(ends, [{ a: 0, b: 1 }], [way.clone(), way.clone().multiplyScalar(0.5).add(new Vector3(0, 0.6, 0))], this.level);
	}

	private stick(a: Arrow, at: Vector3, held: Held): void {
		a.at.copy(at).addScaledVector(a.way.clone().normalize(), DEEP);
		this.point(a);
		a.held = held;
		a.age = 0;
		if (held.bone) a.own = held.bone.matrixWorld.clone().invert().multiply(a.place);
	}

	/** Whether it was moved. */
	private move(a: Arrow, dt: number, meets: Meets, passes?: Passes): boolean {
		if (a.held && !a.held.holds()) this.fall(a, new Vector3());
		if (a.held) {
			if (!a.own) return false;
			a.place.multiplyMatrices(a.held.bone!.matrixWorld, a.own);
			return true;
		}
		if (a.body) {
			if (a.body.still) return false;
			a.body.update(dt);
			const [point, nock] = a.body.points;
			a.at.copy(point.at);
			a.way.subVectors(point.at, nock.at);
			this.point(a);
			return true;
		}
		const from = a.at.clone();
		a.way.y -= GRAVITY * dt;
		a.at.addScaledVector(a.way, dt);
		const pass = passes?.(from, a.at);
		const met = meets(a, from, pass?.at ?? a.at);
		if (pass && !met) {
			this.take(a);
			pass.to.put({ ...a, at: pass.out.clone(), way: pass.turns(a.way), place: new Matrix4() });
			return true;
		}
		if (met) a.tipped = null;
		if (met && this.random() < (met.breaks ?? 0)) a.broken = true;
		if (met?.held) this.stick(a, met.at, met.held);
		else {
			if (met) a.at.copy(met.at).addScaledVector(a.way.clone().normalize(), -0.03);
			this.point(a);
			if (met) this.fall(a, a.way.clone().multiplyScalar(-0.06));
		}
		return true;
	}

	/** Moves them all, and forgets those that are too far from `who`. */
	update(dt: number, meets: Meets, who: { x: number; z: number } | null, passes?: Passes): void {
		this.all.forEach((a, n) => {
			if (!a) return;
			a.age += dt;
			const moved = dt > 0 && this.move(a, dt, meets, passes);
			if (!this.all[n]) return;
			const far = who && !a.of?.heap ? Math.hypot(a.at.x - who.x, a.at.z - who.z) : 0;
			if (far > FAR || a.at.y < -9) this.all[n] = null;
			if (moved || !this.all[n]) this.write(n);
		});
		this.mesh.visible = this.all.some((a) => a);
	}

	/** Moves one `by`, unless what it is in does. */
	shift(a: Arrow, by: Vector3): void {
		if (a.own) return;
		a.at.add(by);
		a.place.premultiply(new Matrix4().makeTranslation(by));
		a.body?.shift(by);
		this.write(this.all.indexOf(a));
	}

	/** What they lay on may be gone. */
	stir(): void {
		for (const a of this.list) a.body?.wake();
	}
}
