/** The ways out of the way of a blow, as `rolls.glb` names their clips: ahead someone turns to it and rolls, back or aside they leap as they stand. */
export type Dodge = 'roll' | 'leap_back' | 'leap_left' | 'leap_right';

/** How long one takes, in seconds, and the energy it costs. */
export const LONG = 0.95;
export const COSTS = 15;
/** When in it nothing can hurt them, in seconds. */
const SLIPS = [0.06, 0.6];
/** When they slow down, in seconds, and how fast they still go at the end of it, of a run. */
const SLOWS = 0.55;
const LAST = 0.35;

const ease = (t: number) => t * t * (3 - 2 * t);

/** Which it is for a way `off` to the left of where they face, in radians. */
export function toward(off: number): Dodge {
	const round = Math.atan2(Math.sin(off), Math.cos(off));
	if (Math.abs(round) <= Math.PI / 4 + 1e-3) return 'roll';
	if (Math.abs(round) >= (Math.PI * 3) / 4 - 1e-3) return 'leap_back';
	return round > 0 ? 'leap_left' : 'leap_right';
}

/** How fast it goes `t` seconds in, of a run. */
export const pace = (t: number) => 1 - (1 - LAST) * ease(Math.min(1, Math.max(0, (t - SLOWS) / (LONG - SLOWS))));

export const slips = (t: number) => t >= SLIPS[0] && t <= SLIPS[1];

/** How much of the clip is seen `t` seconds in, 0 to 1: it comes on quickly and goes over into standing. */
export const much = (t: number) => ease(Math.min(1, Math.max(0, t / 0.1))) * ease(Math.min(1, Math.max(0, (LONG - t) / 0.22)));
