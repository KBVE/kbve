import { useCallback, type ReactNode } from 'react';
import { computed } from 'nanostores';
import { AuthGate } from './dashboard-ui';
import { homeService } from './homeService';
import { $staffGate } from './staffGate';
import { vmService } from './vmService';

const $state = computed($staffGate, (gate) =>
	gate === 'ready' ? 'authenticated' : gate === 'checking' ? 'loading' : gate,
);

export default function ReactStaffAuth({
	noun,
	refusedBy,
	children,
}: {
	noun: string;
	refusedBy: string;
	children: ReactNode;
}) {
	// The islands inside read their token from vmService.
	const initAuth = useCallback(() => {
		void homeService.initAuth();
		void vmService.initAuth();
	}, []);
	return (
		<AuthGate $authState={$state} initAuth={initAuth} noun={noun} refusedBy={refusedBy}>
			{children}
		</AuthGate>
	);
}
