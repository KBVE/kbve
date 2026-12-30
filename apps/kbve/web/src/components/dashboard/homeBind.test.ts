// @vitest-environment jsdom
import { beforeEach, describe, expect, it, vi } from 'vitest';

vi.mock('@/lib/supa', () => ({
	initSupa: vi.fn(),
	getSupa: vi.fn(),
	resolveStaffFlag: vi.fn(),
	SUPABASE_URL: 'https://sb.test',
	SUPABASE_ANON_KEY: 'anon',
}));
vi.mock('@/lib/dashProxyBase', () => ({ DASH_PROXY_BASE: '/dash' }));

import { bindServiceCards } from './homeBind';
import { CARDS, pendingBodyHtml } from './homeCards';
import { homeService as svc } from './homeService';

const flush = () => new Promise((r) => setTimeout(r, 0));

function rows(): HTMLElement {
	document.body.innerHTML = `<div data-home-cards>${CARDS.map(
		(c) => `<article data-card="${c.id}"><div data-svc-metrics>${pendingBodyHtml(c)}</div></article>`,
	).join('')}</div>`;
	return document.querySelector('[data-home-cards]')!;
}

describe('bindServiceCards', () => {
	let root: HTMLElement;
	const nodes = () => root.querySelector('[data-card="grafana"] [data-v]')!.textContent;
	beforeEach(() => {
		root = rows();
		svc.$isStaff.set(true);
		svc.$grafana.set(null);
		svc.$grafanaStatus.set('loading');
	});

	it('keeps the dashes of a failed card while it is asked again', async () => {
		const off = bindServiceCards(root);
		expect(nodes()).toBe('0');
		svc.$grafanaStatus.set('unavailable');
		await flush();
		expect(nodes()).toBe('—');
		svc.$grafanaStatus.set('loading');
		await flush();
		expect(nodes()).toBe('—');
		svc.$grafana.set({ nodes: 3, pods: 40, cpuPercent: 5, memoryPercent: 6, namespaces: 9, peers: null, hosts: [] } as never);
		svc.$grafanaStatus.set('ok');
		await flush();
		expect(nodes()).toBe('3');
		off();
	});

	it('starts at zero once staff is known, though the hidden card read unavailable', async () => {
		svc.$isStaff.set(false);
		svc.$grafanaStatus.set('unavailable');
		const off = bindServiceCards(root);
		svc.$isStaff.set(true);
		svc.$grafanaStatus.set('loading');
		await flush();
		expect(nodes()).toBe('0');
		off();
	});
});
