import { RINGS, bonus, kind, type Pack } from './pack';
import { spelldb } from './rows';
import type { Spell } from './sorcery';

/** Where what strengthens a spell is worn, besides in the hand. */
export const CHARMS = [...RINGS, 'neck'] as const;

/** How much stronger something makes the spells of a school. */
export const affinity = (ref: string, school: string): number => kind(ref).affinities?.find((a) => a.element === school)?.magnitude ?? 0;

/** What `a` does for spells beyond what `b` does, in hundredths: of every school as null, and of each. */
export function stronger(a: string, b: string): [school: string | null, much: number][] {
	const schools = [...new Set([a, b].flatMap((ref) => kind(ref).affinities?.map((of) => of.element) ?? []))];
	const by = [[null, bonus(a, 'spell_power') - bonus(b, 'spell_power')] as const, ...schools.map((s) => [s, affinity(a, s) - affinity(b, s)] as const)];
	return by.map(([s, much]): [string | null, number] => [s, Math.round(much * 100)]).filter(([, much]) => much);
}

/** How many times as strong a spell is from what is held and worn: 1 from an empty hand, from a staff more, and more again from all that is of its own school. */
export function potency(ref: string | null, spell: Spell, charms: readonly string[] = []): number {
	const own = (of: string) => affinity(of, spelldb[spell].school);
	return [...(ref ? [ref] : []), ...charms].reduce((n, of) => n + bonus(of, 'spell_power') + own(of), 1);
}

export const charms = ({ worn }: Pick<Pack, 'worn'>): string[] => CHARMS.flatMap((on) => worn.by_slot[on]?.item_ref ?? []);
