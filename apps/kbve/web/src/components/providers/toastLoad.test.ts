// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { $toasts, addToast, removeToast } from '@kbve/droid/state/toasts';
import { bindToasts } from './toastLoad';

const settle = () => new Promise((r) => setTimeout(r, 0));
const toast = (id: string) => ({ id, message: id, severity: 'info' as const });

describe('bindToasts', () => {
	let host: HTMLElement;
	let mount: ReturnType<typeof vi.fn<(host: HTMLElement) => void>>;
	let load: ReturnType<typeof vi.fn>;
	let unbind: () => void;

	beforeEach(() => {
		$toasts.set({});
		window.__kbveToastQueue = undefined;
		host = document.createElement('div');
		mount = vi.fn();
		load = vi.fn(() => Promise.resolve({ mountDroidOverlays: mount }));
	});

	afterEach(() => {
		unbind();
		vi.restoreAllMocks();
	});

	it('loads nothing on a page without a toast', async () => {
		unbind = bindToasts(host, load as never);
		await settle();
		expect(load).not.toHaveBeenCalled();
	});

	it('loads once for the first toasts, and leaves them in the queue', async () => {
		unbind = bindToasts(host, load as never);
		addToast(toast('a'));
		addToast(toast('b'));
		await settle();
		expect(mount).toHaveBeenCalledTimes(1);
		expect(window.__kbveToastQueue?.map((t) => t.id)).toEqual(['a', 'b']);
	});

	it('loads for a toast sent before it was bound', async () => {
		addToast(toast('early'));
		unbind = bindToasts(host, load as never);
		await settle();
		expect(mount).toHaveBeenCalledWith(host);
	});

	it('queues a toast that came on the bus alone, and drops a removed one', () => {
		load.mockReturnValue(new Promise(() => {}));
		unbind = bindToasts(host, load as never);
		window.dispatchEvent(new CustomEvent('toast-added', { detail: toast('bus') }));
		addToast(toast('gone'));
		removeToast('gone');
		expect(window.__kbveToastQueue?.map((t) => t.id)).toEqual(['bus']);
		window.dispatchEvent(
			new CustomEvent('toast-removed', { detail: { id: 'bus' } }),
		);
		expect(window.__kbveToastQueue).toEqual([]);
	});

	it('tries again when the connection is back', async () => {
		vi.spyOn(console, 'error').mockImplementation(() => {});
		load.mockRejectedValueOnce(new Error('offline'));
		unbind = bindToasts(host, load as never);
		addToast(toast('lost'));
		await settle();
		expect(mount).not.toHaveBeenCalled();
		window.dispatchEvent(new Event('online'));
		await settle();
		expect(mount).toHaveBeenCalledTimes(1);
	});
});
