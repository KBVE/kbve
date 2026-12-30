// @vitest-environment jsdom
import { beforeEach, describe, expect, it } from 'vitest';
import { mountCatalog } from './itemCatalogMount';

const tile = (name: string, rarity: string, types: string, price: number, primary: string, games = '') =>
	`<li class="cat__item" data-name="${name}" data-rarity="${rarity}" data-types="${types}" data-games="${games}" data-price="${price}" data-primary="${primary}"><a><span class="cat__name">${name}</span><span class="cat__type">${primary}</span></a></li>`;

function page(): HTMLElement {
	document.body.innerHTML = `<section data-cat>
		<form data-cat-controls hidden><input data-cat-q /><select data-cat-rarity><option value=""></option><option value="epic">e</option></select>
		<select data-cat-type><option value=""></option><option value="Food">f</option><option value="Weapon">w</option></select>
		<select data-cat-game><option value=""></option><option value="rareicon">r</option></select>
		<select data-cat-sort><option value="name"></option><option value="price-desc"></option></select>
		<span data-cat-count></span><button type="reset" data-cat-reset>Clear</button></form>
		<p data-cat-none hidden></p>
		<section data-cat-tier="mythic"><span data-cat-tier-n></span><ul class="cat__grid">${tile('Kiwi Jigsaw', 'mythic', 'Weapon Food', 666, 'Weapon')}${tile('Alchemist Stardust', 'mythic', 'Material', 10000, 'Material')}</ul></section>
		<section data-cat-tier="epic"><span data-cat-tier-n></span><ul class="cat__grid">${tile('Vampire Blood Gelato', 'epic', 'Food', 600, 'Food', 'rareicon')}</ul></section>
	</section>`;
	return document.querySelector('[data-cat]')!;
}

const visible = (root: HTMLElement) => [...root.querySelectorAll<HTMLElement>('.cat__item:not([hidden])')].map((li) => li.dataset['name']);
const change = (el: HTMLSelectElement, v: string) => {
	el.value = v;
	el.dispatchEvent(new Event('change', { bubbles: true }));
};

describe('mountCatalog', () => {
	beforeEach(() => history.replaceState(null, '', '/itemdb/'));

	it('shows its controls and the whole list', () => {
		const root = page();
		mountCatalog(root);
		expect(root.querySelector<HTMLElement>('[data-cat-controls]')!.hidden).toBe(false);
		expect(root.querySelector('[data-cat-count]')!.textContent).toBe('3');
	});

	it('filters by type, names the filtered type, hides empty tiers and keeps it in the URL', () => {
		const root = page();
		mountCatalog(root);
		change(root.querySelector('[data-cat-type]')!, 'Food');
		expect(visible(root)).toEqual(['Kiwi Jigsaw', 'Vampire Blood Gelato']);
		expect(root.querySelector('[data-name="Kiwi Jigsaw"] .cat__type')!.textContent).toBe('Food');
		expect(location.search).toBe('?type=Food');
		change(root.querySelector('[data-cat-game]')!, 'rareicon');
		expect(visible(root)).toEqual(['Vampire Blood Gelato']);
		expect(root.querySelector<HTMLElement>('[data-cat-tier="mythic"]')!.hidden).toBe(true);
		expect(root.querySelector('[data-cat-count]')!.textContent).toBe('1');
	});

	it('sorts within each tier and clears back to the start', () => {
		const root = page();
		mountCatalog(root);
		change(root.querySelector('[data-cat-sort]')!, 'price-desc');
		expect(visible(root)).toEqual(['Alchemist Stardust', 'Kiwi Jigsaw', 'Vampire Blood Gelato']);
		change(root.querySelector('[data-cat-rarity]')!, 'epic');
		(root.querySelector('[data-cat-reset]') as HTMLElement).click();
		expect(visible(root)).toHaveLength(3);
		expect(location.search).toBe('');
	});

	it('says so when nothing matches', () => {
		history.replaceState(null, '', '/itemdb/?q=nothing-like-this');
		const root = page();
		mountCatalog(root);
		expect(root.querySelector<HTMLElement>('[data-cat-none]')!.hidden).toBe(false);
	});
});
