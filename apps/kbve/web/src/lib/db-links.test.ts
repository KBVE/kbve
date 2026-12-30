import { readdirSync, readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';

import { EXTERNAL_DOCS_SECTIONS } from './external-docs.mjs';

const DOCS = fileURLToPath(new URL('../../../../../docs/', import.meta.url));

// Links still dead in the RentEarth rows; take a file out as it is fixed.
const KNOWN = [
	'itemdb/aeris-drone-kit.mdx: /docs/npcdb/aeris-drone/',
	'itemdb/aeris-drone-kit.mdx: /docs/vehicledb/aeris-drone/',
	'itemdb/aeris-drone-kit.mdx: /docs/itemdb/shield-emitter/',
	'itemdb/aeris-drone-kit.mdx: /docs/itemdb/micro-cell/',
	'itemdb/aeris-drone-kit.mdx: /docs/itemdb/shield-capacitor/',
	'itemdb/scrap-metal.mdx: /docs/npcdb/mechamutt/',
	'itemdb/shield-emitter-mk2.mdx: /docs/itemdb/micro-cell/',
	'itemdb/spare-battery.mdx: /docs/npcdb/mechamutt/',
	'npcdb/aeris-drone.mdx: /docs/itemdb/aeris-drone-kit/',
	'vehicledb/aeris-drone.mdx: /docs/npcdb/aeris-drone/',
	'vehicledb/aeris-drone.mdx: /docs/itemdb/aeris-drone-kit/',
];

const LINK = /(?:\]\(|href=\{?["'`])(\/(?:docs\/)?[a-z]+db(?:\/[^\s)"'`#?]*)?)(?=[\s)"'`#?])/g;

const dbLinks = (text: string) => [...text.matchAll(LINK)].map((m) => m[1]);

const rowsOf = (db: string) =>
	readdirSync(`${DOCS}${db}`, { recursive: true, encoding: 'utf8' })
		.filter((file) => /\.mdx?$/.test(file))
		.map((file) => `${db}/${file}`);

const pageOf = (row: string) => row.replace(/\.mdx?$/, '').replace(/\/index$/, '');

const rows = readdirSync(DOCS)
	.filter((name) => name.endsWith('db'))
	.flatMap(rowsOf);

const pages = new Set(
	EXTERNAL_DOCS_SECTIONS.filter(({ prefix }) => prefix.endsWith('db'))
		.flatMap(({ prefix }) => rowsOf(prefix))
		.map(pageOf),
);

const isPage = (href: string) => pages.has(href.replace(/^\/|\/$/g, ''));

describe('links between docs/*db rows', () => {
	it('tells a page from a dead link', () => {
		const text = [
			'[a](/npcdb/shibe/) [b](/docs/npcdb/shibe/) [c](/npcdb/no-such-row/#x)',
			'<a href="/itemdb/">d</a> <a href={\'/docs/itemdb\'}>e</a> [f](/npcdb/shibe/ "title")',
			'docs/npcdb/shibe.mdx [g](/api/npcdb.json)',
		].join('\n');
		expect(dbLinks(text).map((href) => [href, isPage(href)])).toEqual([
			['/npcdb/shibe/', true],
			['/docs/npcdb/shibe/', false],
			['/npcdb/no-such-row/', false],
			['/itemdb/', true],
			['/docs/itemdb', false],
			['/npcdb/shibe/', true],
		]);
	});

	it('all lead to a page the site serves', () => {
		const dead = rows.flatMap((row) =>
			dbLinks(readFileSync(`${DOCS}${row}`, 'utf8'))
				.filter((href) => !isPage(href))
				.map((href) => `${row}: ${href}`),
		);
		expect(dead.filter((link) => !KNOWN.includes(link))).toEqual([]);
	});
});
