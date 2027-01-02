import { useEffect, useState, type ComponentType } from 'react';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { queryClient } from '@web/lib/queryClient';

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

export function useHydrated<T>(data: T | undefined): T | undefined {
	const [hydrated, setHydrated] = useState(false);
	useEffect(() => setHydrated(true), []);
	return hydrated ? data : undefined;
}
