import { npcdb } from './rows';

const BARE: number = npcdb.wayfarer.stats.max_hp;
/** How long the dark lasts after a death, in seconds, and how long nothing hurts on coming back. */
export const DARK = 1.6;
const SPARED = 2;

/** How far from a whole number health is written down: a 32-bit float holds it exactly, and no page shows it. */
const OFF = 1 / 64;
/** Health as a save and the zone are to have it: never whole, as saves from before traits have a full one, so that `resumes` can tell them apart. */
export function written({ most, now }: Pick<Life, 'most' | 'now'>): number {
	const n = Math.round(now);
	return n > 0 && Math.abs(now - n) < OFF ? n + (now < most ? -OFF : OFF) : now;
}

/** What a spell keeps off the player for a while. */
export interface Ward {
	/** For how much longer it holds, in seconds. */
	left: number;
	/** Gives what is left of so much harm. One that is broken by it sets `left` to 0. */
	softens(harm: number): number;
	/** How much of it is left to be shown, 0 to 1. */
	share?(): number;
	/** The worst venom it keeps from taking hold, by the health that takes in all. */
	readonly venom?: number;
}

/** The player's health. */
export class Life {
	most = BARE;
	now = this.most;
	/** Seconds since the last hurt, and until anything can hurt again. */
	since = Infinity;
	/** How much harm was ever done to them. */
	taken = 0;
	private spared = 0;
	/** Whether they are rolling out of the way of whatever would hurt them. */
	slips = false;
	/** What keeps harm off, by the spell it is of. */
	readonly wards = new Map<string, Ward>();
	/** How long the player has been dead, or null. */
	dead: number | null = null;

	/** Returns whether it did any harm. */
	hurt(harm: number): boolean {
		if (harm <= 0 || this.dead !== null || this.slips || this.spared > 0) return false;
		for (const w of this.wards.values()) if (w.left > 0) harm = w.softens(harm);
		if (harm <= 0) return false;
		this.now = Math.max(0, this.now - harm);
		this.taken += harm;
		this.since = 0;
		if (!this.now) {
			this.dead = 0;
			this.wards.clear();
		}
		return true;
	}

	/** Whether venom that works `left` seconds and takes `much` in each is kept from taking hold. */
	shuns({ much, left }: { much: number; left: number }): boolean {
		return [...this.wards.values()].some((w) => w.left > 0 && much * left <= (w.venom ?? 0));
	}

	/** Gives back health, unless none is missing. */
	heal(much: number): boolean {
		if (this.dead !== null || this.now === this.most || much <= 0) return false;
		this.now = Math.min(this.most, this.now + much);
		return true;
	}

	/** Lets the time of what keeps harm off run. */
	fades(dt: number): void {
		for (const [of, w] of this.wards) if ((w.left -= dt) <= 0) this.wards.delete(of);
	}

	/** Has room for `more` health than someone bare has. */
	bolster(more: number): void {
		this.most = BARE + more;
		this.now = Math.min(this.now, this.most);
	}

	/** Goes on with the health of a save, `worn` being what their things add. One from before traits that was full then is full now. */
	resumes(health: number, worn: number): void {
		this.now = Number.isInteger(health) && health >= BARE + worn ? this.most : Math.min(this.most, health);
	}

	/** Returns true on the one frame the player comes back. */
	update(dt: number): boolean {
		this.since += dt;
		this.spared = Math.max(0, this.spared - dt);
		if (this.dead === null) return false;
		this.dead += dt;
		if (this.dead < DARK) return false;
		this.dead = null;
		this.now = this.most;
		this.since = Infinity;
		this.spared = SPARED;
		return true;
	}
}
