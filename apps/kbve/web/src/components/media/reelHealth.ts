import type { ReelHealth } from './reelService';

export type HealthTone = 'ok' | 'warn' | 'crit' | '';

export interface HealthCell {
	value: string;
	note: string;
	tone: HealthTone;
	title: string;
}

export const HEALTH_CELLS = [
	['vpn', 'VPN'],
	['peers', 'Peers'],
	['cached', 'Cached'],
	['fetching', 'Fetching'],
] as const;

export type HealthId = (typeof HEALTH_CELLS)[number][0];

export const BLANK = '–';

const many = (n: number, one: string) => `${n} ${one}${n === 1 ? '' : 's'}`;

/** Every figure has its cell and one line under it, so none pushes another. */
export function healthCells(
	h: ReelHealth | null,
): Record<HealthId, HealthCell> {
	const blank = { value: BLANK, note: '', tone: '' as const, title: '' };
	if (!h) return { vpn: blank, peers: blank, cached: blank, fetching: blank };
	const exit = h.vpn_exit;
	const failing = h.vpn_fail_streak > 0;
	const rotated = h.port_rotations > 0;
	const trackers = many(h.trackers, 'tracker');
	return {
		vpn: {
			value: h.vpn_ok ? 'Up' : 'Down',
			tone: !h.vpn_ok ? 'crit' : failing ? 'warn' : 'ok',
			note: failing
				? `${many(h.vpn_fail_streak, 'check')} failed in a row`
				: exit
					? [exit.city, exit.country].filter(Boolean).join(', ')
					: '',
			title: failing
				? 'The swarm pauses while the VPN is unverified.'
				: exit
					? `Exit ${exit.public_ip}`
					: '',
		},
		peers: {
			value: h.inbound_ready ? 'Inbound' : 'Outbound only',
			tone: rotated ? 'warn' : '',
			note: rotated
				? `${many(h.port_rotations, 'port rotation')}, ${trackers}`
				: h.inbound_ready && h.forwarded_port
					? `Port ${h.forwarded_port}, ${trackers}`
					: trackers,
			title: rotated
				? 'Each VPN port rotation wipes the peer swarm, a likely cause of peers dropping.'
				: '',
		},
		cached: {
			value: String(h.counts.seeding),
			note: 'Cleared after 6 idle hours',
			tone: '',
			title: '',
		},
		fetching: {
			value: String(h.counts.leeching),
			note: h.counts.failed > 0 ? `${h.counts.failed} failed` : '',
			tone: h.counts.failed > 0 ? 'warn' : '',
			title: '',
		},
	};
}
