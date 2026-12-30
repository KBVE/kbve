export type ToastTone = 'success' | 'error' | 'info';

export interface ToastDetail {
	message: string;
	tone: ToastTone;
	duration?: number;
}

export const TOAST_EVENT = 'dsh-toast';

declare global {
	interface Window {
		/** Toasts raised before the toaster mounted; it drains them. */
		__dshToastQueue?: ToastDetail[];
		__dshToaster?: boolean;
	}
}

// Independent of @kbve/droid's toasts, which only exist on pages that mount
// the runtime; most of this site's pages do not.
export function toast(
	message: string,
	tone: ToastTone = 'info',
	opts: { duration?: number } = {},
): void {
	if (typeof window === 'undefined') return;
	const detail: ToastDetail = { message, tone, duration: opts.duration };
	if (!window.__dshToaster) {
		(window.__dshToastQueue ??= []).push(detail);
		return;
	}
	window.dispatchEvent(new CustomEvent(TOAST_EVENT, { detail }));
}
