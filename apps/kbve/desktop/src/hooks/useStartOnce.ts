import { useCallback, useRef } from 'react';

const SETTLE_MS = 3000;

/** Runs `start` for a key at most once at a time, and not again within 3s of it finishing. */
export function useStartOnce() {
	const busy = useRef(new Map<string, number>());
	return useCallback(async (key: string, start: () => Promise<void>) => {
		const until = busy.current.get(key);
		if (until !== undefined && (until === 0 || Date.now() < until)) return;
		busy.current.set(key, 0);
		try {
			await start();
		} finally {
			busy.current.set(key, Date.now() + SETTLE_MS);
		}
	}, []);
}
