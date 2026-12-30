// @vitest-environment jsdom
import { beforeEach, describe, expect, it, vi } from 'vitest';

vi.mock('@/lib/supa', () => ({
	initSupa: vi.fn(),
	getSupa: vi.fn(),
}));

import { $auth } from '@kbve/droid/state/auth';
import { bindWorkflows } from './workflowsBind';
import type { WorkflowsDeps } from './workflowsService';

const flush = async (n = 8) => {
	for (let i = 0; i < n; i++) await new Promise((r) => setTimeout(r, 0));
};

function page(): HTMLElement {
	const lists = ['scripts', 'engine-runs', 'jobs', 'edge', 'vms', 'endpoints']
		.map((k) => `<ul data-wf-list="${k}"></ul><p data-wf-empty="${k}"></p>`)
		.join('');
	const defs = '<span data-wfe-runtimes></span><ul data-wfe-list="defs"></ul><p data-wfe-empty="defs"></p>';
	document.body.innerHTML = `<section data-workflows data-wf-view="loading"><span data-wf-updated></span><button data-wf-refresh disabled></button>${defs}${lists}</section>`;
	return document.querySelector('[data-workflows]')!;
}

const json = (body: unknown, status = 200) =>
	new Response(JSON.stringify(body), { status });

function deps(route: (url: string, init?: RequestInit) => Response): WorkflowsDeps {
	return {
		token: async () => 't',
		fetch: (async (u: string, init?: RequestInit) => route(String(u), init)) as typeof fetch,
		sleep: async () => {},
	};
}

const DEF = {
	slug: 'poem-to-shout',
	title: 'Poem to shout',
	trigger: { manual: true, webhook: false },
	input: { author: { type: 'string', default: 'Keats' } },
	steps: [
		{ id: 'poem', after: [], timeout_ms: 60000, retries: 0, action: { windmill: { path: 'f/web/poem' } } },
		{ id: 'shout', after: ['poem'], timeout_ms: 30000, retries: 0, action: { firecracker: { rootfs: 'alpine-python' } } },
	],
};
let engineState = 'running';
const started: unknown[] = [];

const backend = (url: string, init?: RequestInit): Response => {
	if (url.endsWith('/api/workflows'))
		return json({ definitions: [DEF], runtimes: { windmill: true, edge: true, firecracker: false }, errors: [] });
	if (url.endsWith('/api/workflows/runs?limit=25'))
		return json({ runs: started.length ? [{ id: 'r1', slug: DEF.slug, status: engineState, trigger: 'manual', created_at: new Date().toISOString() }] : [] });
	if (url.endsWith('/api/workflows/runs') && init?.method === 'POST') {
		started.push(JSON.parse(String(init.body)));
		return json({ id: 'r1' }, 202);
	}
	if (url.endsWith('/api/workflows/runs/r1'))
		return json({
			id: 'r1', slug: DEF.slug, status: engineState, trigger: 'manual', definition: DEF,
			created_at: new Date().toISOString(),
			steps: [{ step_id: 'poem', status: 'succeeded', attempt: 1, output: { lines: ['O Captain'] } }],
		});
	if (url.endsWith('/scripts/list?per_page=100'))
		return json([
			{ path: 'f/web/joke', summary: 'A joke' },
			{ path: 'f/mail/send', summary: 'Send mail' },
		]);
	if (url.endsWith('/jobs/list?per_page=25'))
		return json([{ id: 'j1', script_path: 'f/web/joke', success: true }]);
	if (url.endsWith('/edge/proxy/health'))
		return json({ functions: [{ name: 'health', description: 'core' }] });
	if (url.endsWith('/firecracker/proxy/vm')) return json({ vms: [] });
	if (url.endsWith('/fc/list'))
		return json({
			endpoints: [
				{ name: 'demo', rootfs: 'alpine', status: 'running', uptime_secs: 60, vcpu_count: 1, mem_size_mib: 128 },
			],
		});
	if (url.endsWith('/fc/demo/logs')) return new Response('booted\n');
	if (url.includes('/jobs/run/p/f/web/joke')) return new Response('job-9');
	if (url.endsWith('/get_result_maybe/job-9'))
		return json({ completed: true, success: true, result: { text: 'Knock knock' } });
	return json({}, 404);
};

