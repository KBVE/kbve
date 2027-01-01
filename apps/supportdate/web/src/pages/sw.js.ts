import type { APIRoute } from 'astro';
import { serviceWorker } from '../lib/sw';
import { version } from '../lib/version';

export const GET: APIRoute = () =>
	new Response(serviceWorker(version), {
		headers: { 'Content-Type': 'text/javascript; charset=utf-8' },
	});
