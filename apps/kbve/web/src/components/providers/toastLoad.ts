import type { ToastPayload } from '@kbve/droid';

type Load = () => Promise<{ mountDroidOverlays(host: HTMLElement): void }>;

const loadOverlays: Load = () => import('./DroidOverlays');

/** Loads the toast container for the first toast; until then toasts wait in droid's queue. */
export function bindToasts(
	host: HTMLElement,
	load: Load = loadOverlays,
): () => void {
	const ac = new AbortController();
	const { signal } = ac;
	let loading = false;

	const start = async () => {
		if (loading || !window.__kbveToastQueue?.length) return;
		loading = true;
		try {
			const m = await load();
			if (signal.aborted) return;
			m.mountDroidOverlays(host);
			ac.abort();
		} catch (e) {
			console.error('[toasts] container failed to load:', e);
		} finally {
			loading = false;
		}
	};

	window.addEventListener(
		'toast-added',
		(e) => {
			const toast = (e as CustomEvent<ToastPayload>).detail;
			if (!toast?.id) return;
			// A toast sent on the bus alone never went through addToast's queue.
			const queue = (window.__kbveToastQueue ??= []);
			if (!queue.some((t) => t.id === toast.id)) queue.push(toast);
			void start();
		},
		{ signal },
	);
	window.addEventListener(
		'toast-removed',
		(e) => {
			const id = (e as CustomEvent<{ id: string }>).detail?.id;
			const queue = window.__kbveToastQueue;
			const at = queue?.findIndex((t) => t.id === id) ?? -1;
			if (at !== -1) queue!.splice(at, 1);
		},
		{ signal },
	);
	// A toast about a lost connection cannot load its container until it is back.
	window.addEventListener('online', () => void start(), { signal });
	void start();
	return () => ac.abort();
}
