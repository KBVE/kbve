import type { Kind } from './figures';
import { npcdb } from './rows';

const HARM: Record<Kind, number> = { bandit: npcdb['barrow-bandit'].stats.attack, skeleton: npcdb['barrow-skeleton'].stats.attack };

/** What a blow or an arrow of someone's does to the player. Whoever loosed one may be gone by the time it lands. */
export const harm = (by?: { kind: Kind }): number => HARM[by?.kind ?? 'bandit'];
