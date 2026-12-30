// The wmill CLI at the version the server runs: `node tools/wmill.mjs <args>`.

import { spawnSync } from 'node:child_process';

const base = process.env.WMILL_BASE_URL;
if (!base) {
	console.error('WMILL_BASE_URL must be set. Run this through moon.');
	process.exit(1);
}

let said;
try {
	const res = await fetch(`${base}/api/version`, { signal: AbortSignal.timeout(15_000) });
	said = res.ok ? (await res.text()).trim() : `${res.status}`;
} catch (e) {
	said = String(e.cause?.message ?? e.message);
}
const version = said.match(/^[CE]E v(\d+\.\d+\.\d+)(?:[-+].*)?$/)?.[1];
if (!version) {
	console.error(`cannot tell the Windmill version from ${base}/api/version: ${said.slice(0, 200)}`);
	process.exit(1);
}

const run = spawnSync('npx', ['--yes', `windmill-cli@${version}`, ...process.argv.slice(2)], { stdio: 'inherit' });
if (run.error) console.error(run.error.message);
process.exit(run.status ?? 1);
