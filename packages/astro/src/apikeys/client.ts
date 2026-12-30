/**
 * KBVE account API keys, managed through the database functions the
 * `apikeys` migration defines (docs/plans/kbve-api-keys). They derive the
 * user from the session, so each site calls them through the droid
 * SupabaseGateway it already runs; there is no service in between.
 */

export type ApiKeyScope =
	| 'mail:read'
	| 'mail:send'
	| 'forum:write'
	| 'wallet:read'
	| 'profile:read'
	| 'ops:read'
	| 'ops:run';

/** `staff`: the staff bit the database asks of the key's owner, on make and on every use. */
export const API_KEY_SCOPES: { scope: ApiKeyScope; label: string; staff?: number }[] = [
	{ scope: 'mail:read', label: 'Read mail' },
	{ scope: 'mail:send', label: 'Send replies' },
	{ scope: 'forum:write', label: 'Post on the forum' },
	{ scope: 'wallet:read', label: 'See your wallet' },
	{ scope: 'profile:read', label: 'See your profile' },
	{ scope: 'ops:read', label: 'Read cluster errors and logs', staff: 0x100 },
	{ scope: 'ops:run', label: 'Run allowlisted CI schedules', staff: 0x200 },
];

/** The scopes kbve_api_key_create grants an owner with these staff bits; superadmin holds every one. */
export function scopesFor(staffPermissions: number): ApiKeyScope[] {
	const superadmin = (staffPermissions & 0x40000000) !== 0;
	return API_KEY_SCOPES.filter((s) => !s.staff || superadmin || (staffPermissions & s.staff) !== 0).map(
		(s) => s.scope,
	);
}

export interface ApiKey {
	id: string;
	key_id: string;
	name: string;
	scopes: ApiKeyScope[];
	created_at: string;
	last_used_at: string | null;
	expires_at: string | null;
}

/** Returned once, at creation: the only time the key itself is visible. */
export interface NewApiKey extends ApiKey {
	key: string;
}

export type Rpc = (fn: string, args?: Record<string, unknown>) => Promise<unknown>;

export class ApiKeysUnavailable extends Error {
	constructor() {
		super('API keys are not available yet');
		this.name = 'ApiKeysUnavailable';
	}
}

/** Nothing to manage: the database has no keys yet (PGRST202), or there is
 * no session to manage them for (28000). Either way a panel shows nothing. */
function missing(err: unknown): boolean {
	const e = err as { code?: string; message?: string } | null;
	return (
		e?.code === 'PGRST202' ||
		e?.code === '28000' ||
		/could not find the function/i.test(e?.message ?? '')
	);
}

export function createApiKeysClient(rpc: Rpc) {
	const call = async <T>(fn: string, args?: Record<string, unknown>): Promise<T> => {
		try {
			return (await rpc(fn, args)) as T;
		} catch (err) {
			if (missing(err)) throw new ApiKeysUnavailable();
			throw err;
		}
	};
	return {
		list: () => call<ApiKey[]>('kbve_api_key_list'),
		create: (name: string, scopes: ApiKeyScope[]) =>
			call<NewApiKey>('kbve_api_key_create', { p_name: name, p_scopes: scopes }),
		revoke: (id: string) => call<boolean>('kbve_api_key_revoke', { p_id: id }),
	};
}

export type ApiKeysClient = ReturnType<typeof createApiKeysClient>;
