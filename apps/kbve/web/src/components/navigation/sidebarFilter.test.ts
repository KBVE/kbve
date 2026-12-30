// @vitest-environment jsdom
import { readFileSync } from 'node:fs';
import { beforeEach, describe, expect, it } from 'vitest';

const source = readFileSync('src/components/navigation/Sidebar.astro', 'utf8');
const script = source.match(
	/<script is:inline data-astro-rerun>([\s\S]*?)<\/script>/,
)?.[1];

const link = (label: string, vis?: string) =>
	`<li data-kbve-item><a data-kbve-link href="/${label.toLowerCase()}/"${
		vis ? ` data-auth-visibility="${vis}"` : ''
	}><span data-kbve-label>${label}</span></a></li>`;

const group = (id: string, links: string, vis?: string) =>
	`<li data-kbve-item${vis ? ` data-auth-visibility="${vis}"` : ''}>
		<details data-kbve-group data-kbve-group-id="${id}" data-kbve-top="true">
			<summary data-kbve-summary><span data-kbve-label>${id}</span></summary>
			<ul data-kbve-sublist>${links}</ul>
		</details>
	</li>`;

const html = document.documentElement;
const wrapper = (id: string) =>
	document
		.querySelector(`[data-kbve-group-id="${id}"]`)!
		.closest('li[data-kbve-item]')!;
const filtered = (el: Element) => el.hasAttribute('data-kbve-filtered');
const linkItem = (label: string) =>
	document.querySelector(`a[href="/${label.toLowerCase()}/"]`)!.closest('li')!;

const type = (q: string) => {
	const input = document.querySelector<HTMLInputElement>('[data-kbve-filter]')!;
	input.value = q;
	input.dispatchEvent(new Event('input'));
};
const observed = () => new Promise((r) => setTimeout(r, 0));

beforeEach(() => {
	for (const a of ['data-auth-tone', 'data-session-hint', 'data-staff-hint'])
		html.removeAttribute(a);
	localStorage.clear();
	window.matchMedia = (() => ({ matches: true })) as never;
	document.body.innerHTML = `<style>
		[data-kbve-filtered] { display: none !important; }
		li[data-auth-visibility], a[data-auth-visibility] { display: none; }
		html[data-auth-tone='auth'] li[data-auth-visibility='auth'] { display: block; }
	</style>
	<nav data-kbve-sidebar-root data-kbve-rail="expanded">
		<input data-kbve-filter />
		<div data-kbve-sidebar-scroll><ul>
			${group('store', link('Orders') + link('Wallet'), 'auth')}
			${group('media', link('Overview') + link('Reel', 'staff'))}
		</ul></div>
	</nav>`;
	delete (window as { __kbveSidebarBound?: boolean }).__kbveSidebarBound;
	new Function(script!)();
});

describe('sidebar filter and the auth gate', () => {
	it('finds the inline script', () => expect(script).toBeTruthy());

	it('a gated group the filter hid comes back when a later query matches it', () => {
		html.setAttribute('data-auth-tone', 'auth');
		type('zzzz');
		expect(filtered(wrapper('store'))).toBe(true);
		type('orders');
		expect(filtered(wrapper('store'))).toBe(false);
		expect(filtered(linkItem('Orders'))).toBe(false);
	});

	it('a link the visitor cannot see is no match', () => {
		html.setAttribute('data-auth-tone', 'anon');
		type('reel');
		expect(filtered(linkItem('Reel'))).toBe(true);
		expect(filtered(wrapper('media'))).toBe(true);
		type('orders');
		expect(filtered(wrapper('store'))).toBe(true);
	});

	it('the filter runs again when auth resolves after the visitor typed', async () => {
		type('reel');
		expect(filtered(wrapper('media'))).toBe(true);
		html.setAttribute('data-auth-tone', 'staff');
		await observed();
		expect(filtered(linkItem('Reel'))).toBe(false);
		expect(filtered(wrapper('media'))).toBe(false);
	});

	it('a stored session shows its gated groups before auth answers', () => {
		html.setAttribute('data-session-hint', '');
		type('orders');
		expect(filtered(wrapper('store'))).toBe(false);
		type('reel');
		expect(filtered(wrapper('media'))).toBe(true);
	});
});
