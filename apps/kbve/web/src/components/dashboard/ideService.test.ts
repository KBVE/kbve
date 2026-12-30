import { beforeEach, describe, expect, it, vi } from 'vitest';

type Call = { method: string; url: string };
const calls: Call[] = [];
const info = (status: string) => ({
	vm_id: 'vm1',
	status,
	rootfs: 'alpine-python',
	vcpu_count: 1,
	mem_size_mib: 128,
	created_at: '2026-12-03T00:00:00Z',
});
let release: () => void;
let hold: 'create' | 'poll' | null;

beforeEach(() => {
	calls.length = 0;
	hold = null;
	vi.resetModules();
	const held = new Promise<void>((r) => (release = r));
	vi.stubGlobal(
		'fetch',
		vi.fn(async (url: string, init: RequestInit) => {
			const method = init.method ?? 'GET';
			calls.push({ method, url });
			if (url.endsWith('/vm/create')) {
				if (hold === 'create') await held;
				return Response.json(info('creating'));
			}
			if (hold === 'poll' && method === 'GET')
				return new Promise((_, reject) =>
					init.signal!.addEventListener('abort', () =>
						reject(init.signal!.reason),
					),
				);
			if (url.endsWith('/result'))
				return Response.json({
					vm_id: 'vm1',
					status: 'completed',
					exit_code: 0,
					stdout: 'hi',
					stderr: '',
					duration_ms: 40,
				});
			return Response.json(info('completed'));
		}),
	);
});

const load = async () => (await import('./ideService')).ideService;
const destroyed = () => calls.filter((c) => c.method === 'DELETE').map((c) => c.url);

describe('ideService', () => {
	it('runs to completion', async () => {
		const ide = await load();
		await ide.run('t');
		expect(ide.$phase.get()).toBe('completed');
		expect(ide.$history.get()).toHaveLength(1);
		expect(destroyed()).toEqual([]);
	});

	it('cancel while polling destroys the VM and records no failure', async () => {
		hold = 'poll';
		const ide = await load();
		const run = ide.run('t');
		await vi.waitFor(() => expect(ide.$phase.get()).toBe('running'));
		await vi.waitFor(() => expect(calls).toHaveLength(2));
		ide.cancel();
		await run;
		expect(ide.$phase.get()).toBe('idle');
		expect(ide.$error.get()).toBeNull();
		expect(ide.$history.get()).toEqual([]);
		expect(destroyed()).toEqual(['/dashboard/firecracker/proxy/vm/vm1']);
	});

	it('cancel while the VM is being made destroys it once it exists', async () => {
		hold = 'create';
		const ide = await load();
		const run = ide.run('t');
		await vi.waitFor(() => expect(calls).toHaveLength(1));
		ide.cancel();
		expect(destroyed()).toEqual([]);
		release();
		await run;
		expect(destroyed()).toEqual(['/dashboard/firecracker/proxy/vm/vm1']);
		expect(ide.$phase.get()).toBe('idle');
	});
});
