import { defineConfig } from 'astro/config';
import starlight from '@astrojs/starlight';
import tailwindcss from '@tailwindcss/vite';
import react from '@astrojs/react';
import sitemap from '@astrojs/sitemap';
import { fileURLToPath } from 'node:url';
import { createSitemapLastmod } from '../../../packages/npm/astro/sitemap/lastmod.mjs';
import istanbul from 'vite-plugin-istanbul';

const coverage = process.env.COVERAGE === '1';
const coveragePlugins = coverage
	? [
			istanbul({
				include: 'src/**/*.{ts,tsx}',
				exclude: [
					'node_modules',
					'**/*.spec.ts',
					'**/*.test.ts',
					'**/*.d.ts',
				],
				extension: ['.ts', '.tsx'],
				forceBuildInstrument: false,
			}),
		]
	: [];

export default defineConfig({
	site: 'https://cryptothrone.com',
	output: 'static',
	trailingSlash: 'always',
	outDir: '../../../dist/apps/astro-cryptothrone',
	integrations: [
		starlight({
			title: 'CryptoThrone',
			favicon: '/favicon.svg',
			head: [
				{
					tag: 'meta',
					attrs: { property: 'og:image', content: 'https://cryptothrone.com/og.png' },
				},
				{
					tag: 'meta',
					attrs: { property: 'og:image:width', content: '1200' },
				},
				{
					tag: 'meta',
					attrs: { property: 'og:image:height', content: '630' },
				},
				{
					tag: 'meta',
					attrs: { name: 'twitter:image', content: 'https://cryptothrone.com/og.png' },
				},
				{
					tag: 'link',
					attrs: { rel: 'apple-touch-icon', href: '/apple-touch-icon.png', sizes: '180x180' },
				},
				{
					tag: 'link',
					attrs: { rel: 'manifest', href: '/site.webmanifest' },
				},
				{
					tag: 'meta',
					attrs: { name: 'theme-color', content: '#121212' },
				},
			],
			customCss: ['./src/styles/global.css'],
			components: {
				Header: './src/components/starlight/Header.astro',
				Footer: './src/components/starlight/Footer.astro',
				PageTitle: './src/components/starlight/PageTitle.astro',
			},
			sidebar: [
				{
					label: 'Game',
					items: [
						{ label: 'Play', slug: 'game/play' },
					],
				},
				{
					label: 'Guides',
					items: [{ autogenerate: { directory: 'guides' } }],
				},
				{
					label: 'Account',
					items: [{ autogenerate: { directory: 'auth' } }],
				},
			],
		}),
		react(),
		sitemap({
			serialize: createSitemapLastmod({
				appDir: fileURLToPath(new URL('.', import.meta.url)),
			}),
		}),
	],
	vite: {
		plugins: [tailwindcss(), ...coveragePlugins],
		esbuild: { keepNames: true },
		resolve: {
			dedupe: ['react', 'react-dom', 'react/jsx-runtime'],
		},
		build: {
			chunkSizeWarningLimit: 1200,
			rollupOptions: {
				external: ['fsevents'],
				output: {
					manualChunks(id) {
						if (id.includes('node_modules/phaser')) return 'phaser';
						if (id.includes('node_modules/grid-engine'))
							return 'grid-engine';
					},
				},
			},
		},
		optimizeDeps: {
			exclude: ['fsevents'],
		},
	},
});
