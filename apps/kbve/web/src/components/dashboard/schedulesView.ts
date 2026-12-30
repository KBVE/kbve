import type { SchedulePipeline } from '@kbve/proto/ci_registry-schema';

export const FEEDS = 'dashboard-feeds';

const MANAGE = 0x200;
const SUPERADMIN = 0x40000000;

/** dashboard-proxy plays a schedule for DASHBOARD_MANAGE staff or a superadmin. */
export const canRun = (staffPermissions: number): boolean =>
	(staffPermissions & MANAGE) !== 0 || (staffPermissions & SUPERADMIN) !== 0;

const BUSY = new Set(['created', 'waiting_for_resource', 'preparing', 'pending', 'running']);

export function lastRun(p: SchedulePipeline | undefined): { text: string; busy: boolean } {
	if (!p) return { text: 'Not run yet', busy: false };
	const busy = BUSY.has(p.status);
	return { text: `Pipeline #${p.id} ${busy ? 'is ' : ''}${p.status.replaceAll('_', ' ')}`, busy };
}
