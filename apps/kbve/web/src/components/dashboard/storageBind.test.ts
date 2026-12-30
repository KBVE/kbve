// @vitest-environment jsdom
import { beforeEach, describe, expect, it, vi } from 'vitest';

vi.mock('@/lib/supa', () => ({ initSupa: vi.fn(), getSupa: vi.fn() }));

import { $auth } from '@kbve/droid/state/auth';
import { HttpError, bindStorage, type StorageDeps } from './storageBind';

const flush = () => new Promise((r) => setTimeout(r, 0));

function page(): HTMLElement {
	document.body.innerHTML = `
	<section data-storage data-st-view="loading">
		<span data-st-updated></span><button data-st-refresh disabled></button>
		<div data-st-tile="volumes" data-tone="muted"><span data-v></span></div>
		<div data-st-tile="detached" data-tone="muted"><span data-v></span></div>
		<div data-st-backup="last" data-tone="muted"><span data-v></span></div><p data-st-backups-error hidden></p>
		<span data-st-host-report></span><ul data-st-host></ul><p data-st-host-empty></p>
		<span data-st-drive-report></span><ul data-st-drive></ul><p data-st-drive-empty></p>
		<ul data-st-disks></ul><p data-st-disks-empty></p>
		<input data-st-search />
		<button data-st-filter="all"><span data-st-count></span></button>
		<button data-st-filter="detached"><span data-st-count></span></button>
		<ul data-st-volumes></ul><p data-st-volumes-empty></p>
	</section>`;
	return document.querySelector('[data-storage]')!;
}

const raw = (name: string, state = 'attached') => ({
	name,
	state,
	robustness: 'healthy',
	size: '1024',
	replicas: [],
});

function deps(over: Partial<StorageDeps> = {}): StorageDeps {
	return {
		token: async () => 't',
		volumes: async () => [raw('a'), raw('b', 'detached')],
		nodes: async () => [
			{
				name: 'n1',
				disks: { d: { path: '/var/lib/longhorn', storageMaximum: 10 } },
			},
		],
		backups: async () => ({
			last: Date.now() / 1000 - 7200,
			from: 1,
			failed: 0,
			walAge: 30,
			walWaiting: 0,
			dbBytes: 1024,
		}),
		hosts: async () => ({
			reportedAt: Date.now() / 1000 - 600,
			targets: [
				{
					target: 'mc-fabric-world',
					destination: 'air',
					lastGood: Date.now() / 1000 - 3600,
					lastRun: Date.now() / 1000 - 3600,
					outcome: 'succeeded',
					copies: 3,
					bytes: 700 * 1024 * 1024,
					readable: true,
				},
			],
		}),
		drives: async () => ({
			drives: [
				{
					drive: 'sandisk-extreme-1',
					member: 'gmktec',
					at: Date.now() / 1000 - 7200,
					free: 1024 ** 4,
					total: 2 * 1024 ** 4,
				},
			],
			copies: [
				{
					drive: 'sandisk-extreme-1',
					target: 'member-secrets',
					member: 'mbp',
					at: Date.now() / 1000 - 86400,
					outcome: 'succeeded',
					bytes: 13831,
					kept: 1,
					due: Date.now() / 1000 + 3 * 86400,
				},
				{
					drive: 'sandisk-extreme-1',
					target: 'member-secrets',
					member: 'gmktec',
					at: null,
					outcome: null,
					bytes: 0,
					kept: 0,
					due: null,
				},
			],
		}),
		...over,
	};
}

