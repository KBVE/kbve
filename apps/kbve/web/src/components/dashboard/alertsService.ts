import { createAlertsStore } from '@kbve/dash';
import { sessionDashGet } from './dashClient';

const { $range, firing } = createAlertsStore(sessionDashGet);

export const $alertsRange = $range;
export const $alertsFiring = firing.$data;
export const $alertsFiringStatus = firing.$status;
export const fetchAlertsFiring = firing.fetch;

export function severityColor(sev: string): string {
	const s = sev.toLowerCase();
	if (s === 'critical') return 'var(--kbve-status-critical)';
	if (s === 'warning') return 'var(--kbve-status-warning)';
	if (s === 'info') return 'var(--kbve-status-info)';
	return 'var(--kbve-status-neutral)';
}

export function severityTextClass(sev: string): string {
	const s = sev.toLowerCase();
	if (s === 'critical') return 'text-red-500';
	if (s === 'warning') return 'text-amber-500';
	if (s === 'info') return 'text-blue-400';
	return 'text-gray-400';
}
