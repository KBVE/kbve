export function onReturn(restore: () => void): () => void {
	const shown = (e: PageTransitionEvent) => {
		if (e.persisted) restore();
	};
	window.addEventListener('pageshow', shown);
	return () => window.removeEventListener('pageshow', shown);
}
