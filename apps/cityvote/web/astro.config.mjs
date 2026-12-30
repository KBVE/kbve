import { defineConfig, fontProviders } from 'astro/config';
import sitemap from '@astrojs/sitemap';
import mdx from '@astrojs/mdx';
import figures from './src/lib/figure-directive.ts';
import storyFiles from './src/lib/story-files.ts';
import { lastmods } from './src/lib/lastmod.ts';

const changed = lastmods();

export default defineConfig({
	site: 'https://cityvote.com',
	outDir: './dist',
	trailingSlash: 'always',
	prefetch: { prefetchAll: true, defaultStrategy: 'hover' },
	// Where the browser supports it, a hovered link is rendered before the click.
	experimental: { clientPrerender: true },
	// Served from this origin, so the first paint waits on no second host.
	fonts: [
		{
			provider: fontProviders.google(),
			name: 'Bricolage Grotesque',
			cssVariable: '--font-display',
			weights: ['500 800'],
			subsets: ['latin', 'latin-ext'],
			fallbacks: ['ui-sans-serif', 'sans-serif'],
			options: { experimental: { variableAxis: { opsz: [[12, 96]], wdth: [[75, 100]] } } },
		},
		{
			provider: fontProviders.google(),
			name: 'Source Serif 4',
			cssVariable: '--font-body',
			weights: ['300 500'],
			styles: ['normal', 'italic'],
			subsets: ['latin', 'latin-ext'],
			fallbacks: ['ui-serif', 'Georgia', 'serif'],
			options: { experimental: { variableAxis: { opsz: [[8, 60]] } } },
		},
	],
	i18n: { defaultLocale: 'en', locales: ['en', 'es'], routing: { prefixDefaultLocale: false, redirectToDefaultLocale: false } },
	// One home for the legal pages, kbve.com's.
	redirects: {
		'/legal/': 'https://kbve.com/legal/',
		'/privacy/': 'https://kbve.com/legal/privacy/',
		'/terms/': 'https://kbve.com/legal/tos/',
		'/tos/': 'https://kbve.com/legal/tos/',
		'/eula/': 'https://kbve.com/legal/eula/',
		'/disclaimer/': 'https://kbve.com/legal/disclaimer/',
		'/topics/climate/': '/topics/science/',
		'/es/topics/climate/': '/es/topics/science/',
	},
	integrations: [
		storyFiles(),
		figures(),
		mdx(),
		sitemap({
			i18n: { defaultLocale: 'en', locales: { en: 'en', es: 'es' } },
			// A Spanish page is listed once it holds a story, besides its front and about pages.
			filter: (page) => {
				const path = new URL(page).pathname;
				if (/^\/(es\/)?(lab|shop|offline)\//.test(path)) return false;
				if (!path.startsWith('/es/') || ['/es/', '/es/about/', '/es/support/', '/es/standards/'].includes(path) || changed.has(path)) return true;
				return changed.has('/es/') && /^\/es\/(stories|corrections|people)\//.test(path);
			},
			serialize: (item) => {
				const d = changed.get(new URL(item.url).pathname);
				return d ? { ...item, lastmod: d.toISOString() } : item;
			},
		}),
	],
});
