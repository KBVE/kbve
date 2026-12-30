import { useEffect, useState, type ComponentType } from 'react';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { queryClient } from '@web/lib/queryClient';

/**
 * In the browser every island on a page shares one cache, so two rows asking
 * for the same list fetch it once. At build each render gets its own.
 */
export function withQuery<P extends object>(Inner: ComponentType<P>) {
	return function WithQuery(props: P) {
		const [client] = useState(() =>
			import.meta.env.SSR ? new QueryClient() : queryClient,
		);
		return (
			<QueryClientProvider client={client}>
				<Inner {...props} />
			</QueryClientProvider>
		);
	};
}

/**
 * What an island may paint: nothing until it has hydrated, then the cache. The
 * cache outlives client-side navigation, so painting it on the first pass would
 * not match the page's html.
 */
export function useHydrated<T>(data: T | undefined): T | undefined {
	const [hydrated, setHydrated] = useState(false);
	useEffect(() => setHydrated(true), []);
	return hydrated ? data : undefined;
}
