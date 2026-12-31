import { npcdb } from './rows';
import { GIRTH, TALL } from './foe';
import { Vector3 } from 'three';
import * as room from './room';
import { wading } from './water';

/** What a level tells those who walk it; the room is one, and a dungeon's `footing` another. */
export type Footing = Pick<typeof room, 'ground'> & {
	/** `tall` is the room feet want over them, where a place has things that low; `DUCKS` for one who gets their head down. */
	collide: (at: { x: number; z: number }, r: number, y?: number, tall?: number) => void;
	/** The first face on the way between two points, or null; `sight` goes between bars. */
	struck: (from: Vector3, to: Vector3, sight?: boolean) => room.Face | null;
	/** What is left of a wish to go `dx`, `dz` from `at`, for feet that have the ground's slope against them. */
	climb?: (at: { x: number; y: number; z: number }, dx: number, dz: number) => [dx: number, dz: number];
	/** How deep the water is. */
	wade?: (at: { x: number; z: number }) => number;
	/** How high the ceiling is, if not `HIGH`. */
	roof?: (at: { x: number; z: number; y?: number }, tall?: number) => number;
};

/** The longest piece of a way that is gone at once, shorter than what is thin is thick, in metres; and how far off a wall may put one who only walked into it. */
const PIECE = 0.1;
const THROWN = 0.2;
/** What is put there by one wall and would be moved further than this by the next is wedged between them, in metres. */
const WEDGED = 0.02;
/** Takes `at` by `dx`, `dz` with feet at `y`, held back by what is in the way and never put through it, however far that is in one frame. One who begins within something is put out of it. */
export function creep({ collide }: Pick<Footing, 'collide'>, at: { x: number; z: number }, r: number, y: number, dx: number, dz: number): void {
	const pieces = Math.max(1, Math.ceil(Math.hypot(dx, dz) / PIECE));
	for (let i = 0; i < pieces; i++) {
		const { x, z } = at;
		const [tx, tz] = [x + dx / pieces, z + dz / pieces];
		[at.x, at.z] = [tx, tz];
		collide(at, r, y);
		if (at.x === tx && at.z === tz) continue;
		const again = { x: at.x, z: at.z };
		collide(again, r, y);
		if (Math.hypot(at.x - x, at.z - z) <= THROWN && Math.hypot(again.x - at.x, again.z - at.z) <= WEDGED) continue;
		const from = { x, z };
		collide(from, r, y);
		if (Math.hypot(from.x - x, from.z - z) > WEDGED) continue;
		[at.x, at.z] = [x, z];
		return;
	}
}

/** Where one of two who go with someone stands: a step behind them, on their left or right, or as near it as can be walked to from them. */
export function beside(ground: Footing, at: { x: number; y?: number; z: number }, yaw: number, right: boolean): { x: number; z: number } {
	const way = new Vector3(right ? 0.9 : -0.9, 0, 0.7).applyAxisAngle(new Vector3(0, 1, 0), yaw);
	const to = { x: at.x, z: at.z };
	creep(ground, to, GIRTH, at.y ?? 0, way.x, way.z);
	return to;
}

/** How high one stands who was last at a place, at `y` if that is known: on the nearest floor under that, or on the ground. */
export const stood = (level: Pick<Footing, 'ground'>, at: { x: number; z: number }, y?: unknown): number => level.ground(at, 0, Number.isFinite(y) ? (y as number) : 0);

/** How far under what lay somewhere the floor it lay on is sought: with a step up from there, about as high as it was, in metres. */
const LOW = 0.4;
/** How high the floor is that something lay on. */
export const under = (level: Pick<Footing, 'ground'>, at: { x: number; y?: unknown; z: number }): number => stood(level, at, Number.isFinite(at.y) ? (at.y as number) - LOW : undefined);

/** How far one goes, in metres, and turns, in radians, before the places beside them are looked for anew, and for how long those hold for one who stands still, in seconds: a door may have shut. */
const MOVED = 0.1;
const TURNED = 0.05;
const HOLDS = 0.25;
/** `beside`, for one asked about every frame. */
export function flank(ground: Footing): (at: { x: number; y: number; z: number }, yaw: number, right: boolean, now: number) => { x: number; z: number } {
	const had = [true, false].map(() => ({ x: Infinity, y: 0, z: 0, yaw: 0, by: 0, to: { x: 0, z: 0 } }));
	return (at, yaw, right, now) => {
		const h = had[right ? 1 : 0];
		if (Math.hypot(at.x - h.x, at.y - h.y, at.z - h.z) < MOVED && Math.abs(yaw - h.yaw) < TURNED && now >= h.by - HOLDS && now < h.by) return h.to;
		Object.assign(h, { x: at.x, y: at.y, z: at.z, yaw, by: now + HOLDS, to: beside(ground, at, yaw, right) });
		return h.to;
	};
}

