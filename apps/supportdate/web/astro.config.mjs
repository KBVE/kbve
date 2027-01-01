import { defineConfig, fontProviders } from 'astro/config';
import react from '@astrojs/react';
import sitemap from '@astrojs/sitemap';
import tailwindcss from '@tailwindcss/vite';

export default defineConfig({
	site: 'https://supportdate.com',
	outDir: './dist',
	trailingSlash: 'always',
	prefetch: { prefetchAll: true, defaultStrategy: 'hover' },
	fonts: [
		{
			provider: fontProviders.fontshare(),
			name: 'Chillax',
			cssVariable: '--font-chillax',
			weights: [500, 600],
			styles: ['normal'],
			fallbacks: ['ui-rounded', 'ui-sans-serif', 'sans-serif'],
		},
	],
	// One home for the legal pages, kbve.com's.
	redirects: {
		'/legal/': 'https://kbve.com/legal/',
		'/privacy/': 'https://kbve.com/legal/privacy/',
		'/terms/': 'https://kbve.com/legal/tos/',
	},
	integrations: [
		react(),
		sitemap({
			filter: (page) => !/\/(account|login|auth|offline)\//.test(page),
		}),
	],
	vite: {
		plugins: [tailwindcss()],
		// These export raw TypeScript, which node cannot follow.
		ssr: {
			noExternal: [
				'@kbve/arcade',
				'@kbve/astro',
				'@kbve/laser',
				'@kbve/droid',
			],
		},
		optimizeDeps: {
			exclude: [
				'@kbve/arcade',
				'@kbve/astro',
				'@kbve/laser',
				'@kbve/droid',
			],
		},
	},
});
