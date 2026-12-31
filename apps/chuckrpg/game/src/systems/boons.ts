import type { Boon } from '../boons';
import type { Game, System } from '../game';
import { words, type Word } from '../words';

const ENDS: Partial<Record<Boon, Word>> = { sharpened: 'news.boon_dulls', shielded: 'news.boon_softens' };

/** Lets run what was eaten and drunk, and says as it wears off. */
export const boons = ({ boons, life, pack }: Game): System => (dt) => {
	const sick = boons.ails.size;
	for (const of of dt ? boons.fades(dt, life) : []) if (ENDS[of]) pack.news.push(words(ENDS[of]));
	if (sick && !boons.ails.size && life.dead === null) pack.news.push(words('news.boon_eases'));
};
