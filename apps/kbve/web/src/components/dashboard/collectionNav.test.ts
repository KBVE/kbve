import { describe, it, expect } from 'vitest';
import {
	buildCollectionBreadcrumb,
	buildCollectionNav,
	collectionRoot,
} from './collectionNav';

const doc = (id: string, title: string, order?: number) => ({
	id,
	data: { title, sidebar: order === undefined ? {} : { order } },
});

describe('collectionNav', () => {
	const section = { prefix: 'professiondb', label: 'Profession Database' };
	const docs = [
		doc('professiondb', 'Index'),
		doc('professiondb/overview', 'Overview'),
		doc('professiondb/alchemy', 'Alchemy'),
		doc('professiondb/alchemy/brew-elixir', 'Brew Elixir', 2),
		doc('professiondb/alchemy/brew-antidote', 'Brew Antidote', 1),
		doc('professiondb/mining/mine-copper', 'Mine Copper'),
	];

	it('rails a flat section first, then one group per subdirectory', () => {
		const nav = buildCollectionNav(section, docs);
		expect(nav.map((g) => g.label)).toEqual([
			'Profession Database',
			'Alchemy',
			'Mining',
		]);
		expect(nav[0].items.map((i) => i.href)).toEqual([
			'/professiondb/overview/',
		]);
	});

	it('lands a group on its index and orders rows by sidebar order', () => {
		const alchemy = buildCollectionNav(section, docs)[1];
		expect(alchemy.href).toBe('/professiondb/alchemy/');
		expect(alchemy.items.map((i) => i.label)).toEqual([
			'Brew Antidote',
			'Brew Elixir',
		]);
		expect(buildCollectionNav(section, docs)[2].href).toBeUndefined();
	});

	it('roots a section without an index at its first page', () => {
		const tiles = { prefix: 'tiledb', label: 'Tile Database' };
		expect(collectionRoot(tiles, [doc('tiledb/grass', 'Grass')]).href).toBe(
			'/tiledb/grass/',
		);
		expect(collectionRoot(section, docs).href).toBe('/professiondb/');
	});

	it('roots a section landed by a page at that page', () => {
		const talk = { prefix: 'dialoguedb', label: 'Dialogue', paged: true };
		expect(
			collectionRoot(talk, [doc('dialoguedb/baker', 'Baker')]).href,
		).toBe('/dialoguedb/');
	});

	it('crumbs a row through its group', () => {
		const nav = buildCollectionNav(section, docs);
		const root = collectionRoot(section, docs);
		expect(
			buildCollectionBreadcrumb(
				root,
				nav,
				'/professiondb/alchemy/brew-elixir/',
			).map((c) => c.label),
		).toEqual(['Profession Database', 'Alchemy', 'Brew Elixir']);
	});
});
