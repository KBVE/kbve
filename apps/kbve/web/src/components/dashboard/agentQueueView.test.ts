import { describe, expect, it } from 'vitest';
import { ONLINE_SECS, ago, counts, machineRowHtml, machineState, taskBody, taskRowHtml, tags, usd, type NewTask, type Task } from './agentQueueView';

const NOW = 1_800_000_000_000;
const task = (over: Partial<Task> = {}): Task => ({ id: 1, slug: 'fix-it', state: 'queued', attempt: 0, updated_at: NOW / 1000, ...over });
const form = (over: Partial<NewTask> = {}): NewTask => ({ slug: 'fix-it', prompt: 'fix it', check: '', needs: '', heavy: false, trial: false, ...over });

describe('counts', () => {
	it('counts a question only on an open task', () => {
		const c = counts([
			task({ state: 'held', question: 'which?' }),
			task({ state: 'done', question: 'stale' }),
			task({ state: 'lost' }),
			task(),
		]);
		expect(c).toEqual({ queued: 1, held: 1, asking: 1, lost: 1 });
	});
});

describe('taskBody', () => {
	it('builds the spec the runner reads', () => {
		const made = taskBody(form({ check: ' moon run agentic:test ', needs: 'macos, rust rust', trial: true, heavy: true }), 'claude');
		expect(made).toEqual({
			body: {
				slug: 'fix-it',
				spec: JSON.stringify({ engine: 'claude', prompt: 'fix it', check: 'moon run agentic:test', mr: false }),
				needs: ['macos', 'rust'],
				heavy: true,
			},
		});
	});

	it('refuses what the service would', () => {
		expect(taskBody(form({ slug: 'Fix It' }), 'claude')).toHaveProperty('error');
		expect(taskBody(form({ prompt: '  ' }), 'claude')).toHaveProperty('error');
		expect(taskBody(form({ needs: 'mac_os' }), 'claude')).toHaveProperty('error');
	});
});

describe('taskRowHtml', () => {
	it('escapes what a worker wrote', () => {
		const html = taskRowHtml(task({ state: 'held', question: '<img src=x>', machine: 'air' }), NOW);
		expect(html).not.toContain('<img');
		expect(html).toContain('&lt;img src=x&gt;');
		expect(html).toContain('data-asking');
		expect(html).toContain('on air');
	});

	it('offers only what the state allows', () => {
		expect(taskRowHtml(task({ state: 'lost' }), NOW)).toContain('data-aq-act="requeue"');
		expect(taskRowHtml(task({ state: 'held' }), NOW)).not.toContain('requeue');
		const done = taskRowHtml(task({ state: 'done', summary: 'merged' }), NOW);
		expect(done).not.toContain('data-aq-act');
		expect(done).not.toContain('data-aq-say');
		expect(done).toContain('merged');
	});
});

describe('formatting', () => {
	it('reads micro-USD, ages and tags', () => {
		expect(usd(8_000_000)).toBe('$8.00');
		expect(ago(NOW / 1000 - 30, NOW)).toBe('just now');
		expect(ago(NOW / 1000 - 7200, NOW)).toBe('2 h ago');
		expect(tags(' a, b  a ')).toEqual(['a', 'b']);
	});
});

describe('machines', () => {
	const now = NOW / 1000;
	it('reads online from the last call', () => {
		expect(machineState({ name: 'a', seen_at: now - ONLINE_SECS }, NOW)).toBe('online');
		expect(machineState({ name: 'a', seen_at: now - ONLINE_SECS - 1 }, NOW)).toBe('offline');
		expect(machineState({ name: 'a' }, NOW)).toBe('never');
		expect(machineState({ name: 'a', seen_at: now, revoked: true }, NOW)).toBe('revoked');
	});

	it("shows a runner's word only while it has one to give, escaped", () => {
		const html = machineRowHtml({ name: 'mac-1-air', tags: ['macos'], status: '<b>idle</b>', seen_at: now }, NOW);
		expect(html).toContain('&lt;b&gt;idle&lt;/b&gt;');
		expect(html).toContain('macos');
		expect(machineRowHtml({ name: 'x', status: 'idle', seen_at: now, revoked: true }, NOW)).not.toContain('idle');
	});
});
