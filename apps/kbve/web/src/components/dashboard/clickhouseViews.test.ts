import { describe, expect, it } from 'vitest';
import { readFilters } from './clickhouseView';
import {
	SEEDED_VIEWS,
	VIEWS_KEY,
	activeView,
	dropView,
	loadViews,
	parseViews,
	saveView,
	storeViews,
	viewQuery,
	viewsHtml,
} from './clickhouseViews';

const memory = () => {
	const m = new Map<string, string>();
	return {
		getItem: (k: string) => m.get(k) ?? null,
		setItem: (k: string, v: string) => void m.set(k, v),
	};
};

describe('clickhouse saved views', () => {
	it('seeds errors, all and warnings until the browser keeps its own list', () => {
		expect(parseViews(null).map((v) => v.name)).toEqual(['Errors · 24h', 'All · 6h', 'Warnings · 24h']);
		expect(parseViews('not json')).toEqual([...SEEDED_VIEWS]);
		expect(parseViews('{}')).toEqual([...SEEDED_VIEWS]);
		expect(parseViews('[]')).toEqual([]);
	});

	it('marks the view matching the page, the default range being All · 6h', () => {
		expect(activeView(SEEDED_VIEWS, readFilters(''))?.id).toBe('all-6h');
		expect(activeView(SEEDED_VIEWS, readFilters('?level=error&range=24h'))?.id).toBe('errors-24h');
		expect(activeView(SEEDED_VIEWS, readFilters('?range=24h&level=error&ns=talos'))).toBeUndefined();
	});

	it('saves without the bucket window and gives each name its own id', () => {
		const f = readFilters('?ns=talos&level=error&from=100&to=400');
		expect(viewQuery(f)).toBe('?ns=talos&level=error');
		let list = saveView([], ' Talos  errors ', f);
		list = saveView(list, 'talos/errors', readFilters('?ns=talos'));
		expect(list.map((v) => [v.id, v.name])).toEqual([
			['talos-errors', 'Talos errors'],
			['talos-errors-2', 'talos/errors'],
		]);
		expect(saveView(list, '   ', f)).toEqual(list);
	});

	it('saving over a taken name moves that view rather than adding one', () => {
		const list = saveView([...SEEDED_VIEWS], 'all · 6H', readFilters('?range=1h'));
		expect(list).toHaveLength(3);
		expect(list[1]).toEqual({ id: 'all-6h', name: 'all · 6H', query: '?range=1h' });
	});

	it('a removed seed stays removed across a reload', () => {
		const store = memory();
		storeViews(dropView(loadViews(store), 'warnings-24h'), store);
		expect(loadViews(store).map((v) => v.id)).toEqual(['errors-24h', 'all-6h']);
		expect(JSON.parse(store.getItem(VIEWS_KEY)!)).toHaveLength(2);
	});

	it('drops malformed rows and normalises stored queries', () => {
		const raw = JSON.stringify([{ id: 'a', name: 'A', query: '?level=warn&range=24h' }, { id: 1 }, null]);
		expect(parseViews(raw)).toEqual([{ id: 'a', name: 'A', query: '?range=24h&level=warn' }]);
	});

	it('escapes names in the markup', () => {
		const html = viewsHtml([{ id: 'x', name: '<b>', query: '' }], 'x');
		expect(html).toContain('&lt;b&gt;');
		expect(html).toContain('aria-pressed="true"');
		expect(html).toContain('data-ch-saved-drop="x"');
	});
});
