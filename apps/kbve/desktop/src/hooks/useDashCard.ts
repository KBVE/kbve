import { useCallback, useEffect, useRef, useState } from 'react';
import { failureStatus, type DashGet, type ServiceStatus } from '@kbve/dash';
import { dashGet } from '@/lib/kbveFetch';
import { useOnReconnect, WaitingError } from '@/lib/waiting';

export interface CardState<T> {
	status: ServiceStatus | 'denied' | 'unwatched' | 'waiting';
	data: T | null;
}

const REFRESH_MS = 2 * 60 * 1000;

/** One dashboard card: fetched now, every `everyMs` while the window is on screen, and on `reload`. */
export function useDashCard<T>(
	fetchCard: (get: DashGet) => Promise<T | null>,
	statusOf: (data: T) => ServiceStatus,
	enabled: boolean,
	client: DashGet = dashGet,
	everyMs = REFRESH_MS,
) {
	const [state, setState] = useState<CardState<T>>({
		status: 'loading',
		data: null,
	});
	const fetchRef = useRef(fetchCard);
	const statusRef = useRef(statusOf);
	fetchRef.current = fetchCard;
	statusRef.current = statusOf;

	const turn = useRef(0);
	const reload = useCallback(async () => {
		const mine = ++turn.current;
		let waiting = false;
		let refused: number | null = null;
		let failed = false;
		const get: DashGet = async (path, init) => {
			try {
				const resp = await client(path, init);
				if (!resp.ok) refused ??= resp.status;
				return resp;
			} catch (err) {
				if (err instanceof WaitingError) waiting = true;
				failed = true;
				throw err;
			}
		};
		const data = await fetchRef.current(get);
		if (mine !== turn.current) return;
		if (data) setState({ status: statusRef.current(data), data });
		else if (waiting) setState({ status: 'waiting', data: null });
		else if (refused === 401 || refused === 403)
			setState({ status: 'denied', data: null });
		else
			setState({
				status: failureStatus(failed ? null : refused, navigator.onLine),
				data: null,
			});
	}, [client]);

	useEffect(() => {
		if (!enabled) return;
		void reload();
		let owed = false;
		const tick = () => {
			owed = document.visibilityState !== 'visible';
			if (!owed) void reload();
		};
		const onShown = () => {
			if (owed) tick();
		};
		const id = window.setInterval(tick, everyMs);
		document.addEventListener('visibilitychange', onShown);
		return () => {
			window.clearInterval(id);
			document.removeEventListener('visibilitychange', onShown);
		};
	}, [enabled, everyMs, reload]);

	useOnReconnect(() => {
		if (enabled) void reload();
	});

	return { state, reload };
}
