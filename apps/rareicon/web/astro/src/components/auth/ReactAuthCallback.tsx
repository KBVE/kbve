import { useEffect, useState } from 'react';
import { authBridge, initSupa, getSupa } from '@/lib/supa';
import { Bind, useScope, useScopeState } from '@/lib/scope';

/**
 * Where the player was when they pressed sign in. Written by whatever sent
 * them here -- the play page does, because a player who signs in to play
 * should land in the game and not on the documentation.
 *
 * Same-origin paths only: this value survives a round trip through a provider,
 * and an absolute URL in it would be an open redirect with a session attached.
 */
const RETURN_TO = 'ri:after-auth';

function came_from(): string {
	try {
		const kept = sessionStorage.getItem(RETURN_TO);
		sessionStorage.removeItem(RETURN_TO);
		if (kept && kept.startsWith('/') && !kept.startsWith('//')) return kept;
	} catch {
		// Blocked storage: home, which is where this always went.
	}
	return '/';
}

/**
 * A callback with no session is one of three things, and the URL says which:
 * a provider that refused, a code this page never got, or a code somebody else
 * already spent.
 */
function no_session(hadToken: boolean): string {
	const query = new URLSearchParams(window.location.search);
	const described = query.get('error_description') ?? query.get('error');
	if (described) return described;
	if (query.has('code')) return 'the sign-in code was not accepted';
	if (hadToken) {
		return 'the session in the URL was not stored';
	}
	return 'this page was opened without a sign-in to finish';
}

export default function ReactAuthCallback() {
	const { anchor, root } = useScope();
	const [why, setWhy] = useState<string | null>(null);

	// What went wrong, on the screen and not only in a console nobody has open
	// when it happens. A player cannot act on any of it, but the person they
	// report it to can, and the wait is long enough to read.
	const failed = (reason: string) => {
		setWhy(reason);
		setTimeout(() => {
			window.location.href = '/';
		}, 6000);
	};

	useEffect(() => {
		// Read first: the bridge takes the token out of the address.
		const hadToken = window.location.hash.includes('access_token');
		const handleCallback = async () => {
			try {
				// Generous, because the thing being waited on is a cold dev
				// server compiling supabase-js and dexie on demand as often as
				// it is a slow network, and giving up on that is a sign-in lost
				// to a build step.
				const session = await Promise.race([
					authBridge.handleCallback(),
					new Promise<null>((_, reject) =>
						setTimeout(
							() => reject(new Error('the sign-in took too long to finish')),
							30_000,
						),
					),
				]);

				if (session) {
					await initSupa();
					const supa = getSupa();

					// Retry getSession to bridge IDB write → worker read race
					let workerSession = await supa
						.getSession()
						.catch(() => null);
					if (!workerSession?.session) {
						await new Promise((r) => setTimeout(r, 300));
						workerSession = await supa
							.getSession()
							.catch(() => null);
					}

					window.location.href = came_from();
				} else {
					failed(no_session(hadToken));
				}
			} catch (error) {
				console.error('Auth callback error:', error);
				failed(error instanceof Error ? error.message : String(error));
			}
		};

		handleCallback();
	}, []);

	useScopeState(root, { state: why === null ? 'busy' : 'failed' });

	return (
		<>
			{anchor}
			<Bind root={root} name="why">
				{why}
			</Bind>
		</>
	);
}
