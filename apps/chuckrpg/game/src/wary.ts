import { Vector3 } from 'three';
import type { Spot } from './dungeon';

/** A fire on the floor by a wall: `out` is the way from that wall. */
export interface Blaze {
	readonly at: Spot;
	readonly out: Spot;
}

/** How far from the middle of one its feet do not burn, and from how far beyond that someone turns aside, in metres. */
export const CLEAR = 0.8;
const AHEAD = 0.9;
/** How many in ten do not see one, and how long they are in it until they do, in seconds. */
const FALLS = 0.25;
const FEELS = 0.5;
/** How straight at one from the open side is no way round it. */
const HEAD_ON = 0.93;

/** Keeps those who walk out of fires, but for some who do not look where they go. */
export class Wary {
	/** For each who has met a fire, how much longer it does not see it, in seconds in it. */
	private readonly met = new WeakMap<object, WeakMap<Blaze, number>>();

	constructor(
		private readonly fires: () => readonly Blaze[],
		private readonly random: () => number = Math.random,
		private readonly free: (from: Spot, to: Spot) => boolean = () => true,
	) {}

	/** Whether a fire is over a place. */
	burns({ x, z }: Spot): boolean {
		return this.fires().some(({ at }) => Math.hypot(x - at.x, z - at.z) < CLEAR);
	}

	/** Which way `who`, at `from`, goes rather than `way`: out of a fire, round it, or nowhere until it is out. */
	step(who: object, dt: number, from: Spot, way: Vector3 | null): Vector3 | null {
		const on = way?.clone().normalize() ?? null;
		const near = this.fires().filter(({ at }) => Math.hypot(from.x - at.x, from.z - at.z) < CLEAR + AHEAD);
		const seen = near.filter((f) => this.enters(f, from, on) && this.sees(who, dt, f, from));
		if (!seen.length) return way;
		const leaves = seen.filter(({ at }) => Math.hypot(from.x - at.x, from.z - at.z) < CLEAR);
		if (leaves.length) {
			const to = new Vector3();
			for (const { at, out } of leaves) to.add(new Vector3(from.x - at.x, 0, from.z - at.z).normalize()).add(new Vector3(out.x, 0, out.z).multiplyScalar(0.6));
			return to.lengthSq() > 1e-6 ? to.normalize() : way;
		}
		const ways = seen.flatMap((f) => this.round(f, from, on!));
		const good = ways.filter(({ to }) => seen.every((f) => !this.enters(f, from, to)) && this.free(from, { x: from.x + to.x * 0.5, z: from.z + to.z * 0.5 }));
		return good.sort((a, b) => b.worth - a.worth)[0]?.to ?? null;
	}

	/** Whether someone is in a fire and not on their way out, or about to walk into it. */
	private enters({ at }: Blaze, from: Spot, way: Vector3 | null): boolean {
		const [x, z] = [at.x - from.x, at.z - from.z];
		const far = Math.hypot(x, z);
		const along = way ? x * way.x + z * way.z : 0;
		if (far < CLEAR) return !way || along > -far * 0.5;
		return along > 0 && Math.abs(x * way!.z - z * way!.x) < CLEAR;
	}

	private sees(who: object, dt: number, f: Blaze, { x, z }: Spot): boolean {
		let met = this.met.get(who);
		if (!met) this.met.set(who, (met = new WeakMap()));
		const left = met.get(f) ?? (this.random() < FALLS ? FEELS : 0);
		met.set(f, Math.hypot(x - f.at.x, z - f.at.z) < CLEAR ? left - dt : left);
		return left <= 0;
	}

	/** The two ways past one, and how good each is: rather by the open side than by the wall. */
	private round({ at, out }: Blaze, from: Spot, way: Vector3): { to: Vector3; worth: number }[] {
		const [x, z] = [at.x - from.x, at.z - from.z];
		const far = Math.hypot(x, z);
		if (-(x * out.x + z * out.z) / far > HEAD_ON && (x * way.x + z * way.z) / far > HEAD_ON) return [];
		const turn = Math.asin(Math.min(1, (CLEAR + 0.02) / far));
		return [turn, -turn].map((a) => {
			const to = new Vector3((x * Math.cos(a) + z * Math.sin(a)) / far, 0, (z * Math.cos(a) - x * Math.sin(a)) / far);
			return { to, worth: to.dot(way) + to.x * out.x + to.z * out.z };
		});
	}
}
