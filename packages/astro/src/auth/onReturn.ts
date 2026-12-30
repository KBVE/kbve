/**
 * Runs `restore` when Back brings this page out of the browser's page cache,
 * where a button locked for a redirect is still locked. Returns an unbind.
 */
export function onReturn(restore: () => void): () => void {
	const shown = (e: PageTransitionEvent) => {
		if (e.persisted) restore();
	};
	window.addEventListener('pageshow', shown);
	return () => window.removeEventListener('pageshow', shown);
}
