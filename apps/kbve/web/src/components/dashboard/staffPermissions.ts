import { peekStoredSession } from '@/lib/auth-peek';
import { getSupa } from '@/lib/supa';
import { sessionToken } from './sessionFetch';

/** The session's staff bitmask; 0 signed out or refused. The gateway sends an rpc without a session as anon. */
export async function staffPermissions(): Promise<number> {
	if ((await peekStoredSession()) === 'absent') return 0;
	if (!(await sessionToken())) return 0;
	return getSupa()
		.rpc('staff_permissions')
		.then((p) => Number(p) || 0)
		.catch(() => 0);
}
