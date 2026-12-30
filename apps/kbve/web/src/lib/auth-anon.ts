import { $auth, AuthPresets } from '@kbve/droid/state/auth';

// The state bootAuth pushes when no session is found, for the case where the
// gateway never loaded because nothing was stored to resolve.
export function settleAnonymous(): void {
	// Never downgrade a session something else already established.
	if ($auth.get().tone === 'auth') return;
	$auth.set({
		tone: 'anon',
		flags: AuthPresets.GUEST,
		name: '',
		username: undefined,
		avatar: undefined,
		id: '',
		error: undefined,
	});
}
