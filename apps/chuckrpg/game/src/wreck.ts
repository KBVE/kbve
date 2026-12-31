import { BufferAttribute, BufferGeometry, Matrix4, Mesh, Quaternion, Vector3, type Material, type Object3D } from 'three';
import { Stubs, bits, tall } from './candle';
import type { Game } from './game';
import { parts, smithereens, unframed, type Part } from './parts';
import { Tile } from './room';
import { casts } from './shadow';
import { tumble, type Tumbling } from './tumble';
import type { Footing } from './walker';
import type { Prop, PropKind } from './props';

/** Pieces that can be about at once. Past it, the oldest go. */
export const MOST = 80;
/** Corners a piece may have: as many as a box. */
const CORNERS = 24;
const SIDES = 36;
/** How long one lies, and how long it takes to sink away, in seconds. */
const LIES = 25;
const SINKS = 1.5;
const UP = new Vector3(0, 1, 0);
const V = new Vector3();
const Q = new Quaternion();
const M = new Matrix4();

export interface Piece extends Tumbling {
	part: Part | null;
	age: number;
}

/** What broken things come apart into: boards, iron and shards that fall, lie flat and sink away, all in one draw. */
export class Wreck {
	readonly mesh: Mesh;
	readonly pieces: Piece[] = Array.from({ length: MOST }, () => ({ part: null, at: new Vector3(), turn: new Quaternion(), speed: new Vector3(), spin: new Vector3(), state: 'lying', age: 0 }));
	/** The candles that fell with them. */
	readonly stubs: Stubs;
	private readonly small = new Map<string, Part[]>();
	private next = 0;

	constructor(
		private readonly level: Pick<Footing, 'collide' | 'ground'>,
		material: Material,
		/** What candles are drawn with. */
		wrought = material,
	) {
		this.stubs = new Stubs(level, wrought);
		const g = new BufferGeometry();
		for (const [name, size] of [['position', 3], ['normal', 3], ['uv', 2], ['aAlong', 3], ['aRise', 3]] as const) g.setAttribute(name, new BufferAttribute(new Float32Array(MOST * CORNERS * size), size));
		g.setIndex(new BufferAttribute(new Uint16Array(MOST * SIDES), 1));
		this.mesh = casts(new Mesh(g, material));
		this.mesh.frustumCulled = false;
		this.mesh.visible = false;
	}

	private bits(name: string, make: () => Part[]): Part[] {
		const had = this.small.get(name) ?? make();
		this.small.set(name, had);
		return had;
	}

	/** Breaks up what stood as `was`, struck at `on` by a blow going `way`. */
	scatter(kind: PropKind, was: Object3D, on: Vector3, way: Vector3): void {
		if (kind === 'candle') {
			const long = was.userData.long as number;
			const foot = was.getWorldPosition(new Vector3());
			return this.stubs.scatter(this.bits(`c${long}`, () => bits(long)), foot.setY(foot.y - tall(long)), way);
		}
		if (kind === 'bottle') {
			const which = was.userData.which as number;
			return this.stubs.scatter(this.bits(`b${which}`, () => smithereens(which)), was.getWorldPosition(new Vector3()), way);
		}
		for (const of of kind === 'door' ? was.children : [was]) {
			of.updateWorldMatrix(true, false);
			const turned = of.getWorldQuaternion(new Quaternion());
			const foot = of.getWorldPosition(new Vector3());
			for (const part of kind === 'painting' ? this.bits(`p${was.userData.which}`, () => unframed(was.userData.which)) : parts(kind)) {
				const i = this.next++ % MOST;
				const p = this.pieces[i];
				Object.assign(p, { part, state: 'flying', age: Math.random() * 3 });
				p.at.copy(part.at).applyQuaternion(turned).add(foot);
				p.turn.copy(turned).multiply(Q.setFromAxisAngle(UP, part.turn));
				const near = 1 / (0.6 + p.at.distanceTo(on));
				const out = V.copy(p.at).sub(foot).setY(0).clampLength(0, 1);
				p.speed.copy(out).multiplyScalar(0.8 + Math.random() * 1.4).addScaledVector(way, near * (0.8 + Math.random() * 1.6));
				p.speed.y += 0.5 + Math.random() * 1.6;
				p.spin.set(Math.random() - 0.5, (Math.random() - 0.5) * 0.6, Math.random() - 0.5).multiplyScalar(5 + 9 * near);
				this.lay(i);
			}
		}
	}

