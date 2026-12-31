import { ARCADE_GAMES } from '../../../../arcade/src/hub/arcadeGames.ts';

export interface Game {
	slug: string;
	title: string;
	href: string;
	/** One line for the grid. */
	line: string;
	/** How to play, under the frame's title. */
	how: string;
}

// Blackjack stays out: a betting game does not belong beside people in recovery.
const LINES: Record<string, { line: string; how: string }> = {
	towerdefense: {
		line: 'Build, power and repair a base while the waves keep coming.',
		how: 'Pick a build with the number keys, then click an empty tile to place it.',
	},
	tactics: {
		line: 'Move your units, take cover, clear an eight by eight map.',
		how: 'Choose a blue unit, move it, attack a red one, then end your turn.',
	},
	solitaire: {
		line: 'Klondike with monsters hiding in the deck.',
		how: 'Drag cards to move them. Tap one to send it to its foundation.',
	},
	runner: {
		line: 'Run and grapple through a misty forest.',
		how: 'Move with WASD or the arrow keys. Click a platform to grapple to it.',
	},
};

export const GAMES: Game[] = Object.entries(LINES).map(([slug, words]) => {
	const known = ARCADE_GAMES.find((g) => g.slug === slug);
	if (!known) throw new Error(`the arcade has no game called ${slug}`);
	return { slug, title: known.title, href: `/arcade/${slug}/`, ...words };
});

export function gameFor(slug: string): Game {
	const game = GAMES.find((g) => g.slug === slug);
	if (!game) throw new Error(`no page for ${slug}`);
	return game;
}
