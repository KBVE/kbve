import { useAuthStore } from '../stores/auth';

/** Says the saved sign-in is kept while KBVE cannot be reached. */
export function WaitingNotice() {
	const waiting = useAuthStore((s) => s.waiting);
	if (!waiting) return null;
	return (
		<p
			role="status"
			className="flex-shrink-0 border-b px-10 py-2 text-caption"
			style={{
				backgroundColor: 'var(--color-surface)',
				borderColor: 'var(--color-border)',
				color: 'var(--color-text-muted)',
			}}>
			Waiting for a connection to KBVE. You are still signed in, and the app
			keeps trying.
		</p>
	);
}
