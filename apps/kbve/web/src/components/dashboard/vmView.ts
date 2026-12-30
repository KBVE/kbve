import {
	VMState,
	getCPUCores,
	getMemory,
	type KasmInfo,
	type VMInfo,
} from './vmService';
import type { MachineCard } from '@kbve/proto/vm-schema';
import { esc } from './html';

export const DASH = '—';

export function phaseTone(phase: string): string {
	switch (phase) {
		case 'Running':
			return 'ok';
		case 'Starting':
		case 'Stopping':
		case 'Migrating':
			return 'info';
		case 'Paused':
			return 'warn';
		case 'Failed':
		case 'CrashLoopBackOff':
			return 'crit';
		default:
			return 'muted';
	}
}

export function uptime(min: number | undefined): string {
	if (min == null) return '';
	if (min < 60) return `${min}m`;
	if (min < 1440) return `${Math.floor(min / 60)}h ${min % 60}m`;
	return `${Math.floor(min / 1440)}d ${Math.floor((min % 1440) / 60)}h`;
}

export const TILES = [
	{ id: 'total', label: 'Machines' },
	{ id: 'running', label: 'Running' },
	{ id: 'stopped', label: 'Stopped' },
	{ id: 'keda', label: 'KEDA managed' },
	{ id: 'cores', label: 'Cores running' },
] as const;

export type TileId = (typeof TILES)[number]['id'];

export function tileValues(
	infos: readonly VMInfo[] | null,
): Record<TileId, { value: string; tone: string }> {
	const t = (value: string, tone = 'muted') => ({ value, tone });
	if (!infos)
		return Object.fromEntries(TILES.map((x) => [x.id, t(DASH)])) as Record<
			TileId,
			{ value: string; tone: string }
		>;
	const running = infos.filter((i) => i.state & VMState.RUNNING);
	return {
		total: t(String(infos.length)),
		running: t(String(running.length), running.length ? 'ok' : 'muted'),
		stopped: t(String(infos.filter((i) => i.phase === 'Stopped').length)),
		keda: t(String(infos.filter((i) => i.isKedaManaged).length)),
		cores: t(String(running.reduce((s, i) => s + getCPUCores(i.vm), 0))),
	};
}

export function vmCardHtml(i: VMInfo, busy: string | null): string {
	const name = i.vm.metadata.name;
	const ip = i.vmi?.status?.interfaces?.[0]?.ipAddress ?? '';
	const node = i.vmi?.status?.nodeName ?? '';
	const facts: [string, string][] = [
		['OS', i.osType === 'unknown' ? DASH : i.osType],
		['CPU', `${getCPUCores(i.vm)} cores`],
		['Memory', getMemory(i.vm)],
		['IP', ip || DASH],
		['Node', node || DASH],
		['Uptime', uptime(i.uptimeMinutes) || DASH],
	];
	const btn = (action: string, label: string, flag: number) => {
		const mine = busy === `${action}:${name}`;
		const off = !!busy || !(i.state & flag);
		return `<button type="button" class="gf-filter" data-vm-action="${action}" data-vm-name="${esc(name)}"${off ? ' disabled' : ''}${mine ? ' data-busy' : ''}>${mine ? `${label}…` : label}</button>`;
	};
	return `<li class="vm-card" data-tone="${phaseTone(i.phase)}"><div class="vm-card__head"><span class="st-dot"></span><span class="vm-card__name">${esc(name)}</span><span class="gf-badge" data-tone="${phaseTone(i.phase)}">${esc(i.phase)}</span>${i.isKedaManaged ? `<span class="gf-badge" data-tone="info">KEDA${i.runnerLabel ? ` · ${esc(i.runnerLabel)}` : ''}</span>` : ''}${i.mayHaveActiveJob ? '<span class="gf-badge" data-tone="warn">job may be running</span>' : ''}</div><dl class="vm-card__facts">${facts.map(([k, v]) => `<div><dt>${k}</dt><dd>${esc(v)}</dd></div>`).join('')}</dl><div class="vm-card__actions">${btn('start', 'Start', VMState.CAN_START)}${btn('stop', 'Stop', VMState.CAN_STOP)}${btn('restart', 'Restart', VMState.CAN_RESTART)}${btn('open', 'Open screen', VMState.CAN_CONNECT)}</div></li>`;
}

export function kasmCardHtml(k: KasmInfo, busy: string | null): string {
	const tone = phaseTone(k.phase);
	const btn = (action: string, label: string, on: boolean) => {
		const mine = busy === `kasm-${action}:${k.name}`;
		const off = !!busy || !on;
		return `<button type="button" class="gf-filter" data-kasm-action="${action}" data-vm-name="${esc(k.name)}"${off ? ' disabled' : ''}${mine ? ' data-busy' : ''}>${mine ? `${label}…` : label}</button>`;
	};
	const facts: [string, string][] = [
		['Image', k.image.split('/').pop() || DASH],
		['Egress', k.vpn ? 'VPN' : DASH],
	];
	return `<li class="vm-card" data-tone="${tone}"><div class="vm-card__head"><span class="st-dot"></span><span class="vm-card__name">${esc(k.name)}</span><span class="gf-badge" data-tone="${tone}">${esc(k.phase)}</span><span class="gf-badge" data-tone="info">Kasm</span></div><dl class="vm-card__facts">${facts.map(([a, b]) => `<div><dt>${a}</dt><dd>${esc(b)}</dd></div>`).join('')}</dl><div class="vm-card__actions">${btn('start', 'Start', k.phase === 'Stopped')}${btn('stop', 'Stop', k.phase !== 'Stopped')}${btn('open', 'Open', k.phase === 'Running')}</div></li>`;
}

const HOST_FACTS = ['OS', 'Hardware', 'Stream'];

/** A Vibeshine host from the inventory; its detail reads "OS · Hardware · Stream". */
export function hostCardHtml(m: MachineCard, state: string, tone: string): string {
	const parts = m.detail?.split(' · ') ?? [];
	const facts: [string, string][] =
		parts.length === HOST_FACTS.length
			? parts.map((p, i) => [HOST_FACTS[i], p])
			: m.detail
				? [['Detail', m.detail]]
				: [];
	const maint = m.status === 'maintenance' ? '<span class="gf-badge" data-tone="warn">Maintenance</span>' : '';
	return `<li class="vm-card" data-tone="${tone}"><div class="vm-card__head"><span class="st-dot"></span><span class="vm-card__name">${esc(m.name)}</span><span class="gf-badge" data-tone="${tone}" data-vm-host-state>${esc(state)}</span>${maint}</div><dl class="vm-card__facts">${facts.map(([a, b]) => `<div><dt>${a}</dt><dd>${esc(b)}</dd></div>`).join('')}</dl><div class="vm-card__actions"><a class="gf-filter vmd-open" href="/dashboard/vm/${encodeURIComponent(m.slug)}/">Open screen</a></div></li>`;
}
