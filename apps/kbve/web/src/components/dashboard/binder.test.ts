// @vitest-environment jsdom
import { describe, it, expect, vi, afterEach } from 'vitest';
import { atom } from 'nanostores';
import {
	bindOnLoad,
	listen,
	placeholder,
	scheduler,
	setHtml,
	setRows,
} from './binder';

describe('scheduler', () => {
	it('coalesces calls in one tick into one run', async () => {
		const run = vi.fn();
		const schedule = scheduler(run);
		schedule();
		schedule();
		schedule();
		expect(run).not.toHaveBeenCalled();
		await Promise.resolve();
		expect(run).toHaveBeenCalledTimes(1);
	});

	it('runs again for a later tick', async () => {
		const run = vi.fn();
		const schedule = scheduler(run);
		schedule();
		await Promise.resolve();
		schedule();
		await Promise.resolve();
		expect(run).toHaveBeenCalledTimes(2);
	});
});

describe('setHtml', () => {
	it('leaves identical markup untouched so animations are not restarted', () => {
		const el = document.createElement('div');
		setHtml(el, '<i>a</i>');
		const child = el.firstChild;
		setHtml(el, '<i>a</i>');
		expect(el.firstChild).toBe(child);
		setHtml(el, '<i>b</i>');
		expect(el.innerHTML).toBe('<i>b</i>');
	});
});

describe('listen', () => {
	it('fires on any atom and stops after unsubscribe', () => {
		const a = atom(0);
		const b = atom(0);
		const fn = vi.fn();
		const off = listen([a, b], fn);
		a.set(1);
		b.set(1);
		expect(fn).toHaveBeenCalledTimes(2);
		off();
		a.set(2);
		expect(fn).toHaveBeenCalledTimes(2);
	});
});

describe('bindOnLoad', () => {
	const disposers: Array<() => void> = [];
	const mountOnLoad = (...args: Parameters<typeof bindOnLoad>) => {
		const d = bindOnLoad(...args);
		disposers.push(d);
		return d;
	};
	afterEach(() => {
		disposers.splice(0).forEach((d) => d());
		document.body.innerHTML = '';
	});

	it('binds a root already in the page and unbinds on dispose', () => {
		document.body.innerHTML = '<div id="r"></div>';
		const unbind = vi.fn();
		const bind = vi.fn(() => unbind);
		const dispose = mountOnLoad('#r', bind);
		expect(bind).toHaveBeenCalledWith(document.getElementById('r'));
		dispose();
		expect(unbind).toHaveBeenCalledTimes(1);
	});

	it('does nothing when the page has no root', () => {
		const bind = vi.fn(() => () => {});
		mountOnLoad('#missing', bind);
		document.dispatchEvent(new Event('astro:page-load'));
		expect(bind).not.toHaveBeenCalled();
	});

	it('does not bind twice when page-load follows the immediate bind', () => {
		document.body.innerHTML = '<div id="r"></div>';
		const bind = vi.fn(() => () => {});
		mountOnLoad('#r', bind);
		document.dispatchEvent(new Event('astro:page-load'));
		document.dispatchEvent(new Event('astro:page-load'));
		expect(bind).toHaveBeenCalledTimes(1);
	});

	it('unbinds before a swap and rebinds the new root after it', () => {
		document.body.innerHTML = '<div id="r"></div>';
		const unbind = vi.fn();
		const bind = vi.fn(() => unbind);
		mountOnLoad('#r', bind);

		document.dispatchEvent(new Event('astro:before-swap'));
		expect(unbind).toHaveBeenCalledTimes(1);

		document.body.innerHTML = '<div id="r"></div>';
		document.dispatchEvent(new Event('astro:page-load'));
		expect(bind).toHaveBeenCalledTimes(2);
		expect(bind).toHaveBeenLastCalledWith(document.getElementById('r'));
	});

	it('does not rebind after a swap to a page without the root', () => {
		document.body.innerHTML = '<div id="r"></div>';
		const bind = vi.fn(() => () => {});
		mountOnLoad('#r', bind);
		document.dispatchEvent(new Event('astro:before-swap'));
		document.body.innerHTML = '';
		document.dispatchEvent(new Event('astro:page-load'));
		expect(bind).toHaveBeenCalledTimes(1);
	});

	it('replaces an earlier registration of the same selector', () => {
		document.body.innerHTML = '<div id="r"></div>';
		const unbindA = vi.fn();
		mountOnLoad('#r', () => unbindA);
		const bindB = vi.fn(() => () => {});
		mountOnLoad('#r', bindB);
		expect(unbindA).toHaveBeenCalledTimes(1);
		document.dispatchEvent(new Event('astro:page-load'));
		expect(bindB).toHaveBeenCalledTimes(1);
	});

	it('stops listening after dispose', () => {
		document.body.innerHTML = '<div id="r"></div>';
		const bind = vi.fn(() => () => {});
		const dispose = mountOnLoad('#r', bind);
		dispose();
		document.dispatchEvent(new Event('astro:page-load'));
		expect(bind).toHaveBeenCalledTimes(1);
	});
});

describe('setRows', () => {
	it('keeps the rows that did not change', () => {
		const ul = document.createElement('ul');
		ul.innerHTML = '<li>a</li><li>b</li><li>c</li>';
		const [a, b] = Array.from(ul.children);
		setRows(ul, '<li>a</li><li>B</li>');
		expect(ul.innerHTML).toBe('<li>a</li><li>B</li>');
		expect(ul.children[0]).toBe(a);
		expect(ul.children[1]).not.toBe(b);
	});

	it('appends rows past the old end', () => {
		const ul = document.createElement('ul');
		setRows(ul, '<li>a</li><li>b</li>');
		expect(ul.children).toHaveLength(2);
	});
});

describe('placeholder', () => {
	it('holds placeholders and hides the note while waiting', () => {
		const ul = document.createElement('ul');
		const p = document.createElement('p');
		placeholder(ul, p, true, 0, 'None');
		expect(ul.hasAttribute('data-sk')).toBe(true);
		expect(p.hidden).toBe(true);
		placeholder(ul, p, false, 0, 'None');
		expect(ul.hasAttribute('data-sk')).toBe(false);
		expect(p.hidden).toBe(false);
		expect(p.textContent).toBe('None');
		placeholder(ul, p, false, 3, 'None');
		expect(p.hidden).toBe(true);
	});
});
