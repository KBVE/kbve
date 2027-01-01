import { onReturn } from '@kbve/astro/auth/onReturn';
import { SupabaseGateway } from '@kbve/droid';
import { SUPABASE_ANON_KEY, SUPABASE_URL } from './supabase';

let started: Promise<SupabaseGateway> | null = null;

/** One worker holds the session for every open tab, as on the other KBVE sites. */
export function startWorker(): Promise<SupabaseGateway> {
	started ??= (async () => {
		const gateway = new SupabaseGateway();
		await gateway.init(SUPABASE_URL, SUPABASE_ANON_KEY);
		return gateway;
	})().catch((error) => {
		started = null;
		throw error;
	});
	return started;
}

/** Says whether somebody is signed in: now, on a change in any tab, and when this tab comes back. */
export async function followSession(
	tell: (signedIn: boolean) => void,
): Promise<void> {
	const gateway = await startWorker();
	const look = () =>
		gateway.getSession().then(
			({ session }) => tell(!!session),
			() => {},
		);
	gateway.on('auth', (payload) =>
		tell(!!(payload as { session?: unknown })?.session),
	);
	document.addEventListener(
		'visibilitychange',
		() => !document.hidden && void look(),
	);
	onReturn(() => void look());
	await look();
}
