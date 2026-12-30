import { QueryClient } from '@tanstack/react-query';
import { ApiError } from '../api/client';

const refused = (error: unknown): boolean =>
	error instanceof ApiError && error.status >= 400 && error.status < 500;

export const queryClient = new QueryClient({
	defaultOptions: {
		queries: {
			gcTime: 1000 * 60 * 60 * 24,
			staleTime: 1000 * 30,
			retry: (failures, error) => !refused(error) && failures < 3,
		},
	},
});
