import { AuthBridge } from '@kbve/astro/auth/AuthBridge';

// Its own module, off the package root: a page that only needs the session
// was loading the whole of @kbve/astro -- 680KB of it -- to read one.
export const SUPABASE_URL = 'https://supabase.kbve.com';
export const SUPABASE_ANON_KEY =
	'eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJyb2xlIjoiYW5vbiIsImlzcyI6InN1cGFiYXNlIiwiaWF0IjoxNzU1NDAzMjAwLCJleHAiOjE5MTMxNjk2MDB9.oietJI22ZytbghFywvdYMSJp7rcsBdBYbcciJxeGWrg';

// `guilds` lets the server picker list what the visitor owns without an invite.
export const authBridge = new AuthBridge(
	SUPABASE_URL,
	SUPABASE_ANON_KEY,
	'/auth/callback',
	{ scopes: { discord: 'identify email guilds' } },
);
