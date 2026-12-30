// Fails when `generate-metadata` had to lock a script with imports again:
// `node tools/stale.mjs <wmill-lock.yaml as committed>`. Until that lock is on
// main, each run resolves `latest` anew and the watch finds another version.

import { existsSync, readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const hashes = (yaml) => new Map([...yaml.matchAll(/^ {2}(\S+): (\S+)$/gm)].map(([, path, hash]) => [path, hash]));

export function stale(committed, generated, lockOf) {
	const before = hashes(committed);
	return [...hashes(generated)]
		.filter(([path, hash]) => before.get(path) !== hash)
		.map(([path]) => path)
		.filter((path) => !(lockOf(path) ?? '<empty>').trimEnd().endsWith('<empty>'));
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
	const project = dirname(dirname(fileURLToPath(import.meta.url)));
	const committed = process.argv[2];
	if (!committed) {
		console.error('Name the committed wmill-lock.yaml, as ci.yml does.');
		process.exit(1);
	}
	const paths = stale(readFileSync(committed, 'utf8'), readFileSync(join(project, 'wmill-lock.yaml'), 'utf8'), (path) => {
		const file = join(project, `${path}.script.lock`);
		return existsSync(file) ? readFileSync(file, 'utf8') : undefined;
	});
	if (paths.length > 0) {
		console.error(
			`A ship would leave main behind Windmill. These scripts have no lock on main for their current code:\n${paths.join('\n')}\n` +
				"Commit wmill-lock.yaml and each one's .script.lock from this job's artifact; the next pipeline ships.",
		);
		process.exit(1);
	}
	console.log('Every script with imports has its lock on main.');
}
