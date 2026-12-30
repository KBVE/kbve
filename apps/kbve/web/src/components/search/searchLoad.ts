export const SEARCH_OPEN = 'kbve:search:open';

type Load = () => Promise<{ mountSearchPalette(host: HTMLElement): void }>;

const loadPalette: Load = () => import('./KbveSearchPalette');

const inField = (t: EventTarget | null) =>
	t instanceof HTMLElement &&
	(['INPUT', 'TEXTAREA', 'SELECT'].includes(t.tagName) || t.isContentEditable);

/** Holds the palette's keys until its first use, then loads it and hands them over. */
export function bindSearch(
	host: HTMLElement,
	load: Load = loadPalette,
): () => void {
	const ac = new AbortController();
	const { signal } = ac;
	let wanted = false;
	let loading = false;
	// What a visitor types before the palette's own input exists.
	let typed = '';

	const open = async () => {
		wanted = true;
		typed = '';
		if (loading) return;
		loading = true;
		try {
			const m = await load();
			if (signal.aborted) return;
			m.mountSearchPalette(host);
			ac.abort();
			if (wanted)
				window.dispatchEvent(new CustomEvent(SEARCH_OPEN, { detail: typed }));
		} catch (e) {
			console.error('[search] palette failed to load:', e);
			wanted = false;
		} finally {
			loading = false;
		}
	};
	const warm = () => void load().catch(() => {});

	window.addEventListener(
		'keydown',
		(e) => {
			if (e.defaultPrevented) return;
			const mod = e.metaKey || e.ctrlKey;
			if (mod && e.key.toLowerCase() === 'k') {
				e.preventDefault();
				if (wanted) wanted = false;
				else void open();
			} else if (wanted) {
				if (e.key === 'Escape') wanted = false;
				else if (e.key.length === 1 && !mod && !e.altKey) typed += e.key;
				else return;
				e.preventDefault();
			} else if (e.key === '/' && !inField(e.target)) {
				e.preventDefault();
				void open();
			}
		},
		{ signal },
	);
	window.addEventListener(SEARCH_OPEN, () => void open(), { signal });
	for (const btn of document.querySelectorAll('[data-kbve-search-trigger]')) {
		btn.addEventListener('pointerenter', warm, { signal, once: true });
		btn.addEventListener('focus', warm, { signal, once: true });
	}
	return () => ac.abort();
}
