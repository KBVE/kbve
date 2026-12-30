import { renderToStaticMarkup } from 'react-dom/server';
import { describe, expect, it } from 'vitest';
import type { MediaKind } from '../api/types';
import cases from '../../../media-addresses.json';
import { MediaView } from './PortfolioMedia';

const RULES: [MediaKind, keyof typeof cases][] = [
	['image', 'asset'],
	['video', 'asset'],
	['audio', 'asset'],
	['youtube', 'youtube'],
	['itch', 'itch'],
];

describe('MediaView', () => {
	it.each(RULES)('shows the %s addresses the server saves', (kind, rule) => {
		const shown = (url: string) =>
			renderToStaticMarkup(
				<MediaView media={{ kind, url, caption: '' }} />,
			) !== '';
		for (const url of cases[rule].accept) expect(shown(url), url).toBe(true);
		for (const url of cases[rule].refuse) expect(shown(url), url).toBe(false);
	});
});
