import { useCallback, useEffect, useState } from 'react';

export const str = (v: string | null): string | undefined =>
	v ? v : undefined;
export const num = (v: string | null): number | undefined => {
	if (v === null || v === '') return undefined;
	const n = Number(v);
	return Number.isNaN(n) ? undefined : n;
};

/**
 * A page's filters, kept in its query string. The build renders with none, so
 * `ready` stays false until the real query string has been read.
 */
export function useUrlSearch<T extends object>(
	parse: (p: URLSearchParams) => T,
): [T, (next: T) => void, boolean] {
	const [state, setState] = useState<T>(() => parse(new URLSearchParams()));
	const [ready, setReady] = useState(false);

	useEffect(() => {
		const read = () => setState(parse(new URLSearchParams(location.search)));
		read();
		setReady(true);
		addEventListener('popstate', read);
		return () => removeEventListener('popstate', read);
	}, [parse]);

	const set = useCallback((next: T) => {
		const p = new URLSearchParams();
		for (const [k, v] of Object.entries(next)) {
			if (v !== undefined && v !== '') p.set(k, String(v));
		}
		const qs = p.toString();
		history.replaceState(
			history.state,
			'',
			location.pathname + (qs ? `?${qs}` : ''),
		);
		setState(next);
	}, []);

	return [state, set, ready];
}

/** The `/<section>/<param>` segment, read from the url once hydrated. */
export function usePathParam(): string | undefined {
	const [value, setValue] = useState<string>();
	useEffect(() => {
		const seg = location.pathname.split('/').filter(Boolean)[1];
		setValue(seg ? decodeURIComponent(seg) : undefined);
	}, []);
	return value;
}
