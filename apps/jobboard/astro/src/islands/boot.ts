import { droid } from '@kbve/droid';
import { setAuthTokenGetter } from '@web/api/client';
import { accessToken, initAuth } from '@web/lib/session';
import { workerURLs } from '@web/lib/workers';

let started = false;

/** Whether this browser holds a session, once the token every call carries can be read. */
export async function signedIn(): Promise<boolean> {
	bootSession();
	return (await accessToken()) !== null;
}

/** Sign-in and droid's storage, started once per page by the first island that needs a session. */
export function bootSession(): void {
	if (started) return;
	started = true;
	setAuthTokenGetter(accessToken);
	void droid({ workerURLs }).catch((e) =>
		console.warn('[jobboard] droid failed to start', e),
	);
	void initAuth().catch((e) =>
		console.warn('[jobboard] auth failed to start', e),
	);
}
