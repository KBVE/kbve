import { defineConfig, fontProviders } from 'astro/config';
import react from '@astrojs/react';
import tailwindcss from '@tailwindcss/vite';
import { fileURLToPath } from 'node:url';
import { readFileSync } from 'node:fs';

// Read in node: under src/ Vite rewrites import.meta.url.
const version =
	/^version\s*=\s*"([^"]+)"/m.exec(
		readFileSync(
			fileURLToPath(new URL('../version.toml', import.meta.url)),
			'utf8',
		),
	)?.[1] ?? 'dev';

export default defineConfig({
	site: 'https://jobs.kbve.com',
	output: 'static',
	outDir: './dist',
	integrations: [react()],
	prefetch: { prefetchAll: true, defaultStrategy: 'hover' },
	redirects: { '/account': '/dashboard' },
	fonts: [
		{
			provider: fontProviders.google(),
			name: 'Space Grotesk',
			cssVariable: '--font-space-grotesk',
			weights: [500, 600, 700],
			styles: ['normal'],
			subsets: ['latin'],
			fallbacks: ['ui-sans-serif', 'system-ui', 'sans-serif'],
		},
	],
	server: { port: 5401 },
	vite: {
		plugins: [tailwindcss()],
		define: {
			global: 'globalThis',
			__APP_VERSION__: JSON.stringify(version),
		},
		resolve: {
			// api, lib and the React components the islands are built from.
			alias: { '@web': fileURLToPath(new URL('../web/src', import.meta.url)) },
			dedupe: ['react', 'react-dom', '@tanstack/react-query'],
		},
		server: {
			strictPort: true,
			proxy: {
				'/api': {
					target: process.env.JOBBOARD_API_TARGET || 'http://127.0.0.1:5400',
					changeOrigin: true,
				},
				// supabase.kbve.com and kbve.com allow only *.kbve.com origins, so
				// dev reaches them same-origin; production calls them directly.
				'/supabase': {
					target: 'https://supabase.kbve.com',
					changeOrigin: true,
					rewrite: (p) => p.replace(/^\/supabase/, ''),
				},
				'/kbveapi': {
					target: 'https://kbve.com',
					changeOrigin: true,
					rewrite: (p) => p.replace(/^\/kbveapi/, ''),
				},
			},
		},
	},
});
