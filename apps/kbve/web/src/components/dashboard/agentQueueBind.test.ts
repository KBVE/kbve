// @vitest-environment jsdom
import { beforeEach, describe, expect, it, vi } from 'vitest';

vi.mock('@/lib/supa', () => ({ initSupa: vi.fn(), getSupa: vi.fn() }));

import { $auth } from '@kbve/droid/state/auth';
import { HttpError, bindAgentQueue, type QueueDeps } from './agentQueueBind';

const flush = () => new Promise((r) => setTimeout(r, 0));

function page(): HTMLElement {
	document.body.innerHTML = `
	<div data-agent-queue data-aq-view="loading">
		<span data-aq-stat="queued"></span><span data-aq-stat="held"></span>
		<span data-aq-stat="asking"></span><span data-aq-stat="lost"></span>
		<span data-aq-stat="spend"></span><span data-aq-stat-note="spend"></span>
		<span data-aq-updated></span><button data-aq-refresh disabled></button>
		<p data-aq-error hidden></p>
		<ul data-aq-tasks data-sk></ul><p data-aq-empty hidden></p>
		<ul data-aq-machines data-sk></ul><p data-aq-machines-empty hidden></p>
		<form data-aq-add>
			<input name="slug" value="fix-it" /><select name="engine"><option value="claude">claude</option></select>
			<textarea name="prompt">fix it</textarea><input name="check" value="" /><input name="needs" value="macos" />
			<input type="checkbox" name="heavy" /><input type="checkbox" name="trial" />
		</form>
		<span data-aq-add-note hidden></span>
		<form data-aq-machine><input name="name" value="air" /><input name="tags" value="macos rust" /></form>
		<p data-aq-machine-note hidden></p><p data-aq-key hidden><code></code></p>
	</div>`;
	return document.querySelector('[data-agent-queue]')!;
}

const TASKS = { tasks: [{ id: 3, slug: 'ask', state: 'held', attempt: 1, machine: 'air', question: 'which?', updated_at: 1 }] };
const SPEND = { cap: 8_000_000, spent: 1_500_000, held: 500_000 };

function deps(answer: (path: string, body?: unknown) => unknown): QueueDeps & { calls: [string, unknown][] } {
	const calls: [string, unknown][] = [];
	return {
		calls,
		token: async () => 'tok',
		call: async (_t, path, body) => {
			calls.push([path, body]);
			return answer(path, body);
		},
	};
}

const MACHINES = { machines: [{ name: 'mac-1-air', tags: ['macos'], status: 'busy: on battery', seen_at: Math.floor(Date.now() / 1000) }] };
const reads = (path: string) => (path.startsWith('tasks?') ? TASKS : path === 'spend' ? SPEND : path === 'machines' ? MACHINES : null);

beforeEach(() => {
	$auth.set({ ...$auth.get(), tone: 'auth', id: 'u1' });
});

describe('bindAgentQueue', () => {
	it('shows the queue and its spend', async () => {
		const root = page();
		bindAgentQueue(root, deps(reads), async () => {});
		await flush();
		await flush();
		expect(root.dataset['aqView']).toBe('ready');
		expect(root.querySelector('[data-aq-stat="asking"]')!.textContent).toBe('1');
		expect(root.querySelector('[data-aq-stat="spend"]')!.textContent).toBe('$1.50');
		expect(root.querySelector('[data-aq-tasks]')!.innerHTML).toContain('which?');
		const fleet = root.querySelector('[data-aq-machines]')!.innerHTML;
		expect(fleet).toContain('mac-1-air');
		expect(fleet).toContain('online');
		expect(fleet).toContain('busy: on battery');
	});

	it('a refused account sees the gate', async () => {
		const root = page();
		bindAgentQueue(
			root,
			deps(() => {
				throw new HttpError(403);
			}),
			async () => {},
		);
		await flush();
		await flush();
		expect(root.dataset['aqView']).toBe('forbidden');
	});

	it('sends an answer and a new task as the service reads them', async () => {
		const root = page();
		const d = deps((path, body) => (body === undefined ? reads(path) : path === 'tasks/add' ? { id: 9 } : { said: true }));
		bindAgentQueue(root, d, async () => {});
		await flush();
		await flush();
		const say = root.querySelector<HTMLFormElement>('[data-aq-say="3"]')!;
		say.querySelector('input')!.value = 'the first';
		say.dispatchEvent(new Event('submit', { cancelable: true, bubbles: true }));
		root.querySelector<HTMLFormElement>('[data-aq-add]')!.dispatchEvent(new Event('submit', { cancelable: true, bubbles: true }));
		await flush();
		await flush();
		expect(d.calls).toContainEqual(['tasks/say', { task: 3, body: 'the first' }]);
		const add = d.calls.find(([p]) => p === 'tasks/add')![1] as { needs: string[]; spec: string };
		expect(add.needs).toEqual(['macos']);
		expect(JSON.parse(add.spec)).toEqual({ engine: 'claude', prompt: 'fix it' });
		expect(root.querySelector('[data-aq-add-note]')!.textContent).toBe('Queued as task 9.');
	});

	it('shows a new machine key once', async () => {
		const root = page();
		const d = deps((path, body) => (body === undefined ? reads(path) : { key: 'kbvem_abc' }));
		bindAgentQueue(root, d, async () => {});
		await flush();
		root.querySelector<HTMLFormElement>('[data-aq-machine]')!.dispatchEvent(new Event('submit', { cancelable: true, bubbles: true }));
		await flush();
		await flush();
		expect(d.calls).toContainEqual(['machines/add', { name: 'air', tags: ['macos', 'rust'] }]);
		const key = root.querySelector<HTMLElement>('[data-aq-key]')!;
		expect(key.hidden).toBe(false);
		expect(key.textContent).toBe('kbvem_abc');
	});
});
