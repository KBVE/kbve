// Constants only: AuthBridge and the nav need the URL without paying for the
// gateway, the @kbve/astro barrel and supabase-js that lib/supa.ts drags in.
export const SUPABASE_URL = 'https://supabase.kbve.com';
export const SUPABASE_ANON_KEY =
	'eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJyb2xlIjoiYW5vbiIsImlzcyI6InN1cGFiYXNlIiwiaWF0IjoxNzU1NDAzMjAwLCJleHAiOjE5MTMxNjk2MDB9.oietJI22ZytbghFywvdYMSJp7rcsBdBYbcciJxeGWrg';

/** Where supabase-js keeps the session for that URL. */
export const AUTH_STORAGE_KEY = 'sb-supabase-auth-token';

// Set by supa-gateway once it exists, so the light facade in supa.ts can hand
// out the real gateway synchronously instead of a forwarding stand-in.
export const loadedGateway: {
	current: import('@kbve/droid').SupabaseGateway | null;
} = { current: null };
