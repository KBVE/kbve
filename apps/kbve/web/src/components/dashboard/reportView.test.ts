import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { renderReport } from './reportRender';
import { baseline, reportView, type HistoryPoint } from './reportView';

const point = (date: string, code: number): HistoryPoint => ({
	date,
	commit: date,
	projects: 1,
	tasks: 1,
	files: 1,
	code,
});

const RAW = {
	schema: 2,
	generated_at: '2026-11-17T06:00:00Z',
	commit: 'abcdef0123456789',
	toolchain: [{ name: 'node', version: '24' }, { version: 'nameless' }],
	workspace: { projects: 3, tasks: 9, by_language: { rust: 1, typescript: 2 } },
	totals: { files: 4, code: 300, comment: 10, blank: 20 },
	languages: [{ language: 'Rust', files: 2, code: 200, comment: 5, blank: 10 }],
	by_project: [{ id: 'jedi', root: 'crates/jedi', files: 2, code: 200, language: 'Rust' }],
	history: [point('2026-11-17T06:00:00Z', 300), point('2026-11-10T06:00:00Z', 250)],
};

describe('reportView', () => {
	it('reads a schema 2 report', () => {
		const v = reportView(RAW)!;
		expect(v.projects).toBe(3);
		expect(v.toolchain).toEqual([{ name: 'node', version: '24' }]);
		expect(v.byLanguage).toEqual([
			['typescript', 2],
			['rust', 1],
		]);
		expect(v.history.map((h) => h.code)).toEqual([250, 300]);
	});

	it('refuses anything that is not schema 2', () => {
		expect(reportView({ ...RAW, schema: 1 })).toBeNull();
		expect(reportView(null)).toBeNull();
		expect(reportView('x')).toBeNull();
	});

	it('reads the committed fallback', () => {
		const v = reportView(
			JSON.parse(readFileSync('public/data/dashboard/report.json', 'utf8')),
		);
		expect(v).not.toBeNull();
		expect(v!.byProject.length).toBeGreaterThan(0);
		expect(v!.totals.code).toBe(v!.languages.reduce((n, l) => n + l.code, 0));
	});
});

describe('baseline', () => {
	it('is the newest point at least six days back', () => {
		const h = [
			point('2026-11-01T00:00:00Z', 1),
			point('2026-11-10T00:00:00Z', 2),
			point('2026-11-14T00:00:00Z', 3),
			point('2026-11-17T00:00:00Z', 4),
		];
		expect(baseline(h)?.code).toBe(2);
	});

	it('falls back to the oldest when nothing is a week old', () => {
		const h = [point('2026-11-15T00:00:00Z', 1), point('2026-11-17T00:00:00Z', 2)];
		expect(baseline(h)?.code).toBe(1);
		expect(baseline([h[0]])).toBeNull();
	});
});

describe('renderReport', () => {
	it('shows the change since the baseline', () => {
		const html = renderReport(reportView(RAW)!);
		expect(html['stat-code']).toContain('data-tone="up">+50<');
		expect(html.stamp).toContain('abcdef01');
		expect(html.trend).toContain('<polyline');
	});

	it('escapes names it did not write', () => {
		const html = renderReport(
			reportView({
				...RAW,
				by_project: [{ id: '<b>x</b>', root: 'a', files: 1, code: 1, language: null }],
			})!,
		);
		expect(html.projects).toContain('&lt;b&gt;x&lt;/b&gt;');
		expect(html.projects).not.toContain('<b>x</b>');
	});

	it('says so when there is one point and no trend yet', () => {
		const html = renderReport(reportView({ ...RAW, history: [RAW.history[0]] })!);
		expect(html.trend).not.toContain('<svg');
		expect(html['stat-code']).not.toContain('rp-delta');
	});
});
