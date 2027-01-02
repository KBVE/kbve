import type { ComponentType } from 'react';
import { PersistQueryClientProvider } from '@tanstack/react-query-persist-client';
import { ThemeProvider } from '@kbve/astro/ui';
import { ErrorBoundary } from '@web/components/ErrorBoundary';
import { StaffProvider } from '@web/lib/staff';
import { persister, shouldPersist } from '@web/lib/persister';
import { queryClient } from '@web/lib/queryClient';
import { jobboardTheme } from '@web/lib/theme';
import { bootSession } from './boot';

const CACHE = 'api';

export function withApp<P extends object>(Inner: ComponentType<P>) {
	return function WithApp(props: P) {
		bootSession();
		return (
			<ErrorBoundary>
				<StaffProvider>
					<ThemeProvider theme={jobboardTheme}>
						<PersistQueryClientProvider
							client={queryClient}
							persistOptions={{
								persister,
								buster: CACHE,
								dehydrateOptions: { shouldDehydrateQuery: shouldPersist },
							}}>
							<Inner {...props} />
						</PersistQueryClientProvider>
					</ThemeProvider>
				</StaffProvider>
			</ErrorBoundary>
		);
	};
}
