import { useEffect, useState, type ComponentType } from 'react';
import type { Gig } from '@web/api/types';

export function SignedOut() {
	return (
		<div className="space-y-2">
			<a
				href="/login"
				className="block w-full rounded-lg bg-quest-500 px-4 py-2 text-center text-sm font-semibold text-white transition hover:bg-quest-400">
				Log in to apply
			</a>
			<p className="text-center text-xs text-zinc-500">
				Browsing is open — sign in only when you want to apply.
			</p>
		</div>
	);
}

export function NotOpen() {
	return (
		<p className="rounded-lg border border-zinc-800 px-3 py-2 text-center text-xs text-zinc-400">
			This gig is no longer taking applications.
		</p>
	);
}

/** Paints signed out from HTML, then hands over to the session-aware form. */
export function Apply({ gig }: { gig: Gig }) {
	const [Live, setLive] = useState<ComponentType<{ gig: Gig }> | null>(null);
	useEffect(() => {
		void import('./ApplyLive').then((m) => setLive(() => m.ApplyLive));
	}, []);
	if (Live) return <Live gig={gig} />;
	return gig.status === 2 ? <SignedOut /> : <NotOpen />;
}
