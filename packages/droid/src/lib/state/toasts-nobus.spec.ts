import { describe, expect, it, vi } from 'vitest';
import { addToast, removeToast } from './toasts';

// Deliberately never imports the event bus: this is the anonymous-page path,
// where the container's window listener is the only receiver.
describe('toasts without the event bus loaded', () => {
	it('still delivers added and removed to window listeners', () => {
		const added = vi.fn();
		const removed = vi.fn();
		window.addEventListener('toast-added', added);
		window.addEventListener('toast-removed', removed);

		addToast({ id: 'a', message: 'hi', severity: 'info' });
		removeToast('a');

		expect((added.mock.calls[0][0] as CustomEvent).detail.id).toBe('a');
		expect((removed.mock.calls[0][0] as CustomEvent).detail).toEqual({
			id: 'a',
		});
		expect((globalThis as any).__kbveDroidEvents).toBeUndefined();
	});
});
