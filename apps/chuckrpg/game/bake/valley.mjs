// Writes the valley as its server walks it, from the game's own code: apps/chuckrpg/game/sim/src/valley.bin, and what is in its houses.
import { writeFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { createServer } from 'vite';

const root = fileURLToPath(new URL('..', import.meta.url));
const vite = await createServer({ root, server: { middlewareMode: true, ws: false }, appType: 'custom', logLevel: 'error', optimizeDeps: { noDiscovery: true } });
try {
	const { baked } = await vite.ssrLoadModule('/src/online/baked.ts');
	const { valley, walks, houses, gates, steads, begun } = baked();
	writeFileSync(`${root}sim/src/valley.bin`, valley);
	writeFileSync(`${root}sim/src/steads.txt`, steads);
	writeFileSync(`${root}sim/tests/begun.txt`, begun);
	writeFileSync(`${root}sim/tests/walks.json`, walks);
	writeFileSync(`${root}zone/src/houses.json`, houses);
	writeFileSync(`${root}zone/src/gates.json`, gates);
	console.log(`valley.bin ${valley.length} bytes, walks.json ${walks.length}`);
} finally {
	await vite.close();
}
