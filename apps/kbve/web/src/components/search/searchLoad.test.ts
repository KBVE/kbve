// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { bindSearch, SEARCH_OPEN } from './searchLoad';

const settle = () => new Promise((r) => setTimeout(r, 0));

describe('bindSearch', () => {
	let host: HTMLElement;
	let opened: ReturnType<typeof vi.fn<(typed: string) => void>>;
	let mount: ReturnType<typeof vi.fn<(host: HTMLElement) => void>>;
	let release: () => void;
	let load: ReturnType<typeof vi.fn>;
	let unbind: () => void;
	const onOpen = (e: Event) => opened((e as CustomEvent<string>).detail);

	const press = (key: string, init: KeyboardEventInit = {}, on: EventTarget = document.body) => {
		const e = new KeyboardEvent('keydown', {
			key,
			bubbles: true,
			cancelable: true,
			...init,
		});
		on.dispatchEvent(e);
		return e;
	};

	beforeEach(() => {
		document.body.innerHTML =
			'<div id="host"></div><input id="field" /><button data-kbve-search-trigger></button>';
		host = document.querySelector('#host')!;
		opened = vi.fn();
		// The palette listens from the moment it is mounted, not before.
		mount = vi.fn(() => window.addEventListener(SEARCH_OPEN, onOpen));
		load = vi.fn(
			() =>
				new Promise((resolve) => {
					release = () => resolve({ mountSearchPalette: mount });
				}),
		);
		unbind = bindSearch(host, load as never);
	});

	afterEach(() => {
		unbind();
		window.removeEventListener(SEARCH_OPEN, onOpen);
		vi.restoreAllMocks();
	});

	it('loads nothing until it is used', () => {
		press('a');
		expect(load).not.toHaveBeenCalled();
	});

	it.each([
		['Ctrl+K', 'k', { ctrlKey: true }],
		['Cmd+K', 'k', { metaKey: true }],
		['/', '/', {}],
	])('%s opens the palette', async (_, key, init) => {
		expect(press(key, init).defaultPrevented).toBe(true);
		release();
		await settle();
		expect(mount).toHaveBeenCalledWith(host);
		expect(opened).toHaveBeenCalledTimes(1);
	});

	it('hands over what was typed while it loaded', async () => {
		press('/');
		for (const key of ['o', 'r', 'e']) press(key);
		release();
		await settle();
		expect(opened).toHaveBeenCalledWith('ore');
	});

	it('leaves / to a field, and any key something else took', () => {
		press('/', {}, document.querySelector('#field')!);
		const taken = (e: Event) => e.preventDefault();
		document.body.addEventListener('keydown', taken);
		press('k', { ctrlKey: true });
		document.body.removeEventListener('keydown', taken);
		expect(load).not.toHaveBeenCalled();
	});

	it.each([
		['Escape', {}],
		['k', { ctrlKey: true }],
	])('%s before it arrives keeps it closed', async (key, init) => {
		press('/');
		press(key, init);
		release();
		await settle();
		expect(mount).toHaveBeenCalled();
		expect(opened).not.toHaveBeenCalled();
	});

	it('stops listening once the palette listens for itself', async () => {
		window.dispatchEvent(new CustomEvent(SEARCH_OPEN));
		release();
		await settle();
		press('k', { ctrlKey: true });
		expect(load).toHaveBeenCalledTimes(1);
	});

	it('tries again after a failed load', async () => {
		vi.spyOn(console, 'error').mockImplementation(() => {});
		load.mockRejectedValueOnce(new Error('offline'));
		press('/');
		await settle();
		press('/');
		release();
		await settle();
		expect(opened).toHaveBeenCalledTimes(1);
	});

	it('warms the chunk when the trigger is hovered', () => {
		document
			.querySelector('[data-kbve-search-trigger]')!
			.dispatchEvent(new Event('pointerenter'));
		expect(load).toHaveBeenCalledTimes(1);
		expect(mount).not.toHaveBeenCalled();
	});
});
