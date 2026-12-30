import { describe, expect, it } from 'vitest';
import { openApiGroups, renderLlmsFull, renderLlmsIndex, renderMarkdownPage, truncateBody } from './index';

describe('renderLlmsIndex', () => {
	it('writes the llmstxt.org shape: title, summary, sections, api, optional', () => {
		const out = renderLlmsIndex({
			title: 'Site',
			summary: 'What it is.',
			about: ['More about it.'],
			sections: [
				{ heading: 'Guides', links: [{ title: 'A', url: 'https://x/a', description: 'first' }, { title: 'B', url: 'https://x/b' }] },
				{ heading: 'Empty', links: [] },
			],
			api: {
				heading: 'API',
				links: [{ title: 'Spec', url: 'https://x/spec' }],
				groups: [{ heading: 'Mail', endpoints: [{ method: 'GET', path: '/mail/me', summary: 'me' }] }],
			},
			optional: [{ title: 'Full', url: 'https://x/full' }],
		});
		expect(out).toBe(
			[
				'# Site',
				'',
				'> What it is.',
				'',
				'More about it.',
				'',
				'## Guides',
				'',
				'- [A](https://x/a) — first',
				'- [B](https://x/b)',
				'',
				'## API',
				'',
				'- [Spec](https://x/spec)',
				'',
				'### Mail',
				'',
				'- `GET /mail/me` — me',
				'',
				'## Optional',
				'',
				'- [Full](https://x/full)',
				'',
			].join('\n'),
		);
	});

	it('collapses entries past the limit into one pointer line', () => {
		const links = ['a', 'b', 'c'].map((t) => ({ title: t, url: `https://x/${t}` }));
		const out = renderLlmsIndex({
			title: 'S',
			summary: 's',
			sections: [{ heading: 'H', links, limit: 2, moreUrl: 'https://x/llms-full.txt' }],
		});
		expect(out).toContain('- [b](https://x/b)\n- 1 more entries in this section — see [/llms-full.txt](https://x/llms-full.txt) for the full corpus');
		expect(out).not.toContain('[c]');
	});
});

describe('renderLlmsFull', () => {
	it('separates entries with a source line and --- (the format kbve.com shipped)', () => {
		const out = renderLlmsFull({
			title: 'T',
			summary: 's',
			note: 'n',
			entries: [{ title: 'One', url: 'https://x/1/', description: 'd', body: 'body' }, { title: 'Two', url: 'https://x/2/' }],
		});
		expect(out).toBe(
			'# T\n\n> s\n\nn\n\n---\n# One\n\n> d\n\nSource: https://x/1/\n\nbody\n\n---\n# Two\n\nSource: https://x/2/\n\n---\n',
		);
	});
});

describe('openApiGroups', () => {
	it('groups by first tag, known tags first, then alphabetical, paths sorted', () => {
		const groups = openApiGroups(
			{
				paths: {
					'/b': { get: { tags: ['zeta'], summary: 'zb' } },
					'/a': { post: { tags: ['auth'], description: 'first line\nsecond' }, get: { tags: ['auth'], operationId: 'op' } },
					'/c': { get: { tags: ['alpha'] } },
				},
			},
			{ order: ['auth'], titles: { auth: 'Authentication' } },
		);
		expect(groups.map((g) => g.heading)).toEqual(['Authentication', 'Alpha', 'Zeta']);
		expect(groups[0].endpoints).toEqual([
			{ method: 'GET', path: '/a', summary: 'op' },
			{ method: 'POST', path: '/a', summary: 'first line' },
		]);
		expect(groups[1].endpoints[0].summary).toBe('(no summary)');
	});
});

describe('renderMarkdownPage and truncateBody', () => {
	it('heads a page with title, description and source', () => {
		expect(renderMarkdownPage({ title: 'T', description: 'd', url: 'https://x/t/', body: '\nHello\n' })).toBe(
			'# T\n\n> d\n\nSource: https://x/t/\n\nHello\n',
		);
	});
	it('marks a cut body', () => {
		expect(truncateBody('abcdef', 3)).toBe('abc\n\n[…truncated, full source at MDX]');
		expect(truncateBody('abc', 3)).toBe('abc');
	});
});
