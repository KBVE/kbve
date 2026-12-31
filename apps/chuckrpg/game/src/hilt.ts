/** How long a blade takes to be as hot as it gets over a torch, and to cool again, in seconds. */
const WARMS = 2.6;
const COOLS = 10;
/** The same for its hilt, which only warms once the blade is hot; and how hot it can still be held, and taken up. */
const SCALDS = 2.4;
const EASES = 4;
const WARNS = 0.35;
export const BEARS = 0.5;
/** What letting go too late costs, at least and at most, in health. */
const BURNS = [1, 3];

/** What a blade as hot as it gets adds to a blow, in sword blows, and how long it sets someone alight, in seconds; and how hot it must be for that. */
export const FIRE = 1;
export const KINDLES = 2.6;
export const LIGHTS = 0.15;
/** What a blow leaves of a blade's heat. */
export const spent = (hot: number): number => (hot > 0.5 ? hot / 2 : 0);

/** How hot a sword is, its blade and its hilt, 0 to 1 each. */
export interface Heat {
	blade: number;
	hilt: number;
}
export const cold = (): Heat => ({ blade: 0, hilt: 0 });

/** Warms or cools a sword for a while, and says whether its hilt has just begun to hurt, or can be held no longer. */
export function temper(heat: Heat, dt: number, over: boolean): 'warns' | 'scalds' | null {
	const was = heat.hilt;
	heat.blade = Math.min(1, Math.max(0, heat.blade + (over ? dt / WARMS : -dt / COOLS)));
	heat.hilt = Math.min(1, Math.max(0, heat.hilt + (over && heat.blade === 1 ? dt / SCALDS : -dt / EASES)));
	if (heat.hilt >= 1 && was < 1) return 'scalds';
	return heat.hilt >= WARNS && was < WARNS ? 'warns' : null;
}

/** What a scalded hand costs someone with `health` left: never the last of it. */
export const scald = (health: number, roll: number): number => Math.max(0, Math.min(health - 1, BURNS[0] + Math.floor(roll * (BURNS[1] - BURNS[0] + 1))));
