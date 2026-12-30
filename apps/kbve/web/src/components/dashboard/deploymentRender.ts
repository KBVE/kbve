import type { Deployment } from '@kbve/proto/vm-schema';
import { esc } from './html';

export const EMPTY_ROWS_HTML =
	'<tr><td colspan="9" class="empty">No deployments yet — deploy one above to start your history.</td></tr>';

export function formatDate(iso: string | null): string {
	if (!iso) return '—';
	const d = new Date(iso);
	if (Number.isNaN(d.getTime())) return iso;
	return d.toLocaleString();
}

function statusBadge(row: Deployment): {
	label: string;
	tone: 'live' | 'destroyed' | 'unsettled';
} {
	if (row.destroyed_at === null) return { label: 'live', tone: 'live' };
	if (row.credits_spent === null)
		return { label: row.destroy_reason ?? 'destroyed', tone: 'unsettled' };
	return { label: row.destroy_reason ?? 'destroyed', tone: 'destroyed' };
}

function rowHtml(row: Deployment): string {
	const badge = statusBadge(row);
	const credits =
		row.credits_spent === null ? '—' : row.credits_spent.toLocaleString();
	return (
		`<tr><td class="mono">${esc(row.vm_id)}</td>` +
		`<td class="mono">${esc(row.rootfs)}</td>` +
		`<td class="mono">${esc(row.http_port)}</td>` +
		`<td>${esc(row.visibility)}</td>` +
		`<td class="mono">${esc(row.vcpu_count)}vCPU / ${esc(row.mem_size_mib)}MiB</td>` +
		`<td class="small">${esc(formatDate(row.created_at))}</td>` +
		`<td class="small">${esc(formatDate(row.destroyed_at))}</td>` +
		`<td><span class="badge badge-${badge.tone}">${esc(badge.label)}</span></td>` +
		`<td class="mono">${esc(credits)}</td></tr>`
	);
}

const NO_LIVE_ROWS_HTML =
	'<tr><td colspan="9" class="empty">No live deployments.</td></tr>';

export function rowsHtml(
	rows: Deployment[],
	loading: boolean,
	{ failed = false, liveOnly = false } = {},
): string {
	if (rows.length === 0) {
		if (loading || failed) return '';
		return liveOnly ? NO_LIVE_ROWS_HTML : EMPTY_ROWS_HTML;
	}
	return rows.map(rowHtml).join('');
}
