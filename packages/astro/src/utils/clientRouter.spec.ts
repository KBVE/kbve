import { afterEach, describe, expect, it, vi } from 'vitest';
import { onMount } from './clientRouter';

const pageshow = (persisted: boolean) => {
	const e = new Event('pageshow');
	Object.defineProperty(e, 'persisted', { value: persisted });
	window.dispatchEvent(e);
};
const leave = () => window.dispatchEvent(new Event('pagehide'));
const reveal = () => {
	window.dispatchEvent(new Event('pagereveal'));
	document.dispatchEvent(new Event('pagereveal'));
};

describe('onMount', () => {
	afterEach(leave);

	it('runs once for a fresh document', () => {
		const init = vi.fn();
		onMount(init);
		reveal();
		pageshow(false);
		expect(init).toHaveBeenCalledTimes(1);
	});

	it('runs once for each bfcache restore, after one cleanup', () => {
		const cleanup = vi.fn();
		const init = vi.fn(() => cleanup);
		onMount(init);
		reveal();
		pageshow(false);

		for (const restores of [1, 2]) {
			leave();
			pageshow(true);
			reveal();
			expect(init).toHaveBeenCalledTimes(restores + 1);
			expect(cleanup).toHaveBeenCalledTimes(restores);
		}
	});

	it('runs again after an Astro client router swap', () => {
		const cleanup = vi.fn();
		const init = vi.fn(() => cleanup);
		onMount(init);
		document.dispatchEvent(new Event('astro:before-swap'));
		document.dispatchEvent(new Event('astro:after-swap'));
		expect(init).toHaveBeenCalledTimes(2);
		expect(cleanup).toHaveBeenCalledTimes(1);
	});
});
