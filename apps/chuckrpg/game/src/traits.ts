import { npcdb, professiondb } from './rows';
import type { Skill, Skills } from './skill';

export const TRAITS = ['strength', 'agility', 'intelligence'] as const;
export type Trait = (typeof TRAITS)[number];
const OWN = npcdb.wayfarer.stats;
/** What each is where it neither adds nor takes. */
const EVEN = 5;
/** How many levels of the professions that train one raise it by a point. */
export const EACH = 10;
/** How much harder a point has them strike, shoot or cast, as a share, and how much more it has them hold. */
const HARDER = 0.01;
const MORE = 1;

const TRAINS = new Map((Object.keys(professiondb) as Skill[]).map((s): [Skill, Trait | undefined] => [s, TRAITS.find((t) => (professiondb[s].tags as readonly string[]).includes(t))]));
/** Which one a profession trains, by its row. */
export const trains = (skill: Skill): Trait | undefined => TRAINS.get(skill);

/** How much there is of one: the player's own, and what their professions have made of it. */
export function trait(skills: Pick<Skills, 'level'>, of: Trait): number {
	let levels = 0;
	for (const [skill, t] of TRAINS) if (t === of) levels += skills.level(skill);
	return OWN[of] + Math.floor(levels / EACH);
}
/** How much more health, energy or mana they hold by one. */
export const roomier = (skills: Pick<Skills, 'level'>, of: Trait): number => (trait(skills, of) - EVEN) * MORE;
/** How many times as hard they strike, shoot or cast by one. */
export const harder = (skills: Pick<Skills, 'level'>, of: Trait): number => 1 + (trait(skills, of) - EVEN) * HARDER;
