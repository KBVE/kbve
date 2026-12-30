// @vitest-environment jsdom
import { describe, expect, it } from 'vitest';
import { CARDS, cardBodyHtml, cardView, patchBody, pendingBodyHtml } from './homeCards';

const edge = CARDS.find((c) => c.id === 'edge')!;

const mount = (html = pendingBodyHtml(edge)) => {
	const root = document.createElement('div');
	root.innerHTML = html;
	return root;
};

// What a reader sees, so jsdom's attribute serialisation does not matter.
const seen = (root: Element) => ({
	slots: [...root.querySelectorAll<HTMLElement>('[data-slot]')].map((n) => [
		n.querySelector('[data-l]')!.textContent,
		n.querySelector('[data-v]')!.textContent,
		(n.querySelector('[data-u]') as HTMLElement).hidden ? '' : n.querySelector('[data-u]')!.textContent,
		(n.querySelector('.svc-metric__value') as HTMLElement).style.getPropertyValue('--svc-metric'),
	]),
	extra: (root.querySelector('[data-svc-extra]') as HTMLElement).hidden
		? null
		: root.querySelector('[data-svc-extra]')!.textContent,
});

describe('patchBody', () => {
	it('fills the build-time nodes rather than replacing them', () => {
		const root = mount();
		const before = [...root.querySelectorAll('*')];
		const data = { operational: 2, total: 3, sweepMs: 10, failed: ['mail'] };
		patchBody(root, cardView(edge, 'degraded', data));
		expect([...root.querySelectorAll('[data-slot]')].every((n) => before.includes(n))).toBe(true);
		expect(seen(root)).toEqual(seen(mount(cardBodyHtml(edge, 'degraded', data))));
		expect(seen(root).extra).toContain('Failing: mail');
	});

	it('writes the rest colours at build time and moves only meaningful ones', () => {
		const root = mount();
		const rest = seen(root).slots.map((s) => s[3]);
		expect(rest).toEqual(['', '', '']);
		patchBody(root, cardView(edge, 'ok', { operational: 3, total: 3, sweepMs: 5 }));
		expect(seen(root).slots.map((s) => s[3])).toEqual([
			'',
			'var(--kbve-status-healthy)',
			'',
		]);
	});

	it('falls to dashes, not zeros, when the data goes away', () => {
		const root = mount();
		patchBody(root, cardView(edge, 'ok', { operational: 3, total: 3, sweepMs: 5 }));
		patchBody(root, cardView(edge, 'unavailable', null));
		expect(seen(root).slots.map((s) => s[1])).toEqual(['—', '—', '—']);
	});

	it('keeps a decimal figure’s places as it settles', () => {
		const grafana = CARDS.find((c) => c.id === 'grafana')!;
		const root = mount(pendingBodyHtml(grafana));
		patchBody(root, cardView(grafana, 'ok', { nodes: 1, cpuPercent: 9.8, memoryPercent: 9.2, pods: 196, namespaces: 41, peers: null, hosts: [] }));
		expect(seen(root).slots.map((s) => s[1])).toEqual(['1', '9.8', '9.2', '196', '41', '—']);
	});
});
