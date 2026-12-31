import { Vector3 } from 'three';
import type { Glow } from './brands';
import { catalogue } from './catalogue';
import { INN, place, type Post } from './folk';
import { floor } from './valley';

/** The hours the candles are lit at and put out at: they burn all night. */
const DUSK = 18.4;
const DAWN = 5;
/** Where the innkeeper stands at each candle she can walk to, in the inn's own metres, in the order of her round. The rest are up the stairs or behind the counter. */
const ROUND: readonly [id: number, u: number, v: number][] = [
	[232098553, -2.59, -0.28],
	[377379252, -2.66, -3.51],
	[1312248160, 1.01, -3.15],
	[3372112148, 0.92, -0.26],
	[2154127853, 2.8, 3.73],
	[2998289903, 8.47, 0.98],
	[3778250619, 8.43, 0.85],
	[3608221335, 9.1, -2.58],
	[3468621768, 9.1, -4.38],
	[938023646, 5.81, -2.46],
];
/** How long she is at one before its flame comes or goes, and how long is between those she does not walk to, in seconds. */
const CATCHES = 0.8;
const EACH = 0.7;
/** Candles this near each other light as one, in metres; how bright one is beside a torch, and two are. */
const NIGH = 1.3;
const SMALL = [0.62, 0.85];
/** How many of those lights are shown at once, and over how many metres one gives way to the next. */
const SHOWN = 3;
const FADES = 1.2;

export interface Taper {
	/** The foot of its flame. */
	at: Vector3;
	lit: boolean;
	/** Where the innkeeper stands to reach it, if she can. */
	by: Post | null;
}

export const glows = (hours: number): boolean => {
	const hour = ((hours % 24) + 24) % 24;
	return hour >= DUSK || hour < DAWN;
};

/** The inn's candles, and which of them burn. */
export class Tapers {
	readonly all: Taper[];
	private readonly lights: { of: Taper[]; glow: Glow }[] = [];
	private spent = 0;

	constructor() {
		const [stocked] = [...catalogue().values()].filter((s) => s.at === INN);
		const rank = (id: number) => (ROUND.findIndex((r) => r[0] === id) + ROUND.length + 1) % (ROUND.length + 1);
		this.all = [...stocked.things.values()]
			.filter((t) => /^SM_Candle_[AB]$/.test(t.name))
			.sort((a, b) => rank(a.id) - rank(b.id))
			.map(({ id, min, max }) => {
				const on = place(INN, (min[0] + max[0]) / 2, (min[2] + max[2]) / 2);
				const at = new Vector3(on.x, floor(INN) + max[1] - 0.004, on.z);
				const spot = ROUND.find((r) => r[0] === id);
				const stand = spot && place(INN, spot[1], spot[2]);
				return { at, lit: false, by: stand ? { ...stand, yaw: Math.atan2(on.x - stand.x, on.z - stand.z), house: INN, pose: 'stand' } : null };
			});
		for (const t of this.all) {
			const near = this.lights.find(({ of }) => of[0].at.distanceTo(t.at) < NIGH);
			if (near) near.of.push(t);
			else this.lights.push({ of: [t], glow: { at: new Vector3(), lit: 0 } });
		}
		for (const { of, glow } of this.lights) {
			for (const t of of) glow.at.addScaledVector(t.at, 1 / of.length);
			glow.at.y += 0.05;
		}
	}

	/** Has all be as the hour would have them, with nobody seen at it. */
	settle(hours: number): void {
		for (const t of this.all) t.lit = glows(hours);
		this.spent = 0;
	}

	/** How many of them burn, 0 to 1. */
	get much(): number {
		return this.all.filter((t) => t.lit).length / this.all.length;
	}

	/** The next one the innkeeper is to walk to and light or put out, if any. */
	due(hours: number): Taper | null {
		return this.all.find((t) => t.by && t.lit !== glows(hours)) ?? null;
	}

	/** She is at the one that is due. */
	tend(dt: number, hours: number): void {
		const next = this.due(hours);
		if (!next) return;
		this.spent += dt;
		if (this.spent > CATCHES) [next.lit, this.spent] = [!next.lit, 0];
	}

	/** Sees to those out of her way once the rest are done. */
	follow(dt: number, hours: number): void {
		const next = this.all.find((t) => t.lit !== glows(hours));
		if (!next || next.by) return;
		this.spent += dt;
		if (this.spent > EACH) [next.lit, this.spent] = [!next.lit, 0];
	}

	/** The light of those nearest to a place, each fading out before another has its lamp. */
	shine(from: Vector3): Glow[] {
		const far = ({ glow: { at } }: (typeof this.lights)[number]) => Math.hypot(at.x - from.x, (at.y - from.y) * 2, at.z - from.z);
		const burning = this.lights.filter(({ of }) => of.some((t) => t.lit)).map((l) => ({ ...l, far: far(l) })).sort((a, b) => a.far - b.far);
		const last = burning[SHOWN]?.far ?? Infinity;
		return burning.slice(0, SHOWN).map(({ of, glow, far }) => {
			glow.small = SMALL[Math.min(SMALL.length, of.filter((t) => t.lit).length) - 1];
			glow.lit = Math.min(1, (last - far) / FADES);
			return glow;
		});
	}
}
