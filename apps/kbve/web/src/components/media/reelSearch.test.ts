import { describe, expect, it, vi } from 'vitest';

vi.mock('@/lib/apiFetch', () => ({ authedApiFetch: vi.fn() }));
vi.mock('./reelService', () => ({ REEL_PATH: '/api/v1/reel' }));

import { authedApiFetch } from '@/lib/apiFetch';
import {
	foundRows,
	searchReels,
	sorted,
	swarm,
	unreachable,
	type ReelFound,
} from './reelSearch';

const found: ReelFound = {
	info_hash: 'a'.repeat(40),
	name: 'n',
	source: 's',
	kind: 'movies',
	size: 1,
	seeders: null,
	leechers: null,
	web: false,
	added: null,
	licence: 'CC0',
	page: 'https://x/',
	add: 'magnet:?x',
};

describe('search', () => {
	it('asks for exactly what was typed', async () => {
		await searchReels('a & b?', '');
		await searchReels('x', 'tv');
		const asked = vi.mocked(authedApiFetch).mock.calls.map((c) => c[0]);
		expect(asked).toEqual([
			'/api/v1/reel/search?q=a+%26+b%3F',
			'/api/v1/reel/search?q=x&kind=tv',
		]);
	});

	it('gives seeders and leechers, and does not call unknown none', () => {
		expect(swarm(found)).toBe('peers unknown');
		expect(swarm({ ...found, seeders: 0, leechers: 0 })).toBe(
			'0 seed · 0 leech',
		);
		expect(swarm({ ...found, seeders: 310, leechers: 112 })).toBe(
			'310 seed · 112 leech',
		);
	});

	it('sorts a copy, unknown swarms last, ties in reel order', () => {
		const r = [
			{ ...found, name: 'a', seeders: null, size: 5, added: 1 },
			{ ...found, name: 'b', seeders: 3, leechers: 1, size: 9, added: 3 },
			{ ...found, name: 'c', seeders: 3, leechers: 7, size: 1, added: 2 },
		];
		const names = (by: Parameters<typeof sorted>[1]) =>
			sorted(r, by).map((f) => f.name);
		expect(names('match')).toEqual(['a', 'b', 'c']);
		expect(names('seeders')).toEqual(['c', 'b', 'a']);
		expect(names('newest')).toEqual(['b', 'c', 'a']);
		expect(names('size')).toEqual(['b', 'a', 'c']);
		expect(r[0].name).toBe('a');
	});

	it('names the sources that were down', () => {
		const s = (label: string, ok: boolean) => ({ label, ok, count: 0 });
		expect(
			unreachable({
				query: '',
				kind: null,
				count: 0,
				results: [],
				sources: { a: s('Archive', false), b: s('Films', true) },
			}),
		).toEqual(['Archive']);
	});

	it('writes each result as a row, escaped, its button held while it is added', () => {
		const doc = {
			query: '',
			kind: null,
			count: 2,
			sources: { archive: { label: 'Archive', ok: true, count: 2 } },
			results: [
				{ ...found, info_hash: 'a', name: 'Film <b>1</b>', source: 'archive' },
				{
					...found,
					info_hash: 'b',
					name: 'Film 2',
					source: 'archive',
					size: 0,
				},
			],
		};
		const html = foundRows(
			doc,
			new Set(['a']),
			new Set(['b']),
			(n) => `${n} B`,
		);
		expect(html).toContain('Film &lt;b&gt;1&lt;/b&gt;');
		expect(html.match(/disabled/g)).toHaveLength(2);
		expect(html).toContain('>Added<');
		expect(html).toContain('>Adding…<');
		expect(html).toContain('size unknown');
		expect(html).toContain('Archive');
		expect(html).toContain('peers unknown');
		expect(html).not.toContain('>direct<');
		expect(
			foundRows(
				{ ...doc, results: [{ ...found, web: true, seeders: 2, leechers: 4 }] },
				new Set(),
				new Set(),
				String,
			),
		).toContain(
			'2 seed · 4 leech</span><span title="Also comes straight from the source over the web">direct<',
		);
	});
});
