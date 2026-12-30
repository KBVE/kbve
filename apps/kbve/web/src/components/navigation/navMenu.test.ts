// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { atom } from 'nanostores';
import { bindNavMenus, bindNavStaff } from './navMenu';

// The shape NavMenu.astro renders, cut to what the controller reads.
const menu = (label: string) => `
	<div class="dnav" data-nav-menu>
		<button class="dnav__trigger" aria-expanded="false" aria-label="${label}">
			<svg class="dnav__chevron"></svg>
		</button>
		<div class="dnav__scrim" hidden></div>
		<div class="dnav__panel" hidden>
			<button class="dnav__panel-close"></button>
			<a class="dnav__row" id="top" href="#top" data-nav-enter="">Top</a>
			<a class="dnav__row" id="edge" href="#edge" data-nav-enter="" data-nav-staff hidden>Edge</a>
			<div class="dnav__group">
				<button class="dnav__row" data-nav-key="A" data-nav-parent="" data-nav-enter="A" aria-expanded="false">
					<svg class="dnav__row-chevron"></svg>
				</button>
				<div class="dnav__sublist" hidden>
					<a class="dnav__row" href="#sub" data-nav-enter="A">Sub</a>
					<button class="dnav__row" data-nav-key="A/B" data-nav-parent="A" data-nav-enter="A/B" aria-expanded="false"></button>
					<div class="dnav__sublist" hidden></div>
				</div>
			</div>
			<div class="dnav__phone">
				<button class="dnav__row" data-nav-key="P" data-nav-parent="" aria-expanded="false"></button>
				<div class="dnav__sublist" hidden></div>
			</div>
		</div>
	</div>`;

let hoverable = false;
let onChange: () => void = () => {};
let unbind: () => void = () => {};

const $ = (sel: string) => document.querySelector<HTMLElement>(sel)!;
const key = (k: string) => $(`[data-nav-key="${k}"]`);
const list = (k: string) => key(k).nextElementSibling as HTMLElement;
const enter = (el: Element) => el.dispatchEvent(new MouseEvent('mouseenter'));
const leave = (el: Element) => el.dispatchEvent(new MouseEvent('mouseleave'));
const escape = () =>
	window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }));
const pointerdown = (el: Element) =>
	el.dispatchEvent(new Event('pointerdown', { bubbles: true }));
const isOpen = () => !$('.dnav__panel').hidden;

const setup = () => {
	unbind = bindNavMenus(document.body);
};

beforeEach(() => {
	vi.useFakeTimers();
	hoverable = false;
	vi.stubGlobal('matchMedia', () => ({
		get matches() {
			return hoverable;
		},
		addEventListener: (_: string, fn: () => void) => (onChange = fn),
	}));
	document.body.innerHTML = `${menu('One')}<p id="outside"></p>`;
});

afterEach(() => {
	unbind();
	vi.useRealTimers();
	vi.unstubAllGlobals();
});

