import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';
import {
	auditPages,
	loadPages,
	type PageMeta,
	type SourcePage,
	type SourcePages,
} from './search-audit';

const SITE = 'https://kbve.com';

// Rows described by kind alone. A line goes once its rows are told apart.
const KNOWN = [
	'/professiondb/enchanting/bind-sigil-of-crossed-blades /professiondb/enchanting/bind-sigil-of-the-edge /professiondb/enchanting/bind-sigil-of-the-spider: one description between them',
	'/professiondb/enchanting/bind-sigil-of-the-bulwark /professiondb/enchanting/bind-sigil-of-the-shade /professiondb/enchanting/bind-sigil-of-the-ward: one description between them',
	'/professiondb/enchanting/bind-sigil-of-the-magus /professiondb/enchanting/bind-sigil-of-the-tide /professiondb/enchanting/bind-sigil-of-the-well: one description between them',
	'/tiledb/bare-earth /tiledb/hollow /tiledb/sand /tiledb/wet-sand: one description between them',
	'/tiledb/dry-grass /tiledb/grass: one description between them',
	'/tiledb/roof-tile-a /tiledb/roof-tile-b /tiledb/roof-tile-c: one description between them',
	'/tiledb/wall-stone-a /tiledb/wall-stone-b /tiledb/wall-stone-c /tiledb/wall-stone-d: one description between them',
];

describe('the site as it stands', () => {
	// Reads some 8000 files.
	it(
		'has nothing new that costs a page its search result',
		{
			timeout: 120_000,
		},
		() => {
			const pages = loadPages(
				fileURLToPath(new URL('../..', import.meta.url)),
			);
			expect(pages.size).toBeGreaterThan(5000);
			expect(auditPages(pages).sort()).toEqual(KNOWN);
		},
	);
});

describe('auditPages', () => {
	const site = (pages: Record<string, PageMeta>): SourcePages =>
		new Map(
			Object.entries(pages).map(([route, meta]) => [route, { meta }]),
		);
	const good = (name: string): PageMeta => ({
		title: name,
		description: `About ${name}`,
	});
	const problems = (meta: PageMeta, rest: Record<string, PageMeta> = {}) =>
		auditPages(site({ '/a': meta, ...rest }));

	it('passes a page with a title and a description', () => {
		expect(problems(good('A'))).toEqual([]);
	});

	it('wants a title and a description', () => {
		expect(problems({ title: ' ', description: 'x' })).toEqual([
			'/a: no title',
		]);
		expect(problems({ title: 'A', description: '\n' })).toEqual([
			'/a: no description, and no opening prose',
		]);
	});

	it('takes opening prose for a description, as the built page does', () => {
		const body = "import X from 'x';\n\n## Head\n\nProse here.";
		expect(
			auditPages(new Map([['/a', { meta: { title: 'A' }, body }]])),
		).toEqual([]);
	});

	it('leaves out pages search never shows', () => {
		expect(problems({ noindex: true })).toEqual([]);
		expect(problems({ article: { seo: { noindex: true } } })).toEqual([]);
		expect(auditPages(site({ '/dashboard/x': {} }))).toEqual([]);
	});

	it.each([
		['/b/', 'is not an absolute URL'],
		[`${SITE}/b`, 'is not a https://kbve.com/.../ address'],
		['https://example.com/b/', 'is not a https://kbve.com/.../ address'],
		[`${SITE}/gone/`, 'names no page'],
		[`${SITE}/hidden/`, 'names a noindex page'],
		[`${SITE}/moved/`, 'names a page that points on'],
	])('refuses the canonical %s', (canonical, why) => {
		expect(
			problems(
				{ ...good('A'), canonical },
				{
					'/b': good('B'),
					'/hidden': { ...good('H'), noindex: true },
					'/moved': { ...good('M'), canonical: `${SITE}/b/` },
				},
			),
		).toEqual([expect.stringContaining(`/a: canonical ${why}`)]);
	});

	it.each([`${SITE}/a/`, `${SITE}/b/`])(
		'takes the canonical %s',
		(canonical) => {
			expect(
				problems({ ...good('A'), canonical }, { '/b': good('B') }),
			).toEqual([]);
		},
	);

	it('reads the canonical from each place the head does', () => {
		const canonical = `${SITE}/gone/`;
		for (const meta of [
			{ osrs: { canonical } },
			{ article: { seo: { canonical } } },
		])
			expect(problems({ ...good('A'), ...meta })).toHaveLength(1);
	});

	it.each<[PageMeta['jsonld'], string]>([
		[{ image: '/card.png' }, 'image is not an https URL'],
		[{ datePublished: 'last week' }, 'datePublished is not a date'],
		[
			{
				breadcrumb: [
					{ name: 'X', path: '/x/' },
					{ name: 'A', path: '/a/' },
				],
			},
			'breadcrumb names no page: /x/',
		],
		[
			{ breadcrumb: [{ name: 'B', path: '/b/' }] },
			'breadcrumb ends at /b/',
		],
		[{ breadcrumb: [{ name: ' ', path: '/a/' }] }, 'breadcrumb /a/ has no'],
		[{ faq: [{ question: 'Why?', answer: ' ' }] }, 'faq has an empty'],
		[
			{
				faq: [
					{ question: 'Why?', answer: 'x' },
					{ question: 'Why?', answer: 'y' },
				],
			},
			'faq asks twice',
		],
	])('refuses the jsonld %o', (jsonld, why) => {
		const rest = { '/b': good('B') };
		expect(problems({ ...good('A'), jsonld }, rest)).toEqual([
			expect.stringContaining(`/a: jsonld ${why}`),
		]);
		expect(
			problems(
				{ ...good('A'), jsonld: { ...jsonld, disable: true } },
				rest,
			),
		).toEqual([]);
	});

	it('refuses one title or description on two pages of a directory', () => {
		expect(
			auditPages(
				site({
					'/d/b': { ...good('B'), title: 'A' },
					'/d/a': good('A'),
				}),
			),
		).toEqual(['/d/a /d/b: one title between them']);
		expect(
			auditPages(
				site({
					'/d/a': good('A'),
					'/d/b': { ...good('A'), title: 'B' },
				}),
			),
		).toEqual(['/d/a /d/b: one description between them']);
	});

	it('refuses one opening paragraph standing in for two descriptions', () => {
		const prose = (title: string, body: string) => ({
			meta: { title },
			body,
		});
		expect(
			auditPages(
				new Map<string, SourcePage>([
					['/d/a', prose('A', '## Head\n\nBind the *sigil*.')],
					['/d/b', prose('B', 'Bind the sigil.\n\nMore of B.')],
					['/d/c', prose('C', 'Break the sigil.')],
					[
						'/d/d',
						{
							meta: {
								title: 'D',
								description: 'Bind the sigil.',
							},
						},
					],
				]),
			),
		).toEqual(['/d/a /d/b /d/d: one description between them']);
	});

	it('lets pages share a title across directories, or under one canonical', () => {
		expect(
			auditPages(site({ '/d/a': good('A'), '/e/a': good('A') })),
		).toEqual([]);
		expect(
			problems(good('A'), {
				'/b': { ...good('A'), canonical: `${SITE}/a/` },
			}),
		).toEqual([]);
	});
});
