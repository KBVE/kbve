import { AuthBridge } from '@kbve/astro/auth/AuthBridge';
import { SUPABASE_ANON_KEY, SUPABASE_URL } from './supabase';

export const newAuth = () =>
	new AuthBridge(SUPABASE_URL, SUPABASE_ANON_KEY, '/auth/callback/');
export const auth = newAuth();
