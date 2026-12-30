import { describe, expect, it } from 'vitest';
import {
	NO_STATUS,
	WORKING,
	buildRows,
	facetsOf,
	filterItems,
	indexItems,
	sameList,
} from './forgeBoard';

const issue = (number: number, title: string, labels: string[], author = 'kbve') => ({
	number,
	title,
	labels,
	author,
	assignees: [],
	updated_at: `2026-12-${String(number % 28 + 1).padStart(2, '0')}`,
});

const items = [
	issue(1, 'Lamps scale with a place', ['type::feature', 'area::apps', 'status::needs-review']),
	issue(2, 'Not initialized', ['type::bug', 'area::apps', 'priority::medium']),
	issue(3, 'Rays off the frame', ['type::perf', 'area::crates', 'status::blocked']),
	issue(4, 'Raid a town', ['type::feature', 'area::rareicon'], 'bot'),
];
const indexed = indexItems(items);

describe('forgeBoard', () => {
	it('searches every word across number, title, author and labels', () => {
		const numbers = (q: string) =>
			filterItems(indexed, q, new Set()).map((e) => e.item.number);
		expect(numbers('')).toEqual([1, 2, 3, 4]);
		expect(numbers('#3')).toEqual([3]);
		expect(numbers('RAID bot')).toEqual([4]);
		expect(numbers('area::apps bug')).toEqual([2]);
		expect(numbers('nothing here')).toEqual([]);
	});

	it('ors labels within a scope and ands across scopes', () => {
		const numbers = (...labels: string[]) =>
			filterItems(indexed, '', new Set(labels)).map((e) => e.item.number);
		expect(numbers('type::feature', 'type::bug')).toEqual([1, 2, 4]);
		expect(numbers('type::feature', 'area::apps')).toEqual([1]);
		expect(numbers('priority::low')).toEqual([]);
	});

	it('lists facets by scope order, most used label first', () => {
		const facets = facetsOf(indexed);
		expect(facets.map((f) => f.scope)).toEqual(['status', 'type', 'area', 'priority']);
		expect(facets[1].labels[0]).toEqual({ label: 'type::feature', count: 2 });
	});

	it('groups by catalog status, unlabelled last, and folds a collapsed group', () => {
		const rows = buildRows(indexed, new Set());
		const groups = rows.filter((r) => r.kind === 'group').map((r) => r.status);
		expect(groups).toEqual(['status::blocked', 'status::needs-review', NO_STATUS]);
		expect(rows).toHaveLength(3 + 4);

		const folded = buildRows(indexed, new Set([NO_STATUS]));
		expect(folded).toHaveLength(3 + 2);
		expect(folded[folded.length - 1]).toMatchObject({ kind: 'group', open: false, count: 2 });
	});

	it('lifts items an agent is on above every status', () => {
		const rows = buildRows(indexed, new Set(), new Map([[3, 's'], [2, 's']]));
		expect(rows.slice(0, 3).map((r) => (r.kind === 'group' ? r.status : r.entry.item.number))).toEqual([
			WORKING,
			2,
			3,
		]);
		expect(rows.filter((r) => r.kind === 'group').map((r) => r.status)).toEqual([
			WORKING,
			'status::needs-review',
			NO_STATUS,
		]);
	});

	it('sees a refetch as unchanged only when numbers and update times match', () => {
		expect(sameList(items, items.map((i) => ({ ...i })))).toBe(true);
		expect(sameList(items, items.slice(1))).toBe(false);
		expect(sameList(items, [{ ...items[0], updated_at: 'later' }, ...items.slice(1)])).toBe(
			false,
		);
	});
});
