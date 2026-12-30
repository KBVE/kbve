import { createRequire } from 'node:module';
import { fileURLToPath, pathToFileURL } from 'node:url';

import { unified } from '@astrojs/markdown-remark';
import { describe, expect, it } from 'vitest';

import rehypeEmptyCode from './rehype-empty-code.mjs';

// Starlight brings the highlighter, so it is found from where Starlight is.
async function highlighter() {
	const starlight = fileURLToPath(
		new URL('../../../../../node_modules/@astrojs/starlight/package.json', import.meta.url),
	);
	const astro = createRequire(starlight).resolve('astro-expressive-code');
	const rehype = createRequire(astro).resolve('rehype-expressive-code');
	return (await import(/* @vite-ignore */ pathToFileURL(rehype).href)).default;
}

async function render(source: string) {
	const rehypeExpressiveCode = await highlighter();
	const processor = unified({ rehypePlugins: [rehypeEmptyCode, rehypeExpressiveCode] });
	const renderer = await processor.createMdxRenderer!(
		{ syntaxHighlight: false } as never,
		{ srcDir: new URL('file:///src/') } as never,
	);
	return (await renderer.process(source, '/src/page.mdx', {})).code;
}

describe('rehypeEmptyCode', () => {
	it.each([
		['nothing', '```bash\n```'],
		['a blank line', '```bash \n\n```'],
		['no language', '```\n```'],
		['a list item around it', '- step\n\n  ```bash\n  ```'],
	])('an empty block with %s renders', async (_name, source) => {
		expect(await render(`${source}\n\nafter`)).toContain('after');
	});

	it('leaves a block with code as it was', async () => {
		expect(await render('```bash\necho hi\n```')).toMatch(/echo/);
	});
});
