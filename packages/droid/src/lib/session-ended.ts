const CHANNEL = 'kbve-session-ended';

export function sessionId(accessToken: unknown): string | null {
	if (typeof accessToken !== 'string') return null;
	try {
		const claims = (accessToken.split('.')[1] ?? '')
			.replace(/-/g, '+')
			.replace(/_/g, '/');
		const id = JSON.parse(atob(claims)).session_id;
		return typeof id === 'string' && id ? id : null;
	} catch {
		return null;
	}
}

export function storedSessionId(stored: string | null): string | null {
	try {
		return stored ? sessionId(JSON.parse(stored)?.access_token) : null;
	} catch {
		return null;
	}
}

export function announceSessionEnded(id: string | null): void {
	if (!id) return;
	try {
		const channel = new BroadcastChannel(CHANNEL);
		channel.postMessage(id);
		channel.close();
	} catch (err) {
		console.warn('[Auth] other tabs not told of the sign-out:', err);
	}
}

export function onSessionEnded(ended: (id: string) => void): void {
	try {
		new BroadcastChannel(CHANNEL).onmessage = ({ data }) => {
			if (typeof data === 'string') ended(data);
		};
	} catch (err) {
		console.warn('[Auth] cannot hear a sign-out in other tabs:', err);
	}
}
