import { readFileSync } from 'fs';
import { resolve, dirname } from 'path';
import { fileURLToPath } from 'url';

const PAGE = resolve(
	dirname(fileURLToPath(import.meta.url)),
	'../../../astro/src/pages/play.astro',
);

/// The canvas the loader hands to the game, read out of the loader: the game names none.
export const canvasSelector = (page = readFileSync(PAGE, 'utf-8')): string => {
	const id = page.match(/const canvas = document\.getElementById\('([^']+)'\)/)?.[1];
	if (!id) throw new Error('the loader no longer finds its canvas by id in play.astro');
	return `#${id}`;
};