	/** What some lay on may be gone. */
	stir(): void {
		this.stubs.stir();
		for (const p of this.pieces) if (p.part && p.state === 'lying' && p.age < LIES) p.state = 'flying';
	}

	update(dt: number): void {
		this.stubs.update(dt);
		let [any, moved] = [false, false];
		this.pieces.forEach((p, i) => {
			if (!p.part) return;
			any = true;
			p.age += dt;
			if (p.state !== 'lying') this.move(p, i, dt);
			else if (p.age > LIES) p.at.y -= (dt / SINKS) * 0.25;
			else return;
			if (p.age > LIES + SINKS) p.part = null;
			this.put(p, i);
			moved = true;
		});
		this.mesh.visible = any;
		if (moved) for (const name of ['position', 'normal', 'aAlong', 'aRise']) this.mesh.geometry.getAttribute(name).needsUpdate = true;
	}

	private move(p: Piece, i: number, dt: number): void {
		// Each lies a hair higher than the last, or those that cross would flicker.
		tumble(p, p.part!.half, 0.002 + (i % 16) * 0.0015, dt, this.level);
	}

	/** Gives a piece its shape. */
	private lay(i: number): void {
		const { shape } = this.pieces[i].part!;
		const g = this.mesh.geometry;
		const uv = g.getAttribute('uv') as BufferAttribute;
		(uv.array as Float32Array).fill(0, i * CORNERS * 2, (i + 1) * CORNERS * 2).set(shape.getAttribute('uv').array, i * CORNERS * 2);
		uv.needsUpdate = true;
		const index = g.index!;
		for (let k = 0; k < SIDES; k++) index.array[i * SIDES + k] = i * CORNERS + (shape.index!.array[k] ?? 0);
		index.needsUpdate = true;
	}

	/** Writes a piece's corners where it is. One that is gone is drawn as nothing. */
	private put({ part, at, turn }: Piece, i: number): void {
		const e = M.makeRotationFromQuaternion(turn).elements;
		for (const name of ['position', 'normal', 'aAlong', 'aRise']) {
			const to = this.mesh.geometry.getAttribute(name).array as Float32Array;
			const first = i * CORNERS * 3;
			if (!part) {
				to.fill(0, first, first + CORNERS * 3);
				continue;
			}
			const from = part.shape.getAttribute(name).array;
			const [X, Y, Z] = name === 'position' ? [at.x, at.y, at.z] : [0, 0, 0];
			for (let k = 0; k < from.length; k += 3) {
				const [x, y, z] = [from[k], from[k + 1], from[k + 2]];
				to[first + k] = e[0] * x + e[4] * y + e[8] * z + X;
				to[first + k + 1] = e[1] * x + e[5] * y + e[9] * z + Y;
				to[first + k + 2] = e[2] * x + e[6] * y + e[10] * z + Z;
			}
		}
	}
}

type TileId = (typeof Tile)[keyof typeof Tile];
/** What chips fly off each. */
const CHIPS: Partial<Record<PropKind, TileId>> = { vase: Tile.clay, jug: Tile.clay, wall: Tile.rock };

/** One blow on a prop at `on`, going `way`, and all that is seen of it. A blade leaves a cut that runs `along`. */
export function batter({ chambers, shards, warren, wreck }: Pick<Game, 'chambers' | 'shards' | 'warren' | 'wreck'>, p: Prop, on: Vector3, way: Vector3, along?: Vector3): void {
	if (warren.warded(p)) return warren.rebuffs(p, on, way);
	const broke = warren.smash(p);
	if (p.kind !== 'candle' && p.kind !== 'bottle') shards.burst(on, way, broke ? 26 : 12, CHIPS[p.kind] ?? Tile.wood);
	if (!broke) return chambers.dent(p, on, way, along);
	for (const q of warren.upon(p)) batter({ chambers, shards, warren, wreck }, q, new Vector3(q.x, q.y! + 0.1, q.z), way);
	const was = chambers.drop(p);
	if (was) wreck.scatter(p.kind, was, on, way);
}
