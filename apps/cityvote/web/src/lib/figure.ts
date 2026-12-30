// What a figure is, shared by the Figure components and the markdown directive.

import { articleImage } from '@kbve/astro/seo/article';

export const ALIGNS = ['inline', 'wide', 'full', 'left', 'right'] as const;
export type Align = (typeof ALIGNS)[number];

const WIDTH: Record<Align, string> = { inline: '46rem', wide: '82rem', full: '100vw', left: '22rem', right: '22rem' };
const WIDE_FROM: Partial<Record<Align, string>> = { wide: '90rem' };

export function figureAlign(align: string | null | undefined): Align {
	const a = (align ?? 'inline') as Align;
	if (!ALIGNS.includes(a)) throw new Error(`figure align "${align}" is not one of ${ALIGNS.join(', ')}`);
	return a;
}

export function figureSizes(align: Align, across = 1): string {
	const width = across > 1 ? `calc(${WIDTH[align]} / ${across})` : WIDTH[align];
	const screen = across > 1 ? `calc(100vw / ${across})` : '100vw';
	const stacked = '(max-width: 40rem) 100vw, ';
	const wide = WIDE_FROM[align];
	return wide ? `${stacked}(max-width: ${wide}) ${screen}, ${width}` : `${stacked}${width}`;
}

// Photographs stay out of the repository, so a path beside the story is refused.
export function figureImage(address: string): ReturnType<typeof articleImage> {
	const [, unsplash] = address.match(/^unsplash:(photo-[\w-]+)$/) ?? [];
	if (unsplash) return articleImage({ unsplash });
	if (!/^(https:\/\/|cdn:)/.test(address)) throw new Error(`image "${address}" is not an https://, cdn: or unsplash:photo-… address`);
	return articleImage({ src: address });
}

const RATIO = /^\d+(\.\d+)?\/\d+(\.\d+)?$/;

export function figureStyle({ ratio, position }: { ratio?: string | null; position?: string | null }): string | undefined {
	if (ratio && !RATIO.test(ratio)) throw new Error(`figure ratio "${ratio}" is not like 3/2`);
	const style = [ratio && `--fig-ratio: ${ratio}`, position && `object-position: ${position}`].filter(Boolean).join('; ');
	return style || undefined;
}
