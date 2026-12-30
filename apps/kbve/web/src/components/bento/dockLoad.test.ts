// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from 'vitest';
import { bindBentoDock } from './dockLoad';

const settle = () => new Promise((r) => setTimeout(r, 0));

describe('bindBentoDock', () => {
	afterEach(() => {
		document.body.innerHTML = '';
	});

	it.each([
		['mounts beside a bento grid', '<div data-bento-page="btc"></div>', 1],
		['loads nothing on any other page', '<main></main>', 0],
	])('%s', async (_, html, times) => {
		document.body.innerHTML = html;
		const mountBentoDock = vi.fn();
		const load = vi.fn(() => Promise.resolve({ mountBentoDock }));
		bindBentoDock(document.createElement('div'), load);
		await settle();
		expect(load).toHaveBeenCalledTimes(times);
		expect(mountBentoDock).toHaveBeenCalledTimes(times);
	});
});
