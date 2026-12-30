import type { APIRoute, GetStaticPaths } from 'astro';

import {
	closure,
	dbRoots,
	isRegistryDb,
	wellKnownImports,
} from '@/lib/proto-bundle';

export const getStaticPaths = (() =>
	Object.entries(dbRoots()).map(([db, entry]) => ({
		params: { db },
		props: { entry },
	}))) satisfies GetStaticPaths;

export const GET: APIRoute = ({ params, props }) => {
	const db = params.db!;
	const entry = props.entry as string;
	const files = closure(entry);

	return new Response(
		JSON.stringify({
			db,
			entry,
			package: files.find((f) => f.path === entry)!.package,
			registry: isRegistryDb(db)
				? { json: `/api/registry/${db}.json`, binpb: `/api/registry/${db}.binpb` }
				: null,
			includeRoot: '/api/proto/',
			wellKnown: wellKnownImports(files),
			files: files.map(({ path, package: pkg, imports, sha256, source }) => ({
				path,
				url: `/api/proto/${path}`,
				package: pkg,
				imports,
				sha256,
				source,
			})),
		}),
		{ headers: { 'Content-Type': 'application/json' } },
	);
};