export const EYE = 1.62;
/** A walk covers what the walk clip does, a run what the jog does, in metres a second. */
export const WALK = 2;
export const RUN = npcdb.wayfarer.stats.speed * 0.82;
/** How fast a door, a fixture, a carry or a kick leads the player: brisker than a walk, short of a lunge. */
export const LED = 3.2;
export const GRAVITY = 14;
/** High enough for a small crate, and from there the big one. */
export const LEAP = 5;
/** What one who is shut in leaps with, which gets them 2.5 m up. As the zone has it. */
export const HEAVE = 8.4;
/** How far one is walked each of `WAYS` ways to tell whether they are shut in, and how far one gets who is not, in metres. */
const PRESSES = 0.5;
const BUDGES = 0.4;
const WAYS = 8;
/** How tall one who is shut in is while they leap, in metres: what is low overhead may be all that holds them. */
const DUCKS = 1;
export const RADIUS = 0.3;
/** How far down the ground falls away in a step and feet still stay on it, in metres: a stair. As the zone has it. */
const STAYS = 0.35;
/** How long a press is kept, and how long after a ledge one still counts. */
const GRACE = 0.12;

/** Puts `at` out of a body. One right within another goes any way, so that two players do not go the same. */
export function clears(at: { x: number; z: number }, o: { x: number; z: number; r?: number }): void {
	const [x, z] = [at.x - o.x, at.z - o.z];
	const far = Math.hypot(x, z);
	const gap = RADIUS + (o.r ?? GIRTH);
	if (far >= gap) return;
	const way = far > 1e-6 ? Math.atan2(x, z) : Math.random() * Math.PI * 2;
	[at.x, at.z] = [o.x + Math.sin(way) * gap, o.z + Math.cos(way) * gap];
}

/** The player's feet. */
export class Walker {
	y = 0;
	rise = 0;
	grounded = true;
	/** How hard the last step landed, in metres a second; 0 on any other. */
	landed = 0;
	private asked = 0;
	/** Steps them in place of `step`, where the ground is shared, and returns whether it did. */
	leads: ((dt: number, dx: number, dz: number, jumps: boolean) => boolean) | null = null;
	private off = 0;
	private ducks = false;

	constructor(
		public x: number,
		public z: number,
		/** What they walk on. */
		public level: Footing = room,
	) {}

	jump(): void {
		this.asked = GRACE;
	}

	/** How high feet get under what is overhead. */
	private most(): number {
		return this.ducks ? (this.level.roof?.(this, DUCKS) ?? room.HIGH) - DUCKS : (this.level.roof?.(this) ?? room.HIGH) - 0.2 - EYE;
	}

	/** Whether no way leads off from here, on foot or from the top of a leap. */
	private shut(): boolean {
		for (const y of [this.y, Math.min(this.y + LEAP ** 2 / (2 * GRAVITY), this.most())])
			for (let way = 0; way < WAYS; way++) {
				const to = { x: this.x, z: this.z };
				const turn = (way * 2 * Math.PI) / WAYS;
				creep(this.level, to, RADIUS, y, Math.sin(turn) * PRESSES, Math.cos(turn) * PRESSES);
				if (Math.hypot(to.x - this.x, to.z - this.z) >= BUDGES) return false;
			}
		return true;
	}

	/** `dx`, `dz` is the way to go, at most 1 long, which is a run; `others` the bodies in the way. */
	step(dt: number, dx: number, dz: number, others: { x: number; y: number; z: number; r?: number }[] = []): void {
		if (this.leads?.(dt, dx, dz, this.asked > 0)) return void (this.asked -= dt);
		const pace = RUN * (this.grounded ? wading(this.level.wade?.(this) ?? 0) : 1);
		const [ax, az] = this.level.climb?.(this, dx, dz) ?? [dx, dz];
		this.x += ax * pace * dt;
		this.z += az * pace * dt;
		for (const o of others) {
			if (this.y <= o.y + TALL) clears(this, o);
		}
		this.level.collide(this, RADIUS, this.y, this.ducks ? DUCKS : undefined);
		this.landed = 0;
		this.off = this.grounded ? 0 : this.off + dt;
		if (this.asked > 0 && this.off < GRACE) {
			this.ducks = this.shut();
			this.rise = this.ducks ? HEAVE : LEAP;
			this.grounded = false;
			this.off = GRACE;
			this.asked = 0;
		}
		this.asked -= dt;
		const floor = this.level.ground(this, RADIUS, this.y);
		if (this.grounded && this.y <= floor + STAYS) {
			this.y = floor;
			return;
		}
		this.grounded = false;
		this.y += this.rise * dt - (GRAVITY * dt * dt) / 2;
		this.rise -= GRAVITY * dt;
		const most = this.most();
		if (this.y > most) [this.y, this.rise] = [most, Math.min(0, this.rise)];
		if (this.y > floor) return;
		this.landed = -this.rise;
		this.y = floor;
		this.rise = 0;
		this.grounded = true;
		this.ducks = false;
	}
}
