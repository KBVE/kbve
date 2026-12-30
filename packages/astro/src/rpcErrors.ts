/**
 * Words for a PostgREST / Postgres error from a KBVE account RPC, so a panel
 * says what went wrong and what to do rather than "Could not …". The code is
 * kept in brackets so a report can quote it.
 */
export function describeRpcError(err: unknown, action: string): string {
	const e = (err ?? {}) as { code?: string; message?: string };
	const code = e.code ?? '';
	const msg = e.message ?? String(err ?? '');
	const tag = code ? ` (${code})` : '';
	switch (code) {
		case '42501':
			return `KBVE refused to ${action}: your sign-in did not reach it. Sign out and back in, then try again${tag}.`;
		case '28000':
			return `You are signed out. Sign in, then ${action}${tag}.`;
		case '23514':
		case '22023':
			return `That was not accepted: ${msg.replace(/^.*constraint\s+"?([^"]+)"?.*$/, 'check $1')}${tag}.`;
		case '54000':
			return `${msg.charAt(0).toUpperCase()}${msg.slice(1)}${tag}.`;
		case 'PGRST202':
			return `This is not available yet${tag}.`;
	}
	if (/failed to fetch|network|load failed/i.test(msg)) {
		return `Could not reach KBVE to ${action}. Check your connection and try again.`;
	}
	return `Could not ${action}${msg ? `: ${msg}` : ''}${tag}.`;
}
