// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { bindSiteGraph } from './siteGraphLoad';

const settle = () => new Promise((r) => setTimeout(r, 0));
const COLLAPSED = 'data-right-sidebar-collapsed';

describe('bindSiteGraph', () => {
	let host: HTMLElement;
	let wide: EventTarget & { matches: boolean };
	let mount: ReturnType<typeof vi.fn<(host: HTMLElement, slug: string) => void>>;
	let load: ReturnType<typeof vi.fn>;
	let unbind: () => void;

	const openPanel = () => {
		document.documentElement.setAttribute(COLLAPSED, 'false');
		window.dispatchEvent(new CustomEvent('panel-open', { detail: { id: 'right' } }));
	};

	beforeEach(() => {
		document.documentElement.setAttribute(COLLAPSED, 'true');
		host = document.createElement('div');
		host.dataset.currentSlug = 'osrs/coal';
		wide = Object.assign(new EventTarget(), { matches: true });
		vi.stubGlobal('matchMedia', () => wide);
		mount = vi.fn();
		load = vi.fn(() => Promise.resolve({ mountSiteGraph: mount }));
	});

	afterEach(() => {
		unbind();
		vi.unstubAllGlobals();
	});

	it('waits for the sidebar to open, then loads once', async () => {
		unbind = bindSiteGraph(host, load as never);
		await settle();
		expect(load).not.toHaveBeenCalled();
		openPanel();
		await settle();
		openPanel();
		await settle();
		expect(load).toHaveBeenCalledTimes(1);
		expect(mount).toHaveBeenCalledWith(host, 'osrs/coal');
	});

	it('loads at once for a visitor who left the sidebar open', async () => {
		document.documentElement.setAttribute(COLLAPSED, 'false');
		unbind = bindSiteGraph(host, load as never);
		await settle();
		expect(mount).toHaveBeenCalledTimes(1);
	});

	it('waits for a wide enough window', async () => {
		wide.matches = false;
		unbind = bindSiteGraph(host, load as never);
		openPanel();
		await settle();
		expect(load).not.toHaveBeenCalled();
		wide.matches = true;
		wide.dispatchEvent(new Event('change'));
		await settle();
		expect(mount).toHaveBeenCalledTimes(1);
	});
});
