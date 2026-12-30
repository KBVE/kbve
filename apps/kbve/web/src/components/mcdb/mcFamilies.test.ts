import { readdirSync, readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';
import { mcFamilies, nameSlug, type FamilyRecord } from './mcFamilies';

const rec = (slug: string, category = 'misc'): FamilyRecord => ({
	slug,
	ref: slug.replace(/-/g, '_'),
	name: slug,
	category,
	href: `/mc/items/${slug}/`,
});

const slugs = (records: FamilyRecord[], taken: string[] = []) =>
	mcFamilies(records, new Set(taken)).map((f) => f.slug);

describe('mcFamilies', () => {
	it('groups three or more records by their shared trailing name', () => {
		const records = ['red-bed', 'blue-bed', 'white-bed', 'red-dye', 'blue-dye'];
		expect(slugs(records.map((s) => rec(s)))).toEqual(['bed']);
	});

	it('keeps only the whole shared suffix', () => {
		const records = ['flow', 'guster', 'creeper'].map((s) =>
			rec(`${s}-banner-pattern`),
		);
		expect(slugs(records)).toEqual(['banner-pattern']);
	});

	it('leaves out a slug a page or redirect already holds', () => {
		const records = ['red', 'blue', 'white'].map((s) =>
			rec(`${s}-shulker-box`),
		);
		expect(slugs(records, ['shulker-box'])).toEqual([]);
	});

	it('groups armor by material', () => {
		const records = ['helmet', 'chestplate', 'boots', 'horse-armor'].map((s) =>
			rec(`leather-${s}`, 'armor'),
		);
		const leather = mcFamilies(records, new Set()).find(
			(f) => f.slug === 'leather-armor',
		);
		expect(leather?.name).toBe('Leather Armor');
		expect(leather?.members).toHaveLength(4);
	});
});

describe('the records in docs/mc', () => {
	const dir = fileURLToPath(
		new URL('../../../../../../docs/mc/', import.meta.url),
	);
	const field = (text: string, key: string) =>
		text
			.match(new RegExp(`^    ${key}: (.+)$`, 'm'))?.[1]
			.trim()
			.replace(/^["']|["']$/g, '');
	const items = new Map<string, FamilyRecord>();
	const blocks = new Map<string, FamilyRecord>();
	const taken = new Set<string>();
	for (const [sub, into] of [
		['items', items],
		['blocks', blocks],
	] as const) {
		for (const file of readdirSync(dir + sub)) {
			if (!file.endsWith('.mdx') || file === 'index.mdx') continue;
			const slug = file.slice(0, -4);
			const text = readFileSync(`${dir}${sub}/${file}`, 'utf8');
			const name = field(text, 'display_name') ?? slug;
			taken.add(slug).add(nameSlug(name));
			into.set(slug, {
				...rec(slug, field(text, 'category') ?? 'block'),
				name,
			});
		}
	}
	for (const file of readdirSync(dir + 'mobs')) taken.add(file.slice(0, -4));
	const records = [
		...items.values(),
		...[...blocks.values()].filter((b) => !items.has(b.slug)),
	];
	const families = mcFamilies(records, taken);

	it('give a page to every family Search Console found missing', () => {
		const found = new Set(families.map((f) => f.slug));
		for (const slug of [
			'bed',
			'boat',
			'dye',
			'sign',
			'trapdoor',
			'banner-pattern',
			'concrete-powder',
			'glazed-terracotta',
			'leather-armor',
			'smithing-template',
		]) {
			expect(found, slug).toContain(slug);
		}
		expect(families.find((f) => f.slug === 'bed')?.members).toHaveLength(16);
	});

	it('never take a slug a record page holds', () => {
		for (const f of families) expect(taken.has(f.slug), f.slug).toBe(false);
	});
});
