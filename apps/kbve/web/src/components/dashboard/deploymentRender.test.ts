import { describe, it, expect } from 'vitest';
import { EMPTY_ROWS_HTML, rowsHtml } from './deploymentRender';
import type { Deployment } from '@kbve/proto/vm-schema';

const row = (over: Partial<Deployment> = {}): Deployment => ({
	id: 1,
	vm_id: 'vm-1',
	rootfs: 'alpine',
	entrypoint: '/x',
	http_port: 8080,
	visibility: 'public',
	vcpu_count: 2,
	mem_size_mib: 512,
	idle_ttl_secs: 60,
	created_at: '2026-01-01T00:00:00Z',
	destroyed_at: null,
	destroy_reason: null,
	credits_spent: null,
	...over,
});

describe('rowsHtml', () => {
	it('shows the empty state only when not loading', () => {
		expect(rowsHtml([], false)).toBe(EMPTY_ROWS_HTML);
		expect(rowsHtml([], true)).toBe('');
	});

	it('claims an empty history only when the fetch says so', () => {
		expect(rowsHtml([], false, { failed: true })).toBe('');
		const live = rowsHtml([], false, { liveOnly: true });
		expect(live).toContain('No live deployments');
		expect(live).not.toContain('No deployments yet');
	});

	it('escapes server-supplied strings', () => {
		const html = rowsHtml([row({ vm_id: '<img onerror=x>' })], false);
		expect(html).not.toContain('<img');
		expect(html).toContain('&lt;img');
	});

	it('tones the badge by settlement', () => {
		expect(rowsHtml([row()], false)).toContain('badge-live');
		const gone = { destroyed_at: '2026-01-02T00:00:00Z', destroy_reason: 'crash' };
		expect(rowsHtml([row(gone)], false)).toContain('badge-unsettled');
		expect(rowsHtml([row({ ...gone, credits_spent: 3 })], false)).toContain(
			'badge-destroyed',
		);
	});

	it('renders a dash for unbilled credits', () => {
		expect(rowsHtml([row()], false)).toContain('<td class="mono">—</td>');
	});
});
