// @vitest-environment jsdom
import { beforeEach, describe, expect, it, vi } from 'vitest';

vi.mock('@/lib/supa', () => ({ initSupa: vi.fn(), getSupa: vi.fn() }));

import { $auth } from '@kbve/droid/state/auth';
import { INVENTORY_CACHE, bindInventory, type InventoryDeps } from './inventoryBind';

const flush = () => new Promise((r) => setTimeout(r, 0));

function page(): HTMLElement {
	document.body.innerHTML = `
	<section data-inventory data-or-view="loading">
		<dd data-iv-stat="items"></dd><dd data-iv-stat-note="items"></dd>
		<dd data-iv-stat="kinds"></dd><dd data-iv-stat-note="kinds"></dd><dd data-iv-stat="listed"></dd><dd data-iv-stat="units"></dd><div data-iv-mix></div>
		<label data-iv-search-box hidden><input data-iv-search /></label>
		<div data-iv-filters hidden></div>
		<p data-iv-error hidden><span data-iv-error-text></span><button data-iv-retry></button></p>
		<ul data-iv-grid data-sk></ul>
		<div data-iv-empty hidden><p data-iv-empty-text></p></div>
		<template data-iv-icon="default"><svg id="i-def"></svg></template>
	</section>`;
	return document.querySelector('[data-inventory]')!;
}

const ITEMS = [
	{ item_id: 'a', kind: 'store_item', ref: 'badge', qty: 1, nbt: { title: 'Founder badge' }, state: 'held', created_at: '2026-11-02T00:00:00Z' },
	{ item_id: 'b', kind: 'mc_item', ref: 'shield', qty: 2, nbt: {}, state: 'listing_escrow', created_at: '2026-11-01T00:00:00Z' },
];

const deps = (over: Partial<InventoryDeps> = {}): InventoryDeps => ({
	token: async () => 't',
	get: (async () => ITEMS) as InventoryDeps['get'],
	...over,
});

const signIn = async () => {
	$auth.set({ ...$auth.get(), tone: 'auth', id: 'u1' });
	for (let i = 0; i < 4; i++) await flush();
};

describe('bindInventory', () => {
	beforeEach(() => {
		localStorage.clear();
		$auth.set({ ...$auth.get(), tone: 'loading', id: '' });
	});

	it('fills stats, kind filters and the grid, then caches', async () => {
		const root = page();
		const off = bindInventory(root, deps(), async () => {});
		await signIn();
		expect(root.dataset['orView']).toBe('ready');
		expect(root.querySelector('[data-iv-stat="items"]')!.textContent).toBe('2');
		expect(root.querySelector('[data-iv-stat="listed"]')!.textContent).toBe('1');
		expect(root.querySelector('[data-iv-stat="units"]')!.textContent).toBe('3');
		expect(root.querySelectorAll('[data-iv-mix] .iv-bar__seg')).toHaveLength(2);
		const chips = [...root.querySelectorAll<HTMLElement>('[data-iv-filter]')].map((b) => b.dataset['ivFilter']);
		expect(chips).toEqual(['all', 'mc_item', 'store_item', 'listed']);
		expect(root.querySelector('[data-iv-grid]')!.textContent).toContain('Founder badge');
		expect(root.querySelector('#i-def')).not.toBeNull();
		expect(JSON.parse(localStorage.getItem(INVENTORY_CACHE)!).items).toHaveLength(2);
		off();
	});

	it('narrows by kind chip and by search', async () => {
		const root = page();
		const off = bindInventory(root, deps(), async () => {});
		await signIn();
		root.querySelector<HTMLButtonElement>('[data-iv-filter="listed"]')!.click();
		expect(root.querySelector('[data-iv-grid]')!.textContent).not.toContain('Founder badge');
		root.querySelector<HTMLButtonElement>('[data-iv-filter="all"]')!.click();
		const input = root.querySelector<HTMLInputElement>('[data-iv-search]')!;
		input.value = 'zzz';
		input.dispatchEvent(new Event('input', { bubbles: true }));
		expect(root.querySelector<HTMLElement>('[data-iv-empty]')!.hidden).toBe(false);
		expect(root.querySelector('[data-iv-empty-text]')!.textContent).toMatch(/^Nothing here matches/);
		off();
	});

	it('keeps the saved copy when the service fails', async () => {
		localStorage.setItem(INVENTORY_CACHE, JSON.stringify({ user_id: 'u1', items: ITEMS }));
		const root = page();
		const off = bindInventory(
			root,
			deps({ get: (async () => { throw new Error('HTTP 503'); }) as InventoryDeps['get'] }),
			async () => {},
		);
		await signIn();
		expect(root.querySelector('[data-iv-grid]')!.textContent).toContain('Founder badge');
		expect(root.querySelector('[data-iv-error-text]')!.textContent).toMatch(/last saved copy/);
		off();
	});

	it('gates a guest', async () => {
		const root = page();
		const off = bindInventory(root, deps(), async () => {});
		$auth.set({ ...$auth.get(), tone: 'anon', id: '' });
		await flush();
		expect(root.dataset['orView']).toBe('unauthenticated');
		off();
	});
});
