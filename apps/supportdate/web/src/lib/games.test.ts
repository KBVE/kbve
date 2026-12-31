import assert from 'node:assert/strict';
import { existsSync } from 'node:fs';
import { test } from 'node:test';
import { GAMES } from './games.ts';

test('every game on the grid has its page and its picture', () => {
	assert.ok(GAMES.length > 0);
	for (const { slug } of GAMES) {
		assert.ok(
			existsSync(
				new URL(`../pages/arcade/${slug}.astro`, import.meta.url),
			),
			`${slug} has no page`,
		);
		assert.ok(
			existsSync(
				new URL(`../assets/games/${slug}.webp`, import.meta.url),
			),
			`${slug} has no picture`,
		);
	}
});

test('no betting game is offered', () => {
	assert.ok(!GAMES.some((g) => g.slug === 'blackjack'));
});
