import { readdirSync, readFileSync } from 'node:fs';
import { basename, join } from 'node:path';
import type { Plugin } from 'vite';

const ID = 'virtual:files';
/** Must keep its name, since it is read by whoever looks for it and not by the page. */
const NAMED = ['CREDITS.txt'];
/** Whether public/ is served by its own names too, for pages that were open before files had others: they ask for these and cannot tell that one is gone. */
const OLD = true;
/** Cloudflare keeps a file by how its name ends, whatever its headers say: a .bin, but no .glb. */
const kept = (path: string) => basename(path).replace(/\.glb$/, '.bin');

/** Names what is in public/ by its content, so that a browser asks for it once and not after every release. */
export function files(): Plugin {
	let [builds, from] = [false, ''];
	const all = () =>
		readdirSync(from, { recursive: true, withFileTypes: true })
			.filter((f) => f.isFile() && !f.name.startsWith('.'))
			.map((f) => join(f.parentPath, f.name).slice(from.length + 1).replaceAll('\\', '/'))
			.sort();
	return {
		name: 'files',
		config: () => ({ build: { copyPublicDir: OLD } }),
		configResolved: (config) => void ([builds, from] = [config.command === 'build', config.publicDir]),
		resolveId: (id) => (id === ID ? `\0${ID}` : undefined),
		load(id) {
			if (id !== `\0${ID}`) return;
			if (!builds) return 'export default null';
			const rows = all().flatMap((path) => {
				const source = readFileSync(join(from, path));
				if (NAMED.includes(path)) return this.emitFile({ type: 'asset', fileName: path, source }), [];
				return `${JSON.stringify(path)}: import.meta.ROLLUP_FILE_URL_${this.emitFile({ type: 'asset', name: kept(path), source })}`;
			});
			return `export default { ${rows.join(', ')} }`;
		},
	};
}
