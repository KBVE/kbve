import { DefaultLoadingManager } from 'three';

let [gone, tell] = [false, () => {}];

/** To be called with what did not come. A line that drops is no reason to load the page again: only a file that the server has no more is. */
export async function missed(url: string): Promise<void> {
	if (gone || !/^https?:/.test(new URL(url, location.href).href)) return;
	const answer = await fetch(url, { method: 'HEAD', cache: 'no-store' }).catch(() => null);
	if (answer?.status !== 404 || gone) return;
	gone = true;
	tell();
}

/** Calls back once, when a file of this page turns out to be gone, as after a release that changed it. */
export function whenMissing(then: () => void): void {
	tell = then;
	if (gone) return then();
	DefaultLoadingManager.onError = (url) => void missed(url);
	addEventListener('vite:preloadError', ({ payload }) => {
		const [url] = /https?:\/\/\S+/.exec(payload.message) ?? [];
		if (url) void missed(url);
	});
}
