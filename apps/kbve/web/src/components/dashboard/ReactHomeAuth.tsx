import { useCallback, type ReactNode } from 'react';
import { homeService } from './homeService';
import { AuthGate } from './dashboard-ui';

interface Props {
	noun: string;
	children?: ReactNode;
}

export default function ReactHomeAuth({ noun, children }: Props) {
	const initAuth = useCallback(() => homeService.initAuth(), []);

	return (
		<AuthGate $authState={homeService.$authState} initAuth={initAuth} noun={noun}>
			{children}
		</AuthGate>
	);
}