describe('a menu', () => {
	it('opens and closes from its trigger', () => {
		setup();
		$('.dnav__trigger').click();
		expect(isOpen()).toBe(true);
		expect($('.dnav__trigger').getAttribute('aria-expanded')).toBe('true');
		expect(
			$('.dnav__chevron').classList.contains('dnav__chevron--open'),
		).toBe(true);
		$('.dnav__trigger').click();
		expect(isOpen()).toBe(false);
		expect($('.dnav__trigger').getAttribute('aria-expanded')).toBe('false');
	});

	it('opens for a click made before it was bound', () => {
		$('.dnav__trigger').setAttribute('data-pending', '');
		setup();
		expect(isOpen()).toBe(true);
		expect($('.dnav__trigger').hasAttribute('data-pending')).toBe(false);
		expect($('.dnav__trigger').hasAttribute('data-ready')).toBe(true);
	});

	it.each([
		['Escape', () => escape()],
		['a press outside', () => pointerdown($('#outside'))],
		['the scrim', () => $('.dnav__scrim').click()],
		['the close button', () => $('.dnav__panel-close').click()],
		['following a link', () => $('#top').click()],
	])('closes on %s, its branches with it', (_, act) => {
		setup();
		$('.dnav__trigger').click();
		key('A').click();
		act();
		expect(isOpen()).toBe(false);
		expect($('.dnav__scrim').hidden).toBe(true);
		expect(list('A').hidden).toBe(true);
	});

	it('stays open on a press inside it', () => {
		setup();
		$('.dnav__trigger').click();
		pointerdown(key('A'));
		expect(isOpen()).toBe(true);
	});

	it('gives focus back to the trigger when Escape closes it from inside', () => {
		setup();
		$('.dnav__trigger').click();
		$('#top').focus();
		escape();
		expect(document.activeElement).toBe($('.dnav__trigger'));
	});

	it('leaves focus alone when Escape finds it elsewhere', () => {
		setup();
		$('.dnav__trigger').click();
		escape();
		expect(document.activeElement).toBe(document.body);
	});

	it('answers nothing once unbound', () => {
		setup();
		unbind();
		$('.dnav__trigger').click();
		expect(isOpen()).toBe(false);
	});

	it('moves apart from its neighbours', () => {
		document.body.innerHTML = menu('One') + menu('Two');
		setup();
		$('.dnav__trigger').click();
		const [one, two] = document.querySelectorAll<HTMLElement>('.dnav__panel');
		expect(one.hidden).toBe(false);
		expect(two.hidden).toBe(true);
	});
});

describe('a branch', () => {
	it('expands and folds, one at a time, keeping its parent open', () => {
		setup();
		$('.dnav__trigger').click();
		key('A').click();
		expect(list('A').hidden).toBe(false);
		expect(key('A').getAttribute('aria-expanded')).toBe('true');
		key('A/B').click();
		expect(list('A').hidden).toBe(false);
		expect(list('A/B').hidden).toBe(false);
		key('A/B').click();
		expect(list('A').hidden).toBe(false);
		expect(list('A/B').hidden).toBe(true);
		key('P').click();
		expect(list('A').hidden).toBe(true);
		expect(list('P').hidden).toBe(false);
		key('P').click();
		expect(list('P').hidden).toBe(true);
	});
});

describe('a pointer that hovers', () => {
	beforeEach(() => {
		hoverable = true;
		setup();
	});

	it('opens the menu and its branches without a scrim', () => {
		enter($('.dnav__trigger'));
		expect(isOpen()).toBe(true);
		expect($('.dnav__scrim').hidden).toBe(true);
		enter(key('A'));
		expect(list('A').hidden).toBe(false);
		enter($('#top'));
		expect(list('A').hidden).toBe(true);
	});

	it('closes a moment after leaving, unless it comes back', () => {
		enter($('.dnav__trigger'));
		leave($('.dnav'));
		vi.advanceTimersByTime(199);
		expect(isOpen()).toBe(true);
		enter($('.dnav'));
		vi.advanceTimersByTime(500);
		expect(isOpen()).toBe(true);
		leave($('.dnav'));
		vi.advanceTimersByTime(200);
		expect(isOpen()).toBe(false);
	});

	it('gets the scrim if it stops being able to hover', () => {
		enter($('.dnav__trigger'));
		hoverable = false;
		onChange();
		expect($('.dnav__scrim').hidden).toBe(false);
	});
});

describe('touch', () => {
	it('opens nothing on an emulated mouseenter', () => {
		setup();
		enter($('.dnav__trigger'));
		expect(isOpen()).toBe(false);
		$('.dnav__trigger').click();
		expect($('.dnav__scrim').hidden).toBe(false);
		enter(key('A'));
		expect(list('A').hidden).toBe(true);
	});
});

describe('staff rows', () => {
	it('show only while the visitor is staff', () => {
		const staff = atom(false);
		const off = bindNavStaff(document, staff);
		expect($('#edge').hidden).toBe(true);
		staff.set(true);
		expect($('#edge').hidden).toBe(false);
		expect($('#top').hidden).toBe(false);
		staff.set(false);
		expect($('#edge').hidden).toBe(true);
		off();
	});
});
