import { describe, it, expect } from 'vitest';
import {
	groupScripts,
	isOpen,
	jobState,
	resultText,
	scriptCardHtml,
	endpointRowHtml,
	edgeRowHtml,
	jobsTile,
} from './workflowsView';

describe('workflowsView', () => {
	it('puts f/web first and sorts each folder', () => {
		const groups = groupScripts([
			{ path: 'f/mail/send' },
			{ path: 'f/web/poem' },
			{ path: 'f/discordsh/vote' },
			{ path: 'f/web/joke' },
			{ path: 'u/admin/scratch' },
		]);
		expect(groups.map(([k]) => k)).toEqual(['web', 'discordsh', 'mail', 'other']);
		expect(groups[0][1].map((s) => s.path)).toEqual(['f/web/joke', 'f/web/poem']);
	});

	it('locks every script outside f/web', () => {
		expect(isOpen('f/web/poem')).toBe(true);
		expect(isOpen('f/mail/send')).toBe(false);
		expect(scriptCardHtml({ path: 'f/mail/send' }, { state: 'idle' })).toContain(
			'wf-lock',
		);
		expect(scriptCardHtml({ path: 'f/web/poem' }, { state: 'idle' })).not.toContain(
			'wf-lock',
		);
	});

	it('disables the card while its run is in flight', () => {
		const html = scriptCardHtml({ path: 'f/web/poem' }, { state: 'running' });
		expect(html).toContain('Running…');
		expect(html.match(/disabled/g)).toHaveLength(2);
	});

	it('reads a job as canceled, running, success or failure', () => {
		expect(jobState({ id: '1', canceled: true, success: true })).toBe('canceled');
		expect(jobState({ id: '2', type: 'QueuedJob' })).toBe('running');
		expect(jobState({ id: '3', success: true })).toBe('success');
		expect(jobState({ id: '4', success: false })).toBe('failure');
	});

	it('shows a poem as verse, a short text result as its text, else JSON', () => {
		expect(
			resultText({ title: 'Ozymandias', author: 'Shelley', lines: ['I met', 'a traveller'] }),
		).toBe('Ozymandias — Shelley\n\nI met\na traveller');
		expect(resultText({ text: 'Why did the', source: 'icanhaz' })).toBe('Why did the');
		expect(resultText({ a: 1 })).toBe('{\n  "a": 1\n}');
		expect(resultText('plain')).toBe('plain');
	});

	it('escapes everything it renders', () => {
		const html = scriptCardHtml(
			{ path: 'f/web/<x>', summary: '"a" & b' },
			{ state: 'err', error: '<script>' },
		);
		expect(html).not.toContain('<x>');
		expect(html).not.toContain('<script>');
		expect(html).toContain('&quot;a&quot; &amp; b');
	});

	it('opens an endpoint’s logs in place', () => {
		const e = {
			name: 'demo',
			rootfs: 'alpine',
			status: 'running',
			uptime_secs: 7200,
			vcpu_count: 1,
			mem_size_mib: 128,
		};
		expect(endpointRowHtml(e, null)).toContain('>Logs<');
		const open = endpointRowHtml(e, '');
		expect(open).toContain('Hide logs');
		expect(open).toContain('(no output yet)');
		expect(open).toContain('up 2 h');
	});

	it('names an edge function once when its label is its name', () => {
		expect(edgeRowHtml({ name: 'health', label: 'Health' })).not.toContain('<code');
		expect(edgeRowHtml({ name: 'guild-vault', label: 'Guild Vault' })).toContain(
			'<code class="wf-row__slug">guild-vault</code>',
		);
	});

	it('scores recent jobs by the finished ones and names the last failure', () => {
		const now = Date.parse('2026-11-20T12:00:00Z');
		expect(jobsTile(null, now).value).toBe('—');
		expect(jobsTile([{ id: 'a', running: true }], now).sub).toBe('No finished jobs');
		const t = jobsTile(
			[
				{ id: '1', success: false, started_at: '2026-11-20T10:00:00Z' },
				{ id: '2', success: true },
				{ id: '3', success: true },
				{ id: '4', success: true },
				{ id: '5', running: true },
			],
			now,
		);
		expect(t).toEqual({ value: '75%', sub: 'last failure 2h ago', tone: 'crit' });
		expect(jobsTile([{ id: '1', success: true }], now)).toEqual({
			value: '100%',
			sub: 'of the last 1',
			tone: 'ok',
		});
	});
});