describe('bindWorkflows', () => {
	beforeEach(() => {
		document.documentElement.setAttribute('data-staff-hint', '');
		$auth.set({ ...$auth.get(), tone: 'loading', id: '' });
	});

	it('asks a signed-out visitor to sign in', async () => {
		const root = page();
		const off = bindWorkflows(root, deps(backend), async () => {});
		$auth.set({ ...$auth.get(), tone: 'anon', id: '' });
		await flush();
		expect(root.dataset.wfView).toBe('unauthenticated');
		expect(document.documentElement.hasAttribute('data-staff-hint')).toBe(false);
		off();
	});

	it('fills every panel for staff and locks scripts outside f/web', async () => {
		const root = page();
		const off = bindWorkflows(root, deps(backend), async () => {});
		$auth.set({ ...$auth.get(), tone: 'auth', id: 'u1' });
		await flush();
		expect(root.dataset.wfView).toBe('ready');
		const cards = root.querySelectorAll('[data-wf-script]');
		expect([...cards].map((c) => c.getAttribute('data-wf-script'))).toEqual([
			'f/web/joke',
			'f/mail/send',
		]);
		expect(cards[1].querySelector('.wf-lock')).not.toBeNull();
		expect(root.querySelector('[data-wf-list="jobs"]')!.children).toHaveLength(1);
		expect(root.querySelector('[data-wf-list="edge"]')!.textContent).toContain('health');
		expect(root.querySelector<HTMLElement>('[data-wf-empty="vms"]')!.hidden).toBe(false);
		off();
	});

	it('runs a script and shows its result on the card', async () => {
		const root = page();
		const off = bindWorkflows(root, deps(backend), async () => {});
		$auth.set({ ...$auth.get(), tone: 'auth', id: 'u2' });
		await flush();
		const form = root.querySelector<HTMLFormElement>(
			'[data-wf-script="f/web/joke"] [data-wf-run]',
		)!;
		form.dispatchEvent(new Event('submit', { bubbles: true, cancelable: true }));
		await flush();
		expect(
			root.querySelector('[data-wf-script="f/web/joke"] .wf-out')!.textContent,
		).toBe('Knock knock');
		off();
	});

	it('opens and closes an endpoint’s logs', async () => {
		const root = page();
		const off = bindWorkflows(root, deps(backend), async () => {});
		$auth.set({ ...$auth.get(), tone: 'auth', id: 'u3' });
		await flush();
		const toggle = () =>
			root.querySelector<HTMLButtonElement>('[data-wf-endpoint="demo"] [data-wf-logs]')!;
		toggle().click();
		await flush();
		expect(root.querySelector('[data-wf-endpoint="demo"] .wf-out')!.textContent).toBe(
			'booted\n',
		);
		toggle().click();
		await flush();
		expect(root.querySelector('[data-wf-endpoint="demo"] .wf-out')).toBeNull();
		off();
	});

	it('lists our workflows and starts one with typed input', async () => {
		const root = page();
		const off = bindWorkflows(root, deps(backend), async () => {});
		$auth.set({ ...$auth.get(), tone: 'auth', id: 'u5' });
		await flush();
		const card = root.querySelector('[data-wfe-def="poem-to-shout"]')!;
		expect(card.textContent).toContain('Poem to shout');
		expect(root.querySelector('[data-wfe-runtimes]')!.textContent).toBe(
			'windmill ✓ · edge ✓ · firecracker ✕',
		);
		const form = card.querySelector<HTMLFormElement>('[data-wfe-start]')!;
		form.querySelector<HTMLInputElement>('input[name="author"]')!.value = 'Whitman';
		form.dispatchEvent(new Event('submit', { bubbles: true, cancelable: true }));
		await flush(12);
		expect(started.at(-1)).toEqual({ slug: 'poem-to-shout', input: { author: 'Whitman' } });
		const row = root.querySelector('[data-wfe-run="r1"]')!;
		expect(row.textContent).toContain('running');
		expect(row.textContent).toContain('O Captain');
		expect(row.querySelector('[data-wfe-cancel]')).not.toBeNull();
		off();
	});

	it('keeps a refused cancel on the run it was for', async () => {
		if (!started.length) started.push({});
		const root = page();
		const off = bindWorkflows(
			root,
			deps((u, i) => (u.endsWith('/runs/r1/cancel') ? json({}, 403) : backend(u, i))),
			async () => {},
		);
		$auth.set({ ...$auth.get(), tone: 'auth', id: 'u7' });
		await flush();
		root.querySelector<HTMLElement>('[data-wfe-run="r1"] [data-wfe-cancel]')!.click();
		await flush();
		expect(root.querySelector('[data-wfe-run="r1"]')!.textContent).toContain(
			'Could not cancel: Your account is not allowed to do this',
		);
		off();
	});

	it('says which lists a reload could not refresh', async () => {
		let down = false;
		const root = page();
		const off = bindWorkflows(
			root,
			deps((u, i) => (down && u.includes('/jobs/list') ? json({}, 502) : backend(u, i))),
			async () => {},
		);
		$auth.set({ ...$auth.get(), tone: 'auth', id: 'u8' });
		await flush();
		const updated = root.querySelector('[data-wf-updated]')!;
		const note = root.querySelector<HTMLElement>('[data-wf-empty="jobs"]')!;
		expect(updated.textContent).toContain('Loaded');
		expect(note.hidden).toBe(true);
		down = true;
		root.querySelector<HTMLElement>('[data-wf-refresh]')!.click();
		await flush();
		expect(root.querySelector('[data-wf-list="jobs"]')!.children).toHaveLength(1);
		expect(note.hidden).toBe(false);
		expect(note.textContent).toMatch(/Could not refresh: HTTP 502.*from /);
		expect(updated.textContent).toBe('1 list failed to load');
		off();
	});

	it('says so when the engine is down but keeps the other panels', async () => {
		const root = page();
		const off = bindWorkflows(
			root,
			deps((u, i) => (u.includes('/api/workflows') ? json({}, 503) : backend(u, i))),
			async () => {},
		);
		$auth.set({ ...$auth.get(), tone: 'auth', id: 'u6' });
		await flush();
		expect(root.dataset.wfView).toBe('ready');
		expect(root.querySelector('[data-wfe-empty="defs"]')!.textContent).toContain('503');
		expect(root.querySelector('[data-wf-list="edge"]')!.textContent).toContain('health');
		off();
	});

	it('turns a 403 from Windmill into the staff gate', async () => {
		const root = page();
		const off = bindWorkflows(
			root,
			deps((u) => (u.includes('/scripts/list') ? json({}, 403) : backend(u))),
			async () => {},
		);
		$auth.set({ ...$auth.get(), tone: 'auth', id: 'u4' });
		await flush();
		expect(root.dataset.wfView).toBe('forbidden');
		off();
	});
});
