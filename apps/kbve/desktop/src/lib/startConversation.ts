import { commands } from '@/bindings';
import { usableSession } from '@/stores/auth';

/**
 * Starts Amy's Discord conversation. Without a usable sign-in it calls `onWait`, then starts once the
 * connection is back if `wanted` still says so. A start nobody pressed names the `account` it is for.
 * Returns the error, or null when started or dropped.
 */
export async function startConversation(
	onWait: () => void,
	wanted: () => boolean,
	account: string | null = null,
): Promise<{ started: boolean; error: string | null }> {
	for (;;) {
		const result = await commands.discordStartConversation(account);
		if (result.status === 'error')
			return { started: false, error: result.error };
		if (result.data === 'started') return { started: true, error: null };
		onWait();
		if (!(await usableSession(true)) || !wanted())
			return { started: false, error: null };
	}
}
