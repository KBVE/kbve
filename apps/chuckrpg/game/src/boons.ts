import type { Life } from './health';
import { kind } from './pack';

/** What a timed effect of the rows does here: gives back health, sharpens the blade in hand, or hardens the skin. */
export type Boon = 'regen' | 'sharpened' | 'shielded';
/** How long a turn of the rows' effects is, in seconds. */
const TURN = 10;
const BOONS: readonly string[] = ['regen', 'sharpened', 'shielded'] satisfies Boon[];
/** The health a second one stack of an effect gives back, whose row names no share. */
const HEALS = 0.1;
/** What raw meat costs whoever eats it, in health a second and for how long in seconds. It never kills. */
const SICKENS = { much: 0.4, long: 25 };

export interface Lasting {
	of: Boon;
	much: number;
	/** In seconds. */
	long: number;
}

const known = (of: string | undefined): of is Boon => of !== undefined && BOONS.includes(of);

/** What of an item's effects goes on for a while. Raw meat gives nothing but its food. */
export function lasting(ref: string): Lasting[] {
	const { food, use_effects = [] } = kind(ref);
	const all = [...use_effects, ...(food?.buff_effects ?? [])].flatMap(({ status_effect: of, stacks = 1, turns = 1, percent = 0 }) => (known(of) ? [{ of, much: of === 'regen' ? stacks * HEALS : percent / 100, long: turns * TURN }] : []));
	return food?.regen_per_second && !raw(ref) ? [...all, { of: 'regen', much: food.regen_per_second, long: food.regen_duration ?? 1 }] : all;
}
const does = (ref: string, type: string) => !!kind(ref).use_effects?.some((e) => e.type === type);
/** Whether it clears whatever ails them, and whether it makes them whole. */
export const purges = (ref: string): boolean => does(ref, 'remove_all_negative') || restores(ref);
export const restores = (ref: string): boolean => does(ref, 'full_heal');
/** Whether it is meat that wants cooking. */
export const raw = (ref: string): boolean => ref === 'meat' || ref.startsWith('raw-');

/** What helps the player for a while, and what ails them. */
export class Boons {
	private readonly all = new Map<Boon, Lasting>();
	/** What ails them, by what it is of: health it takes a second, and for how much longer. */
	readonly ails = new Map<string, { much: number; left: number }>();
	/** Health that is owed or due, until it comes to a whole point. */
	private part = 0;

	/** How much of one there is now. */
	much(of: Boon): number {
		return this.all.get(of)?.much ?? 0;
	}

	/** How many times as hard a sword cuts. */
	get edge(): number {
		return 1 + this.much('sharpened');
	}

	/** Whether what an item does for a while would be any help now. */
	helps(ref: string): boolean {
		return (purges(ref) && this.ails.size > 0) || lasting(ref).some((l) => l.of !== 'regen' && this.adds(l));
	}

	private adds({ of, much, long }: Lasting): boolean {
		const now = this.all.get(of);
		return !now || much > now.much || long > now.long + 1;
	}

	/** Has taken one, which is stronger than what there is of the same or goes on for longer, or does nothing. Returns whether it did anything. */
	take(ref: string, life: Life): boolean {
		const purged = purges(ref) && this.ails.size > 0;
		if (purged) this.ails.clear();
		if (raw(ref)) this.ails.set('raw', { much: SICKENS.much, left: SICKENS.long });
		const fresh = lasting(ref).filter((l) => this.adds(l));
		for (const l of fresh) {
			this.all.set(l.of, { ...l });
			if (l.of !== 'shielded') continue;
			const ward = { left: l.long, softens: (harm: number) => Math.max(1, Math.round(harm * (1 - l.much))) };
			life.wards.set('iron-skin', ward);
		}
		return purged || fresh.length > 0;
	}

	/** Lets their time run. Returns those that have just gone. */
	fades(dt: number, life: Life): Boon[] {
		if (life.dead !== null) {
			this.all.clear();
			this.ails.clear();
			this.part = 0;
			return [];
		}
		let owed = this.ails.size ? 0 : this.much('regen') * Math.min(dt, this.all.get('regen')?.long ?? 0);
		for (const [of, a] of this.ails) {
			owed -= a.much * Math.min(dt, a.left);
			if ((a.left -= dt) <= 0) this.ails.delete(of);
		}
		this.part = owed ? this.part + owed : 0;
		// Its last point may come out a hair short of whole.
		const whole = Math.trunc(this.part + Math.sign(this.part) * 1e-6);
		if (whole) this.part -= whole;
		if (whole > 0) life.heal(whole);
		else if (whole < 0) life.now = Math.max(Math.min(1, life.now), life.now + whole);
		const gone: Boon[] = [];
		for (const [of, l] of this.all)
			if ((l.long -= dt) <= 0) {
				this.all.delete(of);
				gone.push(of);
			}
		return gone;
	}
}
