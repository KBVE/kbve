import { $auth } from '@kbve/droid';
import { initSupa, getSupa } from '@/lib/supa';

export interface ForumSession {
	access_token: string;
	user?: { id?: string };
}

const HYDRATE_WAIT_MS = 8000;

type SessionLike = { session?: ForumSession | null } | null | undefined;

const tokenOf = (s: SessionLike) =>
	s?.session?.access_token ? s.session : null;

// The worker-backed gateway can answer getSession() with nothing for a
// signed-in reader while it is still hydrating, and send the session a moment
// later as an `auth` event. Asking once read every such reader as a guest, so
// a reader the stored auth state calls signed in is waited for.
export async function forumSession(): Promise<ForumSession | null> {
	await initSupa();
	const gateway = getSupa();
	const now = tokenOf(await gateway.getSession().catch(() => null));
	if (now) return now;
	if ($auth.get().tone !== 'auth') return null;

	return new Promise((resolve) => {
		let settled = false;
		const settle = (s: ForumSession | null) => {
			if (settled) return;
			settled = true;
			off();
			clearInterval(poll);
			clearTimeout(timer);
			resolve(s);
		};
		const off = gateway.on('auth', (msg) => {
			const s = tokenOf(msg as SessionLike);
			if (s) settle(s);
		});
		// The event can land between the first ask and the subscription.
		const poll = setInterval(async () => {
			const s = tokenOf(await gateway.getSession().catch(() => null));
			if (s) settle(s);
		}, 500);
		const timer = setTimeout(() => settle(null), HYDRATE_WAIT_MS);
	});
}
