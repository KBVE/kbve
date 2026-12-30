import type { APIRoute } from 'astro';

import { registryJson } from '@/lib/proto-bundle';

// The map registry as canonical proto3 JSON, from the same bytes the games
// embed and /api/registry/mapdb.json publishes.
export const GET: APIRoute = () =>
	new Response(JSON.stringify(registryJson('mapdb')), {
		headers: { 'Content-Type': 'application/json' },
	});
