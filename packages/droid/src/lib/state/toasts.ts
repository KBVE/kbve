import { map } from 'nanostores';
import type { ToastPayload } from '../types/ui-event-types';

// Importing the bus statically puts zod (~95 KB) on every page that mounts a
// ToastContainer. The container listens on window, so when the bus is not
// loaded nobody can hold a bus listener and the window event is the whole
// delivery; a loaded bus (events.ts registers it) still validates and emits.
type ToastBus = {
	emit(event: 'toast-added', payload: ToastPayload): void;
	emit(event: 'toast-removed', payload: { id: string }): void;
};
function emitToast(
	event: 'toast-added' | 'toast-removed',
	payload: ToastPayload | { id: string },
): void {
	const bus = (globalThis as { __kbveDroidEvents?: ToastBus })
		.__kbveDroidEvents;
	if (bus) {
		(bus.emit as (e: string, p: unknown) => void)(event, payload);
		return;
	}
	window.dispatchEvent(new CustomEvent(event, { detail: payload }));
}

export const $toasts = map<Record<string, ToastPayload>>({});

// Returns the pre-mount toast buffer, or null if the ToastContainer
// has already mounted and drained it (future toasts reach the
// container via nanostores + the CustomEvent bridge instead).
function getToastQueue(): ToastPayload[] | null {
	if (window.__kbveToastQueue === null) return null;
	if (!window.__kbveToastQueue) window.__kbveToastQueue = [];
	return window.__kbveToastQueue;
}

export function addToast(payload: ToastPayload): void {
	$toasts.set({ ...$toasts.get(), [payload.id]: payload });
	getToastQueue()?.push(payload);
	emitToast('toast-added', payload);
}

export function removeToast(id: string): void {
	const current = { ...$toasts.get() };
	delete current[id];
	$toasts.set(current);

	const q = getToastQueue();
	if (q) {
		const idx = q.findIndex((t) => t.id === id);
		if (idx !== -1) q.splice(idx, 1);
	}

	emitToast('toast-removed', { id });
}
