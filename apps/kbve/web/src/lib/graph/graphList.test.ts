import { describe, expect, it } from 'vitest';
import { docRowVisible, scopeMatch, score, topSiteDocs } from './graphList';
import type { GraphEntity, SiteGraphInput } from './buildGraphIndex';

const site: SiteGraphInput = {
	a: { title: 'Alpha', links: ['b', 'c'], backlinks: [] },
	b: { title: 'Bravo', links: [], backlinks: ['a', 'c'] },
	c: { title: '', links: ['a'], backlinks: ['a'] },
	lone: { title: 'Lonely', links: [], backlinks: [] },
};

describe('topSiteDocs', () => {
	it('ranks by link weight, drops unlinked pages, falls back to the slug', () => {
		expect(topSiteDocs(site).map((r) => r.slug)).toEqual(['a', 'b', 'c']);
		expect(topSiteDocs(site)[2].title).toBe('c');
	});

	it('caps the row count', () => {
		expect(topSiteDocs(site, 1)).toHaveLength(1);
	});

	it('is empty for an empty graph', () => {
		expect(topSiteDocs({})).toEqual([]);
	});
});

describe('docRowVisible', () => {
	const row = { slug: 'guides/Axum', title: 'Axum guide' };

	it('shows every row for an empty query in all and site scope', () => {
		expect(docRowVisible(row, '', 'all')).toBe(true);
		expect(docRowVisible(row, '', 'site')).toBe(true);
	});

	it('hides rows in scopes they cannot belong to', () => {
		expect(docRowVisible(row, '', 'moon')).toBe(false);
		expect(docRowVisible(row, '', 'graphify')).toBe(false);
	});

	it('narrows by title or slug, case-insensitively', () => {
		expect(docRowVisible(row, 'guide', 'all')).toBe(true);
		expect(docRowVisible(row, 'guides/axum', 'all')).toBe(true);
		expect(docRowVisible(row, 'zzz', 'all')).toBe(false);
	});
});

describe('score and scopeMatch', () => {
	const project: GraphEntity = {
		id: 'jedi',
		kind: 'project',
		name: 'jedi',
		root: 'packages/rust/jedi',
		moon: { deps: [], dependents: [] },
		docs: [{ slug: 'x', title: 'Force' }],
	};

	it('orders exact above prefix above substring', () => {
		expect(score(project, 'jedi')).toBe(100);
		expect(score(project, 'je')).toBe(80);
		expect(score(project, 'ed')).toBe(60);
		expect(score(project, 'rust')).toBe(40);
		expect(score(project, 'force')).toBe(20);
		expect(score(project, 'nope')).toBe(0);
	});

	it('matches site scope on attached docs', () => {
		expect(scopeMatch(project, 'site')).toBe(true);
		expect(scopeMatch({ ...project, docs: undefined }, 'site')).toBe(false);
		expect(scopeMatch(project, 'graphify')).toBe(false);
	});
});
