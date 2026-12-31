// Writes how raiders fight on a page, which the zone's own are held to: apps/chuckrpg/game/sim/tests/brawls.json.
import { writeFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { createServer } from 'vite';

const root = fileURLToPath(new URL('..', import.meta.url));
const vite = await createServer({ root, server: { middlewareMode: true, ws: false }, appType: 'custom', logLevel: 'error', optimizeDeps: { noDiscovery: true } });
try {
	const { brawls } = await vite.ssrLoadModule('/src/online/brawls.ts');
	writeFileSync(`${root}sim/tests/brawls.json`, brawls());
} finally {
	await vite.close();
}