describe('bindStorage', () => {
	beforeEach(() => {
		localStorage.clear();
		document.documentElement.setAttribute('data-staff-hint', '');
		$auth.setKey('tone', 'loading');
		$auth.setKey('id', '');
	});

	it('fills the written frame once auth settles', async () => {
		const root = page();
		const off = bindStorage(root, deps(), async () => {});
		$auth.set({ ...$auth.get(), tone: 'auth', id: 'u1' });
		await flush();
		await flush();
		expect(root.dataset['stView']).toBe('ready');
		expect(
			root.querySelector('[data-st-tile="volumes"] [data-v]')!.textContent,
		).toBe('2');
		expect(root.querySelectorAll('[data-st-volumes] li').length).toBe(2);
		expect(root.querySelectorAll('[data-st-disks] li').length).toBe(1);
		root.querySelector<HTMLElement>('[data-st-filter="detached"]')!.click();
		expect(root.querySelectorAll('[data-st-volumes] li').length).toBe(1);
		const input = root.querySelector<HTMLInputElement>('[data-st-search]')!;
		input.value = 'zzz';
		input.dispatchEvent(new Event('input', { bubbles: true }));
		expect(
			root.querySelector<HTMLElement>('[data-st-volumes-empty]')!.hidden,
		).toBe(false);
		off();
	});

	it('shows the S3 backups beside the volumes', async () => {
		const root = page();
		const off = bindStorage(root, deps(), async () => {});
		$auth.set({ ...$auth.get(), tone: 'auth', id: 'u3' });
		await flush();
		await flush();
		const tile = root.querySelector<HTMLElement>('[data-st-backup="last"]')!;
		expect(tile.textContent).toBe('2h ago');
		expect(tile.dataset['tone']).toBe('ok');
		off();
	});

	it('keeps the volumes when the backups cannot be read', async () => {
		const root = page();
		const off = bindStorage(
			root,
			deps({
				backups: async () => {
					throw new Error('HTTP 502');
				},
			}),
			async () => {},
		);
		$auth.set({ ...$auth.get(), tone: 'auth', id: 'u4' });
		await flush();
		await flush();
		expect(root.querySelectorAll('[data-st-volumes] li').length).toBe(2);
		const note = root.querySelector<HTMLElement>('[data-st-backups-error]')!;
		expect(note.hidden).toBe(false);
		expect(note.textContent).toContain('HTTP 502');
		off();
	});

	it('lists the host copies beside the S3 backups, and keeps the page when they cannot be read', async () => {
		let root = page();
		let off = bindStorage(root, deps(), async () => {});
		$auth.set({ ...$auth.get(), tone: 'auth', id: 'u7' });
		await flush();
		await flush();
		const rows = root.querySelectorAll('[data-st-host] li');
		expect(rows.length).toBe(1);
		expect(rows[0].getAttribute('data-tone')).toBe('ok');
		expect(rows[0].textContent).toContain('mc-fabric-world');
		expect(rows[0].textContent).toContain('3 copies on air');
		expect(root.querySelector('[data-st-host-report]')!.textContent).toBe('A host reported 10m ago');
		off();
		$auth.set({ ...$auth.get(), tone: 'loading', id: '' });

		root = page();
		off = bindStorage(
			root,
			deps({
				hosts: async () => {
					throw new Error('HTTP 502');
				},
			}),
			async () => {},
		);
		$auth.set({ ...$auth.get(), tone: 'auth', id: 'u8' });
		await flush();
		await flush();
		expect(root.querySelectorAll('[data-st-volumes] li').length).toBe(2);
		expect(root.querySelector('[data-st-host-report]')!.textContent).toContain('HTTP 502');
		off();
	});

	it('lists each member\'s sealed copy on the drives, and keeps the page when they cannot be read', async () => {
		let root = page();
		let off = bindStorage(root, deps(), async () => {});
		$auth.set({ ...$auth.get(), tone: 'auth', id: 'u9' });
		await flush();
		await flush();
		const rows = root.querySelectorAll('[data-st-drive] li');
		expect(rows.length).toBe(2);
		expect(rows[0].textContent).toContain('member-secrets · mbp');
		expect(rows[0].getAttribute('data-tone')).toBe('ok');
		expect(rows[1].textContent).toContain('no copy');
		expect(rows[1].getAttribute('data-tone')).toBe('crit');
		expect(root.querySelector('[data-st-drive-report]')!.textContent).toBe(
			'sandisk-extreme-1 on gmktec 2h ago, 1.00 TiB free of 2.00 TiB',
		);
		off();
		$auth.set({ ...$auth.get(), tone: 'loading', id: '' });

		root = page();
		off = bindStorage(
			root,
			deps({
				drives: async () => {
					throw new Error('HTTP 502');
				},
			}),
			async () => {},
		);
		$auth.set({ ...$auth.get(), tone: 'auth', id: 'u10' });
		await flush();
		await flush();
		expect(root.querySelectorAll('[data-st-host] li').length).toBe(1);
		expect(root.querySelector('[data-st-drive-report]')!.textContent).toContain('HTTP 502');
		off();
	});

	it('paints a cached snapshot before the fetch answers', async () => {
		localStorage.setItem(
			'cache:storage:longhorn',
			JSON.stringify({
				user_id: 'u1',
				at: 1,
				volumes: [
					{
						name: 'c',
						claim: 'c',
						health: 'healthy',
						sizeBytes: 0,
						usedBytes: 0,
						node: 'n',
						disk: 'sda',
						staleReplicas: 0,
						workloads: '',
					},
				],
				disks: [],
			}),
		);
		$auth.set({ ...$auth.get(), tone: 'auth', id: 'u1' });
		const root = page();
		const off = bindStorage(
			root,
			deps({ volumes: () => new Promise(() => {}) }),
			async () => {},
		);
		expect(root.querySelectorAll('[data-st-volumes] li').length).toBe(1);
		expect(root.querySelector('[data-st-updated]')!.textContent).toMatch(/^Cached \d+d ago$/);
		off();
	});

	it('says the disks could not be read rather than that there are none', async () => {
		let down = true;
		const root = page();
		const off = bindStorage(
			root,
			deps({
				nodes: async () => {
					if (down) throw new HttpError(502);
					return [{ name: 'n1', disks: { d: { path: '/var/lib/longhorn', storageMaximum: 10 } } }];
				},
			}),
			async () => {},
		);
		$auth.set({ ...$auth.get(), tone: 'auth', id: 'u11' });
		await flush();
		await flush();
		const note = root.querySelector<HTMLElement>('[data-st-disks-empty]')!;
		const refresh = async () => {
			root.querySelector<HTMLElement>('[data-st-refresh]')!.click();
			await flush();
			await flush();
		};
		expect(note.hidden).toBe(false);
		expect(note.textContent).toContain('HTTP 502');
		expect(root.querySelectorAll('[data-st-volumes] li').length).toBe(2);

		down = false;
		await refresh();
		expect(note.hidden).toBe(true);

		down = true;
		await refresh();
		expect(root.querySelectorAll('[data-st-disks] li').length).toBe(1);
		expect(note.hidden).toBe(false);
		expect(note.textContent).toMatch(/HTTP 502.*as of \d+s ago/);
		off();
	});

	it('says how old the volumes are once a refresh fails', async () => {
		localStorage.setItem(
			'cache:storage:longhorn',
			JSON.stringify({ user_id: 'u12', at: Date.now() - 3 * 86_400_000, volumes: [], disks: [] }),
		);
		const root = page();
		const off = bindStorage(
			root,
			deps({
				volumes: async () => {
					throw new HttpError(502);
				},
			}),
			async () => {},
		);
		$auth.set({ ...$auth.get(), tone: 'auth', id: 'u12' });
		await flush();
		await flush();
		expect(root.querySelector('[data-st-updated]')!.textContent).toBe('Fetch failed, from 3d ago');
		off();
	});

	it('shows the staff gate and drops the hint on a 403', async () => {
		const root = page();
		const off = bindStorage(
			root,
			deps({
				volumes: async () => {
					throw new HttpError(403);
				},
			}),
			async () => {},
		);
		$auth.set({ ...$auth.get(), tone: 'auth', id: 'u2' });
		await flush();
		await flush();
		expect(root.dataset['stView']).toBe('forbidden');
		expect(document.documentElement.hasAttribute('data-staff-hint')).toBe(
			false,
		);
		off();
	});

	it('shows the sign-in gate for a guest', async () => {
		const root = page();
		const off = bindStorage(root, deps(), async () => {});
		$auth.set({ ...$auth.get(), tone: 'anon', id: '' });
		await flush();
		expect(root.dataset['stView']).toBe('unauthenticated');
		off();
	});
});
