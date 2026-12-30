type Load = () => Promise<{
	mountSiteGraph(host: HTMLElement, currentSlug: string): void;
}>;

const loadGraph: Load = () => import('./SiteGraphHost');

/** Loads the graph when the right sidebar is open on a screen wide enough to have one. */
export function bindSiteGraph(
	host: HTMLElement,
	load: Load = loadGraph,
): () => void {
	const ac = new AbortController();
	const { signal } = ac;
	// SiteGraphLoader's own breakpoint: below it the graph draws nothing.
	const wide = window.matchMedia('(min-width: 1024px)');
	let loading = false;

	const start = async () => {
		const open =
			document.documentElement.getAttribute('data-right-sidebar-collapsed') !==
			'true';
		if (loading || !open || !wide.matches) return;
		loading = true;
		try {
			const m = await load();
			if (signal.aborted) return;
			m.mountSiteGraph(host, host.dataset.currentSlug ?? '');
			ac.abort();
		} catch (e) {
			console.error('[sitegraph] failed to load:', e);
		} finally {
			loading = false;
		}
	};

	window.addEventListener('panel-open', () => void start(), { signal });
	wide.addEventListener('change', () => void start(), { signal });
	void start();
	return () => ac.abort();
}
