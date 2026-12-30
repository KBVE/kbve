import type { APIRoute, GetStaticPaths } from 'astro';

import { REGISTRIES, type RegistryDb, registryJson } from '@/lib/proto-bundle';

export const getStaticPaths = (() =>
	Object.keys(REGISTRIES).map((db) => ({ params: { db } }))) satisfies GetStaticPaths;

export const GET: APIRoute = ({ params }) =>
	new Response(JSON.stringify(registryJson(params.db as RegistryDb)), {
		headers: { 'Content-Type': 'application/json' },
	});
