import { Vector3 } from 'three';
import type { Game } from './game';
import { meets } from './strike';

/** Where something thrown came down, and on whom or what. */
export interface Landed {
	at: Vector3;
	way: Vector3;
	much: number;
	normal: Vector3;
	/** A little off what it met, where light and smoke have room. */
	middle: Vector3;
	met: ReturnType<typeof meets>;
	wall: ReturnType<Game['ground']['struck']>;
}

/** Whatever is thrown and goes straight on until it meets someone, a wall or its end. */
export class Flight {
	/** What flies now, and how far it has gone, in metres. */
	now: { at: Vector3; way: Vector3; gone: number; much: number; /** How fast, and how fast it falls faster, for one that is lobbed. */ lob: { fast: number; falls: number } | null } | null = null;

	/** `fast` is in metres a second, and `range` and the radius `r` in metres. */
	constructor(
		private readonly game: Game,
		private readonly fast: number,
		private readonly range: number,
		private readonly r: number,
	) {}

	throws(from: Vector3, way: Vector3, much = 1, lob: { fast: number; falls: number } | null = null): void {
		this.now = { at: from.clone(), way: way.clone().normalize(), gone: 0, much, lob: lob && { ...lob } };
	}

	/** Has it fly on, and says where it landed if it did. */
	update(dt: number): Landed | null {
		if (!this.now) return null;
		const { at, way, much, lob } = this.now;
		if (lob) {
			way.multiplyScalar(lob.fast).y -= lob.falls * dt;
			lob.fast = way.length();
			way.normalize();
		}
		const fast = lob?.fast ?? this.fast;
		const to = at.clone().addScaledVector(way, fast * dt);
		const wall = this.game.ground.struck(at, to);
		const met = meets(this.game, at, wall?.at ?? to, this.r * much);
		this.now.gone += fast * dt;
		if (!met && !wall && this.now.gone <= this.range) {
			at.copy(to);
			return null;
		}
		this.now = null;
		const on = (met?.on.at ?? wall?.at ?? to).clone();
		const normal = (met || !wall ? way.clone().negate() : wall.normal).clone();
		return { at: on, way, much, normal, middle: on.clone().addScaledVector(normal, 0.25), met, wall };
	}
}
