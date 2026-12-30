import {
	REGISTRIES,
	allFiles,
	closure,
	dbRoots,
	isRegistryDb,
	wellKnownImports,
} from '@/lib/proto-bundle';

export const GET = async () => {
	const files = allFiles();

	const packages: Record<string, string[]> = {};
	for (const file of files) (packages[file.package] ??= []).push(file.path);

	const dbs = Object.fromEntries(
		Object.entries(dbRoots()).map(([db, entry]) => [
			db,
			{
				entry,
				package: closure(entry).find((f) => f.path === entry)!.package,
				bundle: `/api/proto/${db}.json`,
				registry: isRegistryDb(db)
					? {
							type: REGISTRIES[db],
							json: `/api/registry/${db}.json`,
							binpb: `/api/registry/${db}.binpb`,
						}
					: null,
			},
		]),
	);

	return new Response(
		JSON.stringify({
			includeRoot: '/api/proto/',
			descriptorSet: '/api/proto/kbve.binpb',
			wellKnown: wellKnownImports(files),
			dbs,
			packages,
			files: files.map(({ path, package: pkg, imports, sha256 }) => ({
				path,
				url: `/api/proto/${path}`,
				package: pkg,
				imports,
				sha256,
			})),
		}),
		{ headers: { 'Content-Type': 'application/json' } },
	);
};
