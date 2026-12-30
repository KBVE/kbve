import { describe, expect, it } from 'vitest';
import {
	defCardHtml,
	readInput,
	runRowHtml,
	runsTile,
	runtimesTile,
	stepKind,
	stepTarget,
	type EngineDef,
	type EngineRun,
	type RunDetail,
} from './workflowEngineView';

const def: EngineDef = {
	slug: 'nightly',
	title: 'Nightly <check>',
	trigger: { manual: true, cron: '0 4 * * *', webhook: true },
	input: {
		who: { type: 'string', default: 'Keats' },
		n: { type: 'number' },
		loud: { type: 'boolean', default: true },
	},
	steps: [
		{ id: 'a', after: [], timeout_ms: 1, retries: 0, action: { edge: { function: 'health' } } },
		{ id: 'b', after: ['a'], timeout_ms: 1, retries: 0, action: { firecracker: { rootfs: 'alpine-node' } } },
	],
};

describe('workflowEngineView', () => {
	it('names a step by its runtime and target', () => {
		expect(stepKind(def.steps[1])).toBe('firecracker');
		expect(stepTarget(def.steps[0])).toBe('health');
	});

	it('draws a card with triggers, steps and a typed form, escaped', () => {
		const html = defCardHtml(def, { state: 'idle' }, true);
		expect(html).not.toContain('<check>');
		expect(html).toContain('cron 0 4 * * *');
		expect(html).toContain('webhook');
		expect(html).toContain('data-kind="firecracker"');
		expect(html).toMatch(/name="n" type="number"[^>]*required/);
		expect(html).toMatch(/type="checkbox" name="loud" value="true" checked/);
		expect(defCardHtml(def, { state: 'starting' }, true)).toContain('Starting');
		expect(defCardHtml({ ...def, trigger: { manual: false, webhook: false } }, { state: 'idle' }, true)).toContain(
			'Started by its trigger only',
		);
	});

	it('reads a form back, leaving blanks to the defaults', () => {
		const f = new FormData();
		f.set('who', '  ');
		f.set('n', '3');
		expect(readInput(def, f)).toEqual({ n: '3', loud: false });
	});

	it('opens a run onto its steps in definition order', () => {
		const run: RunDetail = {
			id: 'r',
			slug: 'nightly',
			status: 'failed',
			error: 'b: exit 1',
			trigger: 'cron',
			definition: def,
			created_at: new Date(0).toISOString(),
			started_at: new Date(0).toISOString(),
			finished_at: new Date(2500).toISOString(),
			steps: [
				{ step_id: 'b', status: 'failed', attempt: 2, error: 'exit 1' },
				{ step_id: 'a', status: 'succeeded', attempt: 1, output: { ok: true } },
			],
		};
		const html = runRowHtml(run, 5000, run, true);
		expect(html.indexOf('>a<')).toBeLessThan(html.indexOf('>b<'));
		expect(html).toContain('try 2');
		expect(html).toContain('2.5 s');
		expect(html).not.toContain('data-wfe-cancel');
		expect(runRowHtml({ ...run, status: 'running', finished_at: null }, 5000, null, true)).toContain(
			'data-wfe-cancel',
		);
	});

	it('heads the runs tile with failures first, then what is live', () => {
		const now = Date.parse('2026-11-20T12:00:00Z');
		const at = '2026-11-20T11:00:00Z';
		const r = (id: string, status: EngineRun['status']): EngineRun => ({
			id,
			slug: 's',
			status,
			trigger: 'manual',
			created_at: at,
		});
		expect(runsTile([], now).sub).toBe('None in the last 30 days');
		expect(runsTile([r('1', 'running'), r('2', 'failed')], now)).toEqual({
			value: '2',
			sub: '1 running · 1 failed · last 1h ago',
			tone: 'crit',
		});
		expect(runsTile([r('1', 'succeeded')], now).tone).toBe('ok');
	});

	it('counts runtimes up and keeps the note beneath', () => {
		expect(runtimesTile({ windmill: true, edge: true, firecracker: false })).toEqual({
			value: '2/3 up',
			sub: 'windmill ✓ · edge ✓ · firecracker ✕',
			tone: 'warn',
		});
		expect(runtimesTile(null).value).toBe('—');
	});
});
