import { expect, it } from 'vitest';
import { Pack } from './pack';
import { learnsSword, learnsWand, practised } from './practice';
import { Skills, needs } from './skill';

const learner = () => ({ pack: new Pack(), skills: new Skills() });

it('teaches the sword and the wand by the harm they do, and never nothing for a hit', () => {
	const game = learner();
	learnsSword(game, 1);
	learnsWand(game, 2.5);
	learnsWand(game, 0.05);
	learnsWand(game, 0);
	expect(game.skills.xp).toMatchObject({ swordsmanship: 4, wandcraft: 11 });
});

it('strikes half a hundredth harder each level, and says when one is come to', () => {
	const game = learner();
	expect(practised(game, 'swordsmanship')).toBe(1);
	learnsSword(game, needs('swordsmanship', 10) / 4);
	expect(practised(game, 'swordsmanship')).toBeCloseTo(1.05 * 1.01);
	expect(practised(game, 'wandcraft')).toBe(1);
	expect(game.pack.news.length).toBe(1);
});
