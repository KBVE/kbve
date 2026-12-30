import { describe, expect, it } from 'vitest';
import { VMState, kasmInfo, type VMInfo } from './vmService';
import { hostCardHtml, kasmCardHtml, phaseTone, tileValues, uptime, vmCardHtml } from './vmView';

const info = (name: string, phase: string, state: number): VMInfo =>
	({
		vm: {
			metadata: { name, namespace: 'angelscript', creationTimestamp: '' },
			spec: {
				template: {
					spec: { domain: { cpu: { cores: 4 }, memory: { guest: '16Gi' } } },
				},
			},
		},
		vmi:
			phase === 'Running'
				? {
						metadata: { name },
						status: {
							phase,
							nodeName: 'n1',
							interfaces: [{ ipAddress: '10.0.0.5' }],
						},
					}
				: undefined,
		phase,
		state,
		osType: 'windows',
		uptimeMinutes: phase === 'Running' ? 125 : undefined,
		isKedaManaged: true,
		runnerLabel: 'UE5-Win',
		mayHaveActiveJob: false,
	}) as unknown as VMInfo;

describe('vmView', () => {
	it('formats uptime', () => {
		expect(uptime(45)).toBe('45m');
		expect(uptime(125)).toBe('2h 5m');
		expect(uptime(1500)).toBe('1d 1h');
		expect(uptime(undefined)).toBe('');
	});

	it('counts running cores only', () => {
		const t = tileValues([
			info('a', 'Running', VMState.EXISTS | VMState.RUNNING),
			info('b', 'Stopped', VMState.EXISTS | VMState.CAN_START),
		]);
		expect(t.running).toEqual({ value: '1', tone: 'ok' });
		expect(t.cores.value).toBe('4');
		expect(t.stopped.value).toBe('1');
	});

	it('offers only the actions the state allows', () => {
		const html = vmCardHtml(
			info('b', 'Stopped', VMState.EXISTS | VMState.CAN_START),
			null,
		);
		expect(html).toMatch(/data-vm-action="start" data-vm-name="b">/);
		expect(html).toMatch(/data-vm-action="stop" data-vm-name="b" disabled/);
		expect(phaseTone('Running')).toBe('ok');
	});

	it('disables every action while one is in flight', () => {
		const html = vmCardHtml(
			info('a', 'Running', VMState.EXISTS | VMState.RUNNING | VMState.CAN_STOP),
			'stop:a',
		);
		expect(html).toContain('Stop…');
		expect(html).not.toMatch(/data-vm-action="stop" data-vm-name="a">/);
	});

	it('reads a kasm deployment and offers open only while it runs', () => {
		const dep = (replicas: number, ready: number) => ({
			metadata: { name: 'kasm-vpn' },
			spec: {
				replicas,
				template: {
					spec: {
						containers: [
							{ name: 'gluetun', image: 'qdm12/gluetun:v3' },
							{ name: 'workspace', image: 'ghcr.io/kbve/kbve/kasm-void:0.0.6' },
						],
					},
				},
			},
			status: { readyReplicas: ready },
		});
		const stopped = kasmInfo(dep(0, 0));
		expect(stopped).toEqual({
			name: 'kasm-vpn',
			image: 'ghcr.io/kbve/kbve/kasm-void:0.0.6',
			phase: 'Stopped',
			vpn: true,
		});
		expect(kasmInfo(dep(1, 0)).phase).toBe('Starting');
		const off = kasmCardHtml(stopped, null);
		expect(off).toMatch(/data-kasm-action="start" data-vm-name="kasm-vpn">/);
		expect(off).toMatch(/data-kasm-action="open" data-vm-name="kasm-vpn" disabled/);
		const on = kasmCardHtml(kasmInfo(dep(1, 1)), null);
		expect(on).toMatch(/data-kasm-action="open" data-vm-name="kasm-vpn">/);
		expect(on).toContain('kasm-void:0.0.6');
	});
});

describe('hostCardHtml', () => {
	const card = {
		slug: 'win-2-gmktec',
		name: 'win-2-gmktec',
		kind: 'vibeshine_host' as const,
		status: 'active' as const,
		seats: 4,
		region: null,
		detail: 'Windows · GMKtec M6 · Vibeshine',
		caps: 223,
	};

	it('reads the detail as OS, hardware and stream', () => {
		const html = hostCardHtml(card, 'Online', 'ok');
		expect(html).toContain('<dt>OS</dt><dd>Windows</dd>');
		expect(html).toContain('<dt>Hardware</dt><dd>GMKtec M6</dd>');
		expect(html).toContain('<dt>Stream</dt><dd>Vibeshine</dd>');
		expect(html).toContain('href="/dashboard/vm/win-2-gmktec/"');
		expect(html).not.toContain('Maintenance');
	});

	it('marks maintenance and keeps an odd detail whole', () => {
		const html = hostCardHtml({ ...card, status: 'maintenance', detail: 'Linux box' }, 'Checking', 'muted');
		expect(html).toContain('Maintenance');
		expect(html).toContain('<dt>Detail</dt><dd>Linux box</dd>');
	});
});
