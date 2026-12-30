// @vitest-environment jsdom
import { beforeEach, describe, expect, it } from 'vitest';
import { RECENT_KEY, bindPortal, matches, pushRecent } from './portalBind';

function page(): HTMLElement {
	document.body.innerHTML = `
	<section data-portal>
		<input data-pt-find />
		<p data-pt-status></p>
		<div data-pt-recent hidden><ul data-pt-recent-list></ul></div><p data-pt-recent-none></p>
		<section data-pt-group><span data-pt-count>2</span>
			<li data-pt-item data-pt-text="argo deployments infrastructure"><a data-pt-link href="/dashboard/argo/"><span class="pt-link__title">Argo</span><span class="pt-link__copy">x</span></a></li>
			<li data-pt-item data-pt-text="grafana cluster metrics infrastructure"><a data-pt-link href="/dashboard/grafana/"><span class="pt-link__title">Grafana</span></a></li>
		</section>
		<section data-pt-group><span data-pt-count>1</span>
			<li data-pt-item data-pt-text="orders receipts store"><a data-pt-link href="/dashboard/orders/">Orders</a></li>
		</section>
		<p data-pt-none hidden></p>
	</section>`;
	return document.querySelector('[data-portal]')!;
}

const type = (root: HTMLElement, v: string) => {
	const i = root.querySelector<HTMLInputElement>('[data-pt-find]')!;
	i.value = v;
	i.dispatchEvent(new Event('input'));
	return i;
};

describe('portal', () => {
	beforeEach(() => localStorage.clear());

	it('matches every word, in any order', () => {
		expect(matches('grafana cluster metrics', 'metrics graf')).toBe(true);
		expect(matches('grafana cluster metrics', 'argo')).toBe(false);
	});

	it('keeps the recent list unique, newest first, five long', () => {
		let l: string[] = [];
		for (const h of ['a', 'b', 'c', 'a', 'd', 'e', 'f']) l = pushRecent(l, h);
		expect(l).toEqual(['f', 'e', 'd', 'a', 'c']);
	});

	it('filters rows, hides empty groups and counts what is left', () => {
		const root = page();
		const off = bindPortal(root);
		type(root, 'metrics');
		const groups = root.querySelectorAll<HTMLElement>('[data-pt-group]');
		expect(groups[0]!.hidden).toBe(false);
		expect(groups[0]!.querySelector('[data-pt-count]')!.textContent).toBe('1');
		expect(groups[1]!.hidden).toBe(true);
		expect(root.querySelector('[data-pt-status]')!.textContent).toMatch(/^1 match/);
		type(root, 'zzz');
		expect(root.querySelector<HTMLElement>('[data-pt-none]')!.hidden).toBe(false);
		off();
	});

	it('opens the first match on Enter and remembers it', () => {
		const root = page();
		const off = bindPortal(root);
		let went = '';
		root.addEventListener('click', (e) => {
			went = (e.target as HTMLAnchorElement).getAttribute('href') ?? '';
			e.preventDefault();
		});
		const i = type(root, 'receipts');
		i.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true }));
		expect(went).toBe('/dashboard/orders/');
		expect(JSON.parse(localStorage.getItem(RECENT_KEY)!)).toEqual(['/dashboard/orders/']);
		off();
	});

	it('shows recently opened dashboards as chips', () => {
		localStorage.setItem(RECENT_KEY, JSON.stringify(['/dashboard/grafana/', '/gone/', '/dashboard/argo/']));
		const root = page();
		const off = bindPortal(root);
		const box = root.querySelector<HTMLElement>('[data-pt-recent]')!;
		expect(box.hidden).toBe(false);
		const chips = box.querySelectorAll('a');
		expect([...chips].map((a) => a.getAttribute('href'))).toEqual(['/dashboard/grafana/', '/dashboard/argo/']);
		expect(box.querySelector('.pt-link__copy')).toBeNull();
		off();
	});
});
