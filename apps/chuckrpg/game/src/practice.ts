import { learns } from './craft';
import type { Game } from './game';
import { professiondb } from './rows';
import type { Skill } from './skill';
import { harder, trains } from './traits';

/** Experience for harm worth one sword blow, as Rare Icon teaches it: one for each point of health that is taken. */
const BLOW = 4;

type Learner = Pick<Game, 'pack' | 'skills'>;

/** How much harder the player strikes for having practised and for the trait it trains, as a factor. */
export const practised = ({ skills }: Pick<Game, 'skills'>, skill: Extract<Skill, 'swordsmanship' | 'wandcraft' | 'necromancy'>): number => (1 + professiondb[skill].harm_per_level * skills.level(skill)) * harder(skills, trains(skill)!);

const teach = (game: Learner, skill: Skill, hits: number) => hits > 0 && learns(game, skill, Math.max(1, Math.round(hits * BLOW)));

/** What a blade that lands teaches, for harm worth so many sword blows. */
export const learnsSword = (game: Learner, hits: number): void => void teach(game, 'swordsmanship', hits);
/** What a spell that finds its mark teaches, for harm worth so many sword blows. */
export const learnsWand = (game: Learner, hits: number): void => void teach(game, 'wandcraft', hits);
/** What a blow by one of the player's dead teaches, or raising one, for harm worth so many sword blows. */
export const learnsDead = (game: Learner, hits: number): void => void teach(game, 'necromancy', hits);
