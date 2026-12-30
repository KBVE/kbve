import type { APIRoute, GetStaticPaths } from 'astro';

import { REGISTRIES, type RegistryDb, registryBytes } from '@/lib/proto-bundle';

export const getStaticPaths = (() =>
	Object.keys(REGISTRIES).map((db) => ({
		params: { db },
	}))) satisfies GetStaticPaths;

export const GET: APIRoute = ({ params }) =>
	new Response(new Uint8Array(registryBytes(params.db as RegistryDb)), {
		headers: { 'Content-Type': 'application/octet-stream' },
	});
