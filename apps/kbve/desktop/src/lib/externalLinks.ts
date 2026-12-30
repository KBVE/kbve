import { openUrl } from '@tauri-apps/plugin-opener';

const LEAVES = ['http:', 'https:', 'mailto:'];

/** The URL a link opens outside the app, or null when it stays inside. */
export function externalHref(a: HTMLAnchorElement, origin: string): string | null {
	try {
		const url = new URL(a.href);
		if (!LEAVES.includes(url.protocol) || url.origin === origin) return null;
		return url.href;
	} catch {
		return null;
	}
}

/** The webview drops target="_blank"; send every outside link to the default browser. */
export function routeExternalLinks(
	doc: Document = document,
	open: (url: string) => Promise<void> = openUrl,
): () => void {
	const onClick = (e: MouseEvent) => {
		if (e.defaultPrevented || e.button > 1) return;
		const a = (e.target as Element | null)?.closest?.('a[href]');
		if (!(a instanceof HTMLAnchorElement)) return;
		const href = externalHref(a, doc.location.origin);
		if (!href) return;
		e.preventDefault();
		void open(href);
	};
	// Capture: a link's own stopPropagation would otherwise hide the click.
	doc.addEventListener('click', onClick, true);
	doc.addEventListener('auxclick', onClick, true);
	return () => {
		doc.removeEventListener('click', onClick, true);
		doc.removeEventListener('auxclick', onClick, true);
	};
}
