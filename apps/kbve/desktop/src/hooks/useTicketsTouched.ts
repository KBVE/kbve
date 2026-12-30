import { useEffect } from 'react';
import { useDevOpsStore } from '@/stores/devopsStore';

/** Runs `refresh` after a ticket is approved or started from any panel. */
export function useTicketsTouched(refresh: () => Promise<void>) {
	useEffect(
		() =>
			useDevOpsStore.subscribe(
				(s) => s.ticketsTouched,
				() => void refresh(),
			),
		[refresh],
	);
}
