import { existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, utimesSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { build } from 'vite';
import { afterAll, beforeAll, expect, test } from 'vitest';
import { files } from '../files.vite.ts';
import { file } from './files';

const src = fileURLToPath(new URL('.', import.meta.url));
let root = '';
beforeAll(() => {
	root = mkdtempSync(join(tmpdir(), 'files-'));
	mkdirSync(join(root, 'public/models'), { recursive: true });
	writeFileSync(join(root, 'public/CREDITS.txt'), 'thanks');
	writeFileSync(join(root, 'public/models/wolf.glb'), 'grey');
	writeFileSync(join(root, 'public/models/bee.glb'), 'yellow');
	writeFileSync(join(root, 'index.html'), '<script type="module" src="/main.js"></script>');
	writeFileSync(join(root, 'main.js'), "import built from 'virtual:files';\nconsole.log(built);");
});
afterAll(() => rmSync(root, { recursive: true }));

async function made(): Promise<Record<string, string>> {
	await build({ root, base: './', configFile: false, logLevel: 'silent', plugins: [files()] });
	const all = readdirSync(join(root, 'dist'), { recursive: true, encoding: 'utf8' });
	return Object.fromEntries(['wolf', 'bee', 'CREDITS', 'index'].map((name) => [name, all.filter((f) => f.includes(name) && !f.endsWith('.js') && !f.startsWith('models/')).join()]));
}

test('a file keeps its name until what is in it changes', async () => {
	const first = await made();
	expect(first.wolf).toMatch(/^assets\/wolf-[\w-]{8}\.bin$/);
	expect(first.CREDITS).toBe('CREDITS.txt');
	// For pages that were open before: see OLD.
	expect(readFileSync(join(root, 'dist/models/wolf.glb'), 'utf8')).toBe('grey');
	utimesSync(join(root, 'public/models/wolf.glb'), 1, 1);
	expect(await made()).toEqual(first);
	writeFileSync(join(root, 'public/models/wolf.glb'), 'white');
	const last = await made();
	expect(last.wolf).not.toBe(first.wolf);
	expect(last.bee).toBe(first.bee);
	expect(readFileSync(join(root, 'dist', last.wolf), 'utf8')).toBe('white');
});

test('the game asks for a file of public/ by file() alone, and each is there', () => {
	const sources = readdirSync(src, { recursive: true, encoding: 'utf8' }).filter((f) => f.endsWith('.ts') && !/\.(test|fixture)\.ts$/.test(f));
	const asked: string[] = [];
	for (const name of sources) {
		const text = readFileSync(join(src, name), 'utf8');
		expect(text, name).not.toMatch(/['"`(]\.?\/(models|textures)\/|\(\.?\/?title\.webp/);
		asked.push(...[...text.matchAll(/\bfile\('([^']+)'\)/g)].map(([, path]) => path));
	}
	expect(asked).toContain('models/character.glb');
	for (const path of asked) expect(existsSync(join(src, '../public', path)), path).toBe(true);
	expect(file('models/wolf.glb')).toBe('./models/wolf.glb');
});
