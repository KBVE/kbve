import { professiondb } from './rows';

export type Skill = keyof typeof professiondb;
type Doing = { [K in Skill]: (typeof professiondb)[K] extends { actions: unknown } ? K : never }[Skill];
export type Done = (typeof professiondb)[Doing]['actions'][number]['ref'];
/** What the game reads of an action's row. */
export interface Action {
	ref: string;
	name: string;
	inputs?: readonly { item_ref: string; quantity: number }[];
	outputs?: readonly { item_ref: string; quantity: number; chance?: number }[];
	required_level: number;
	xp_reward: number;
	duration_ms?: number;
	tool_refs?: readonly string[];
	tags?: readonly string[];
	regrow_seconds?: number;
	facility_refs?: readonly string[];
	haste_per_level?: number;
	outgrown_level?: number;
	spare_per_level?: number;
	care_per_level?: number;
}

/** What the game reads of a profession's row. */
export interface Craft {
	name: string;
	description?: string;
	max_level: number;
	experience_curve: { base_xp: number; growth_factor: number };
	actions?: readonly Pick<Action, 'ref' | 'name' | 'required_level'>[];
	unlocks?: readonly { level: number; action_ref?: string; description?: string }[];
}
const row = (of: Skill | Craft): Craft => (typeof of === 'string' ? professiondb[of] : of);

const GAMES = ['rareicon', 'rentearth', 'chuckrpg'];
/** Whether this game plays an action: one whose tags name games is played only in those. */
export const ours = ({ tags = [] }: Pick<Action, 'tags'>): boolean => tags.includes('chuckrpg') || !tags.some((t) => GAMES.includes(t));
/** A profession's actions, of those this game plays. */
export const actions = (skill: Skill): readonly Action[] => ((professiondb[skill] as { actions?: readonly Action[] }).actions ?? []).filter(ours);
/** One of them, by its ref. */
export const action = (skill: Skill, ref: Done): Action => actions(skill).find((a) => a.ref === ref)!;

/** How much experience it takes in all to be `level`, by the profession's own curve. */
export function needs(skill: Skill | Craft, level: number): number {
	const { base_xp, growth_factor } = row(skill).experience_curve;
	return level <= 0 ? 0 : Math.round(base_xp * level ** growth_factor);
}

/** The level so much experience comes to. */
export function level(skill: Skill | Craft, xp: number): number {
	const most = row(skill).max_level;
	let n = 0;
	while (n < most && needs(skill, n + 1) <= xp) n++;
	return n;
}

/** The experience the player has in each profession. */
export class Skills {
	readonly xp: Partial<Record<Skill, number>>;

	/** How often a level has been come to. */
	taught = 0;

	constructor(kept?: Partial<Record<Skill, number>>) {
		this.xp = { ...kept };
	}

	level(skill: Skill): number {
		return level(skill, this.xp[skill] ?? 0);
	}

	/** Adds experience. Returns the level it rose to, if it did. */
	gain(skill: Skill, much: number): number | null {
		const was = this.level(skill);
		this.xp[skill] = (this.xp[skill] ?? 0) + much;
		const now = this.level(skill);
		if (now <= was) return null;
		this.taught++;
		return now;
	}
}
