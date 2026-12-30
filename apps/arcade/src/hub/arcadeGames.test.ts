import { ARCADE_GAMES, ARCADE_PLAYABLE, ARCADE_UPCOMING } from './arcadeGames';

const bySlug = (slug: string) => ARCADE_GAMES.find((g) => g.slug === slug);

describe('arcade catalog', () => {
	it('has unique slugs', () => {
		const slugs = ARCADE_GAMES.map((g) => g.slug);
		expect(new Set(slugs).size).toBe(slugs.length);
	});

	it('splits into playable and upcoming', () => {
		expect(ARCADE_PLAYABLE.length + ARCADE_UPCOMING.length).toBe(
			ARCADE_GAMES.length,
		);
		expect(ARCADE_UPCOMING.every((g) => g.status === 'soon')).toBe(true);
	});

	it('retires isometric', () => {
		expect(bySlug('isometric')).toBeUndefined();
	});

	it('sends rareicon to its own site', () => {
		expect(bySlug('rareicon')?.href).toBe('https://rareicon.com/play/');
	});

	it('tags runner as Phaser', () => {
		expect(bySlug('runner')?.tags).toContain('Phaser');
		expect(bySlug('runner')?.tags).not.toContain('R3F');
	});
});
