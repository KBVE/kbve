import { describe, expect, it } from 'vitest';
import {
	assigneesSvg,
	donutSvg,
	heatmapSvg,
	sankeySvg,
	timelineSvg,
	treemapSvg,
} from './kanbanCharts';
import { embeddedKanbanJson, type KanbanData, type KanbanItem } from './kanbanData';

function item(n: number, date: string, extra: Partial<KanbanItem> = {}) {
	return {
		type: 'ISSUE',
		number: n,
		title: `Item ${n}`,
		state: 'OPEN',
		url: `https://example.test/${n}`,
		assignees: [],
		labels: [],
		date,
		...extra,
	} as KanbanItem;
}

const data: KanbanData = {
	generated_at: '2026-09-15T06:01:09Z',
	project: { title: 'T', url: 'https://example.test', total_items: 5 },
	summary: { Theory: 2, Todo: 1, Error: 1, Done: 1 },
	columns: {
		Theory: [
			item(1, '2026-08-01', { assignees: ['ann'] }),
			item(2, '2026-08-01', { title: 'a <b> & "c"' }),
		],
		Todo: [item(3, '2026-09-01')],
		Error: [item(4, '2026-09-10')],
		Done: [item(5, '2026-09-12', { assignees: ['ann', 'bo'] })],
	},
};

const empty: KanbanData = {
	...data,
	summary: {},
	columns: {},
};

describe('kanban charts', () => {
	it('draws the same chart for the same data', () => {
		expect(timelineSvg(data)).toBe(timelineSvg(data));
		expect(heatmapSvg(data)).toBe(heatmapSvg(data));
	});

	it('gives every column slice a tooltip and a list target', () => {
		const svg = donutSvg(data);
		for (const col of ['Theory', 'Todo', 'Error', 'Done']) {
			expect(svg).toContain(`data-kb-list-col="${col}"`);
		}
		expect(svg).toContain('TOTAL ITEMS');
		expect(treemapSvg(data)).toContain('data-kb-list-col="Theory"');
	});

	it('keeps Done off the timeline and makes each dot open its item', () => {
		const svg = timelineSvg(data);
		expect(svg).toContain('data-kb-item="1"');
		expect(svg).toContain('data-kb-col="Theory"');
		expect(svg).not.toContain('data-kb-item="5"');
	});

	it('escapes titles written into attributes', () => {
		const svg = timelineSvg(data);
		expect(svg).toContain('a &lt;b&gt; &amp; &quot;c&quot;');
		expect(svg).not.toContain('a <b>');
	});

	it('makes days with items clickable and quiet days tooltip-only', () => {
		const svg = heatmapSvg(data);
		expect(svg).toContain('data-kb-list-date="2026-08-01"');
		expect(svg).toContain('2 items — click to view');
		expect(svg).toContain('data-kb-quiet');
		expect(svg).toContain('5 items across 4 days');
	});

	it('does not draw cells after the snapshot date', () => {
		expect(heatmapSvg(data)).not.toContain('data-kb-list-date="2026-09-16"');
	});

	it('draws the sankey from column to phase', () => {
		const svg = sankeySvg(data);
		expect(svg).toContain('Theory → Planning');
		expect(svg).toContain('Error → Blocked');
		expect(svg).toContain('Done → Done');
	});

	it('counts contributors including the unassigned', () => {
		const { bars, donut } = assigneesSvg(data);
		expect(bars).toContain('>ann<');
		expect(bars).toContain('Unassigned');
		expect(donut).toContain('CONTRIBUTORS');
	});

	it('still returns a sized shell when there is nothing to plot', () => {
		expect(timelineSvg(empty)).toContain('viewBox="0 0 900 400"');
		expect(sankeySvg(empty)).toContain('viewBox="0 0 900 420"');
		expect(heatmapSvg(empty)).toBe('');
	});
});

describe('embedded data', () => {
	it('cannot be closed early by a title', () => {
		const hostile = {
			...data,
			columns: {
				Todo: [item(9, '2026-09-01', { title: '</script><b>' })],
			},
		};
		const json = embeddedKanbanJson(hostile);
		expect(json).not.toContain('</script');
		expect(JSON.parse(json).columns.Todo[0].title).toBe('</script><b>');
	});

	it('drops the fields nothing reads', () => {
		const json = embeddedKanbanJson({
			...data,
			columns: { Todo: [item(9, '2026-09-01', { matrix: 'm' })] },
		});
		expect(json).not.toContain('"matrix"');
	});
});
