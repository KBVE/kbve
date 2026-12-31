import { AuthBridge } from '@kbve/astro/auth/AuthBridge';

const SUPABASE_URL = 'https://supabase.kbve.com';
/** Public by design: it names the project and grants nothing by itself. */
const SUPABASE_ANON_KEY =
	'eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJyb2xlIjoiYW5vbiIsImlzcyI6InN1cGFiYXNlIiwiaWF0IjoxNzU1NDAzMjAwLCJleHAiOjE5MTMxNjk2MDB9.oietJI22ZytbghFywvdYMSJp7rcsBdBYbcciJxeGWrg';

export const newAuth = () =>
	new AuthBridge(SUPABASE_URL, SUPABASE_ANON_KEY, '/auth/callback/');
export const auth = newAuth();
