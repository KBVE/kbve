import { describe, expect, it } from 'vitest';
import {
	diskLabel,
	diskRowHtml,
	filterVolumes,
	tileValues,
	toDisks,
	toVolume,
	volumeRowHtml,
} from './storageView';

const vol = (over: Record<string, unknown> = {}) =>
	toVolume({
		name: 'pvc-1',
		size: String(10 * 1024 ** 3),
		state: 'attached',
		robustness: 'healthy',
		kubernetesStatus: { namespace: 'kbve', pvcName: 'data' },
		replicas: [
			{ running: true, hostId: 'n1', diskPath: '/var/mnt/longhorn-sdb' },
		],
		controllers: [{ actualSize: String(1024 ** 3), hostId: 'n1' }],
		...over,
	});

describe('storageView', () => {
	it('names disks from their mount path', () => {
		expect(diskLabel('/var/lib/longhorn')).toBe('sda');
		expect(diskLabel('/var/mnt/longhorn-sdb')).toBe('sdb');
		expect(diskLabel(undefined)).toBe('unknown');
	});

	it('reads a volume into claim, health and placement', () => {
		const v = vol();
		expect(v).toMatchObject({
			claim: 'kbve/data',
			health: 'healthy',
			node: 'n1',
			disk: 'sdb',
			usedBytes: 1024 ** 3,
		});
		expect(vol({ state: 'detached' }).health).toBe('detached');
		expect(vol({ robustness: 'faulted' }).health).toBe('faulted');
		expect(
			vol({ replicas: [{ failedAt: 'x' }, { running: true }] }).health,
		).toBe('degraded');
	});

	it('filters by health and text', () => {
		const vs = [
			vol(),
			vol({ name: 'pvc-2', state: 'detached', kubernetesStatus: {} }),
		];
		expect(filterVolumes(vs, 'detached', '').map((v) => v.name)).toEqual([
			'pvc-2',
		]);
		expect(filterVolumes(vs, 'all', 'kbve/').map((v) => v.name)).toEqual([
			'pvc-1',
		]);
	});

	it('tiles show dashes before data and totals after', () => {
		expect(tileValues(null).volumes.value).toBe('—');
		const t = tileValues([vol(), vol({ name: 'b', robustness: 'degraded' })]);
		expect(t.volumes.value).toBe('2');
		expect(t.degraded).toEqual({ value: '1', tone: 'warn' });
		expect(t.provisioned.value).toBe('20.0 GiB');
	});

	it('flags an overscheduled disk', () => {
		const [d] = toDisks([
			{
				name: 'n1',
				disks: {
					a: {
						path: '/var/lib/longhorn',
						storageMaximum: 100,
						storageAvailable: 50,
						storageScheduled: 150,
					},
				},
			},
		]);
		expect(diskRowHtml(d)).toContain('data-tone="crit"');
	});

	it('escapes names in row markup', () => {
		const html = volumeRowHtml(
			vol({ kubernetesStatus: { namespace: '<x>', pvcName: 'y' } }),
		);
		expect(html).toContain('&lt;x&gt;/y');
		expect(html).not.toContain('<x>');
	});
});
