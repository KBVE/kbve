import { describe, expect, it } from 'vitest';
import {
	breakingOf,
	bumpMix,
	bumpOf,
	depsView,
	widestBreaking,
} from './depsView';

const feed = {
	generated_at: '2026-11-17T22:10:51Z',
	node: {
		items: [
			{ name: 'zod', current: '4.5.4', latest: '4.6.4', bump: 'minor', breaking: false, dependents: ['apps/a'] },
			{ name: 'vitest', current: '4.0.9', latest: '5.0.0', bump: 'major', breaking: true, dependents: ['apps/a', 'apps/b'] },
		],
	},
	rust: {
		items: [
			{ name: 'base64', current: '0.22.1', latest: '0.23.1', bump: 'minor', breaking: true, dependents: ['crates/x', 'crates/y', 'crates/z'] },
			{ name: 'bad' },
		],
	},
};

describe('depsView', () => {
	it('puts breaking upgrades first and counts them', () => {
		const v = depsView(feed)!;
		expect(v.npm.items.map((i) => i.name)).toEqual(['vitest', 'zod']);
		expect([v.total, v.breaking, v.cargo.count]).toEqual([3, 2, 1]);
	});

	it('reads a schema 1 feed by deriving bump and breaking', () => {
		const v = depsView({
			generated_at: 'x',
			rust: { items: [{ name: 'argon2', current: '0.5.3', latest: '0.6.0', major: false }] },
		})!;
		expect(v.cargo.items[0]).toMatchObject({ bump: 'minor', breaking: true, dependents: [] });
		expect(v.npm.count).toBe(0);
	});

	it('ranks breaking upgrades by reach', () => {
		const top = widestBreaking(depsView(feed)!, 5);
		expect(top.map((i) => [i.eco, i.name])).toEqual([
			['cargo', 'base64'],
			['npm', 'vitest'],
		]);
	});

	it('follows the caret rule below 1.0', () => {
		expect(breakingOf('0.14.2', '0.15.0')).toBe(true);
		expect(breakingOf('0.14.2', '0.14.3')).toBe(false);
		expect(breakingOf('1.2.0', '1.9.0')).toBe(false);
		expect(bumpOf('2.0.16+zstd.1.5.7', '2.1.0+zstd.1.5.7')).toBe('minor');
		expect(bumpMix(depsView(feed)!.npm.items)).toEqual({ major: 1, minor: 1, patch: 0 });
	});
});
