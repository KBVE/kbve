type Load = () => Promise<{ mountBentoDock(host: HTMLElement): void }>;

const loadDock: Load = () => import('./BentoDock');

/** Loads the dock on a page with a bento grid; elsewhere it has nothing to show. */
export function bindBentoDock(
	host: HTMLElement,
	load: Load = loadDock,
): () => void {
	let live = true;
	if (document.querySelector('[data-bento-page]'))
		load().then(
			(m) => {
				if (live) m.mountBentoDock(host);
			},
			(e: unknown) => console.error('[bento] dock failed to load:', e),
		);
	return () => {
		live = false;
	};
}
