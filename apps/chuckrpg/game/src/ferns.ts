import { BufferAttribute, Mesh, Vector3, type BufferGeometry, type Material, type Object3D } from 'three';
import { FERNS, type Litter } from './masonry';
import { BURNS, scene } from './psx';
import { Builder } from './room';

/** How high and how wide one is, in metres. */
export const TALL = 0.3;
export const WIDE = 0.5;
const NEVER = -1;

/** One fern, from the wall it grows by. */
export interface Fern {
	/** The same every time its block is made. */
	id: string;
	at: Vector3;
	turn: number;
	which: number;
	bed: Mesh;
	first: number;
	count: number;
}

const name = ({ x, z }: Vector3) => `${x.toFixed(2)},${z.toFixed(2)}`;

/** The ferns, one mesh a block. Each corner knows its own fern's root and when that was lit, so one that burns is all the shader's work. */
export class Ferns {
	private readonly beds = new Map<Mesh, Fern[]>();
	/** When each that burns or has burnt was lit. It outlasts the block's mesh. */
	private readonly lit = new Map<string, number>();
	private readonly shapes: BufferGeometry[];
	/** One alone, only ever drawn as what is looked at. */
	private readonly lone: Mesh;

	constructor(private readonly material: Material) {
		this.shapes = FERNS.map((f) => f.build());
		this.lone = new Mesh(this.shapes[0], material);
		this.lone.layers.mask = 0;
	}

	/** Those of one block, where `spots` says. */
	plant(spots: Parameters<Litter>[]): Mesh | null {
		if (!spots.length) return null;
		const b = new Builder();
		const all = spots.map(([at, turn, pick]) => {
			const which = Math.floor(pick * FERNS.length);
			b.paste(FERNS[which], at, turn);
			return { id: name(at), at, turn, which };
		});
		const g = b.build();
		const root = new Float32Array(g.getAttribute('position').count * 4);
		const bed = new Mesh(g, this.material);
		let first = 0;
		const ferns = all.map((f): Fern => {
			const count = this.shapes[f.which].getAttribute('position').count;
			for (let i = first; i < first + count; i++) root.set([f.at.x, f.at.y, f.at.z, this.lit.get(f.id) ?? NEVER], i * 4);
			first += count;
			return { ...f, bed, first: first - count, count };
		});
		g.setAttribute('aRoot', new BufferAttribute(root, 4));
		this.beds.set(bed, ferns);
		return bed;
	}

	/** Lets go of a block's. */
	drop(bed: Mesh): void {
		this.beds.delete(bed);
		bed.geometry.dispose();
	}

	/** Those still green whose roots are within `reach` of a place on the floor. */
	near(at: { x: number; z: number }, reach: number): Fern[] {
		return [...this.beds.values()].flat().filter((f) => Math.hypot(f.at.x - at.x, f.at.z - at.z) < reach && !this.lit.has(f.id));
	}

	/** Sets one alight. Returns whether it was green. */
	light(f: Fern): boolean {
		if (this.lit.has(f.id)) return false;
		const now = scene.uNow.value;
		this.lit.set(f.id, now);
		const root = f.bed.geometry.getAttribute('aRoot') as BufferAttribute;
		for (let i = f.first; i < f.first + f.count; i++) root.setW(i, now);
		root.addUpdateRange(f.first * 4, f.count * 4);
		root.needsUpdate = true;
		return true;
	}

	/** How far one has burnt, 0 to 1. */
	burnt({ id }: Fern): number {
		const lit = this.lit.get(id);
		return lit === undefined ? 0 : Math.min(1, (scene.uNow.value - lit) / BURNS);
	}

	/** What one is drawn as by itself, for a line to go round. It has to be in the room. */
	figure(f: Fern): Object3D[] {
		const { lone } = this;
		f.bed.parent?.add(lone);
		lone.geometry = this.shapes[f.which];
		lone.position.copy(f.at);
		lone.rotation.y = f.turn;
		return [lone];
	}
}
