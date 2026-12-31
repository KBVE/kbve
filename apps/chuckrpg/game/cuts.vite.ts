import { readFile } from 'node:fs/promises';
import { fileURLToPath } from 'node:url';
import { runnerImport, type Plugin } from 'vite';
import { files } from './files.vite.ts';

const here = (path: string) => fileURLToPath(new URL(path, import.meta.url));
const ID = 'virtual:cuts';

/** Works out where every skin comes apart, but for those it has from before, and gives the page the file. */
async function bake(): Promise<Uint8Array> {
	const { module } = await runnerImport<typeof import('./src/cuts.bake')>(here('src/cuts.bake.ts'), { plugins: [files()] });
	const code = await Promise.all(['src/cutting.ts', 'src/cuts.bake.ts'].map((f) => readFile(here(f), 'utf8')));
	const from = performance.now();
	const { file, all, fresh } = await module.bake(await module.skins((model) => here(`public/models/${model}.glb`)), here('node_modules/.cache/cuts'), code.join());
	console.log(`cuts: ${fresh.length} of ${all.length} worked out, ${(file.length / 1e6).toFixed(1)} MB, ${Math.round(performance.now() - from)} ms`);
	return file;
}

export function cuts(inDev = '/cuts.bin'): Plugin {
	let builds = false;
	return {
		name: 'cuts',
		configResolved: (config) => void (builds = config.command === 'build'),
		resolveId: (id) => (id === ID ? `\0${ID}` : undefined),
		async load(id) {
			if (id !== `\0${ID}`) return;
			if (!builds) return `export default '${inDev}'`;
			const at = this.emitFile({ type: 'asset', name: 'cuts.bin', source: await bake() });
			return `export default import.meta.ROLLUP_FILE_URL_${at}`;
		},
		configureServer(server) {
			server.middlewares.use(inDev, (_, res, next) => {
				bake().then((file) => res.end(file), next);
			});
		},
	};
}
