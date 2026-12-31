// Writes what the zone holds characters to, from the game's own rows and functions: rules.json, sources.bin and posted.json in apps/chuckrpg/game/zone/src.
import { writeFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { createServer } from 'vite';

const root = fileURLToPath(new URL('..', import.meta.url));
const vite = await createServer({ root, server: { middlewareMode: true, ws: false }, appType: 'custom', logLevel: 'error', optimizeDeps: { noDiscovery: true } });
try {
	const { hung, rules } = await vite.ssrLoadModule('/src/rules.ts');
	const { packed } = await vite.ssrLoadModule('/src/sources.ts');
	for (const [name, made] of [['rules.json', rules()], ['sources.bin', packed()], ['posted.json', hung()]]) {
		writeFileSync(`${root}zone/src/${name}`, made);
		console.log(`${name} ${made.length} bytes`);
	}
} finally {
	await vite.close();
}
