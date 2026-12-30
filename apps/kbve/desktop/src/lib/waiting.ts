import { useEffect, useRef } from 'react';
import { useAuthStore } from '@/stores/auth';

/** No request went out: signed in, but without a usable token until the connection is back. */
export class WaitingError extends Error {
	constructor() {
		super('Waiting for a connection to KBVE');
		this.name = 'WaitingError';
	}
}

/** Calls `back` each time the wait for a connection ends with the account still signed in. */
export function onReconnect(back: () => void): () => void {
	return useAuthStore.subscribe((s, was) => {
		if (was.waiting && !s.waiting && s.session) back();
	});
}

export function useOnReconnect(back: () => void): void {
	const latest = useRef(back);
	latest.current = back;
	useEffect(() => onReconnect(() => latest.current()), []);
}
