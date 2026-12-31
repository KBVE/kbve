/** Riding the saddled horse, with the speeds, turning and leans of the template's own BP_Horse. */
import type { Vector3 } from 'three';
import type { Gait } from './horse';

/** How fast each gait goes, in metres a second, from BP_Horse's walking, trotting, cantering and galloping speeds. */
export const GAITS = { Walk: 2, Trot: 4, Canter: 6, Gallop: 12 } as const;
/** How quickly it gathers and loses speed, in metres a second squared, and how fast it turns, in radians a second. */
export const GATHERS = 5.12;
/** How quickly it slows for the ground, in metres a second squared. */
const SLOWS = 9;
const TURNS = Math.PI / 2;
/** How far off its head the rider may look and still be followed there, in radians: further is a look round, not a lead. */
const FOLLOWS = (70 * Math.PI) / 180;
/** How far it leans into a turn at a canter and at a gallop, in radians. */
const LEANS = { Canter: (7.5 * Math.PI) / 180, Gallop: (15 * Math.PI) / 180 };
/** How long it can gallop from rested, and how long it takes to rest again, in seconds. */
const WIND = 12;
const RESTS = 8;

export interface Ride {
	/** Its speed along where it faces, backward below 0, in metres a second. */
	speed: number;
	yaw: number;
	/** Breath left for a gallop, 0 to 1, and whether it is blown and will not gallop until rested. */
	wind: number;
	blown: boolean;
	/** How far it leans into the turn, in radians, to the right above 0. */
	lean: number;
	/** Whether W walks rather than trots. */
	walks: boolean;
}

export interface Reins {
	/** Forward above 0, back below. */
	ahead: number;
	spurs: boolean;
	/** Which way the rider looks, in the same turns as the horse's yaw. */
	looks: number;
	/** A turn asked for outright, right above 0, as A and D ask it. */
	steer?: number;
	/** The fastest the ground lets it go, in metres a second. */
	most?: number;
}

export const mounted = (yaw: number): Ride => ({ speed: 0, yaw, wind: 1, blown: false, lean: 0, walks: false });

/** The gait whose clip goes nearest its speed. */
export function gait(speed: number): Gait {
	const s = Math.abs(speed);
	if (s < 0.3) return 'Idle';
	if (s < (GAITS.Walk + GAITS.Trot) / 2) return 'Walk';
	if (s < (GAITS.Trot + GAITS.Canter) / 2) return 'Trot';
	if (s < (GAITS.Canter + GAITS.Gallop) / 2) return 'Canter';
	return 'Gallop';
}

/** One step of riding: it gathers toward the pace asked of it, turns as it is steered or, going on, toward where the rider looks, and tires at a gallop. Returns how far it turned. */
export function ride(r: Ride, dt: number, { ahead, spurs, looks, steer = 0, most: fastest = Infinity }: Reins): number {
	const galloping = spurs && ahead > 0 && !r.blown;
	const want = ahead > 0 ? (galloping ? GAITS.Gallop : r.blown && spurs ? GAITS.Canter : r.walks ? GAITS.Walk : GAITS.Trot) : ahead < 0 ? -GAITS.Walk * 0.6 : 0;
	const to = Math.max(-fastest, Math.min(fastest, want));
	r.speed += Math.max(-(Math.abs(r.speed) > fastest ? SLOWS : GATHERS) * dt, Math.min(GATHERS * dt, to - r.speed));
	const g = gait(r.speed);
	r.wind = g === 'Gallop' ? Math.max(0, r.wind - dt / WIND) : Math.min(1, r.wind + dt / RESTS);
	if (r.wind === 0) r.blown = true;
	if (r.wind > 0.5) r.blown = false;
	// It turns faster the slower it goes, and on the spot only slowly.
	const look = Math.atan2(Math.sin(looks - r.yaw), Math.cos(looks - r.yaw));
	const off = steer ? -steer * Math.PI : ahead > 0 && Math.abs(look) < FOLLOWS ? look : 0;
	const rate = TURNS * (Math.abs(r.speed) < 0.3 ? 0.5 : 1);
	const turn = Math.max(-rate * dt, Math.min(rate * dt, off));
	r.yaw += turn;
	const most = g === 'Gallop' ? LEANS.Gallop : g === 'Canter' ? LEANS.Canter : 0;
	const lean = Math.max(-most, Math.min(most, (turn / (dt || 1) / TURNS) * most * Math.sign(r.speed)));
	r.lean += (lean - r.lean) * (1 - Math.exp(-dt * 5));
	return turn;
}

/** How long getting on and getting off take, in seconds. */
export const CLIMBS = 1.1;
export const ALIGHTS = 0.9;

const ease = (t: number) => t * t * (3 - 2 * t);

/** Where something is `t` of the way along stops given as [when, where], eased from each to the next. Writes into `to`. */
export function along(t: number, stops: readonly (readonly [number, Vector3])[], to: Vector3): Vector3 {
	const i = Math.max(1, stops.findIndex(([when]) => when > t));
	if (t >= stops[stops.length - 1][0]) return to.copy(stops[stops.length - 1][1]);
	const [[a, from], [b, into]] = [stops[i - 1], stops[i]];
	return to.copy(from).lerp(into, ease(Math.min(1, Math.max(0, (t - a) / (b - a)))));
}
