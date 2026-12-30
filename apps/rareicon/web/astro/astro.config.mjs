import { defineConfig, fontProviders } from 'astro/config';
import starlight from '@astrojs/starlight';
import tailwindcss from '@tailwindcss/vite';
import react from '@astrojs/react';
import sitemap from '@astrojs/sitemap';
import { fileURLToPath } from 'node:url';
import { readFileSync } from 'node:fs';
import { createSitemapLastmod } from '@kbve/astro/sitemap/lastmod';

// The release this site is being built as, read from the server's version.toml
// -- the same file CI watches to decide a new image should exist, and tags the
// image with. A version restated anywhere else is one that goes stale on the
// first release nobody remembered to edit it for.
//
// Read here rather than in the component that shows it, because this file runs
// in plain node: anything under src/ is bundled by Vite, which rewrites
// import.meta.url, and a path resolved against it lands somewhere else.
const versionToml = readFileSync(
	fileURLToPath(new URL('../server/version.toml', import.meta.url)),
	'utf8',
);
const version = versionToml.match(/^version *= *"([^"]+)"/m)?.[1];
if (!version) {
	throw new Error('no version line in ../server/version.toml');
}

// The isolation headers for the game, on the dev server only.
//
// In production `rareicon-web` stamps COOP/COEP/CORP on the /play subtree and
// nowhere else -- see web/server/src/static_site.rs for why it is that subtree
// and not the site. `astro dev` serves the same files with no headers at all,
// so `crossOriginIsolated` is false there and a page that reads it sees a
// different world from the deployed one. This is the same three headers on the
// same prefix, so the two agree.
const playIsolation = {
	name: 'rareicon-play-isolation',
	configureServer(server) {
		server.middlewares.use((req, res, next) => {
			// Vite serves public/ verbatim and has no directory index, so
			// /play/ alone is a 404 here while the deployed server answers it
			// with the page. Rewritten rather than redirected, so the URL under
			// test is the URL that ships.
			if (req.url === '/play' || req.url === '/play/') {
				req.url = '/play/index.html';
			}
			if (req.url?.startsWith('/play')) {
				res.setHeader('Cross-Origin-Opener-Policy', 'same-origin');
				res.setHeader('Cross-Origin-Embedder-Policy', 'require-corp');
				res.setHeader('Cross-Origin-Resource-Policy', 'same-origin');
			}
			next();
		});
	},
};

export default defineConfig({
	// Starlight forced this before 0.43; the site's CSS is written against it.
	scopedStyleStrategy: 'where',
	site: 'https://rareicon.com',
	output: 'static',
	trailingSlash: 'always',
	outDir: './dist',
	image: {
		domains: ['images.unsplash.com'],
	},
	prefetch: true,
	// Self-hosted rather than fetched from fonts.googleapis.com at runtime. The
	// two <link>s that used to live in head cost a stylesheet and eight font
	// files from two third-party origins, none of which could be preloaded
	// because their URLs are only known after the stylesheet parses. Astro
	// downloads them at build time, subsets to latin, and emits the preload for
	// the face the hero headline actually paints with.
	fonts: [
		{
			provider: fontProviders.google(),
			name: 'Playfair Display',
			cssVariable: '--ri-font-display',
			weights: [400, 600],
			styles: ['normal'],
			subsets: ['latin'],
			fallbacks: ['Georgia', 'serif'],
		},
		{
			provider: fontProviders.google(),
			name: 'Lora',
			cssVariable: '--ri-font-body',
			weights: [400, 600],
			styles: ['normal', 'italic'],
			subsets: ['latin'],
			fallbacks: ['Georgia', 'serif'],
		},
	],

	integrations: [
		starlight({
			title: 'RareIcon',
			favicon: '/favicon.svg',
			defaultLocale: 'root',
			locales: {
				root: { label: 'English', lang: 'en' },
			},
			editLink: {
				baseUrl:
					'https://github.com/KBVE/kbve/edit/main/apps/rareicon/web/astro',
			},
			expressiveCode: true,
			customCss: [
				'./src/styles/global.css',
				'./src/styles/landing.css',
				'./src/styles/pages.css',
				'./src/styles/auth.css',
				'./src/styles/icons.css',
			],
			social: [
				{
					icon: 'github',
					label: 'GitLab',
					href: 'https://github.com/KBVE/kbve',
				},
				{
					icon: 'discord',
					label: 'Discord',
					href: 'https://kbve.com/discord/',
				},
			],
			components: {
				PageTitle: './src/components/starlight/PageTitle.astro',
				Footer: './src/components/starlight/Footer.astro',
				Sidebar: './src/components/starlight/Sidebar.astro',
				Header: './src/components/starlight/Header.astro',
				Head: './src/components/starlight/Head.astro',
			},
			head: [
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
					attrs: { name: 'theme-color', content: '#0a0d15' },
				},
				{
					tag: 'meta',
					attrs: {
						property: 'og:type',
						content: 'website',
					},
				},
				{
					tag: 'meta',
					attrs: {
						property: 'og:site_name',
						content: 'RareIcon',
					},
				},
				{
					tag: 'meta',
					attrs: {
						name: 'twitter:card',
						content: 'summary_large_image',
					},
				},
				{
					tag: 'meta',
					attrs: {
						property: 'og:image',
						content:
							'https://rareicon.com/og.png',
					},
				},
				{
					tag: 'meta',
					attrs: {
						property: 'og:image:width',
						content: '1200',
					},
				},
				{
					tag: 'meta',
					attrs: {
						property: 'og:image:height',
						content: '630',
					},
				},
				{
					tag: 'meta',
					attrs: {
						property: 'og:image:alt',
						content:
							'RareIcon: a world that keeps its own hours. A stone house in Rareford with a goblin band on the green.',
					},
				},
				{
					tag: 'meta',
					attrs: {
						name: 'twitter:image',
						content:
							'https://rareicon.com/og.png',
					},
				},
				{
					tag: 'meta',
					attrs: {
						name: 'twitter:image:alt',
						content:
							'RareIcon: a world that keeps its own hours. A stone house in Rareford with a goblin band on the green.',
					},
				},
				{
					tag: 'meta',
					attrs: {
						name: 'twitter:site',
						content: '@kbve',
					},
				},
				{
					tag: 'meta',
					attrs: {
						name: 'twitter:creator',
						content: '@kbve',
					},
				},
			],
			sidebar: [
				// The game, first, because it is the thing. `/play/` is served
				// out of public/ rather than being a content page, so it is
				// named here explicitly -- autogenerate never sees it.
				{
					label: 'Play in Browser',
					link: '/play/',
					attrs: { target: '_self' },
				},
				{
					label: 'Steam',
					link: '/steam/',
				},
				{
					label: 'Open rooms',
					link: '/lobbies/',
				},
				{
					label: 'Press Kit',
					link: '/press/',
				},
				{
					label: 'Getting Started',
					items: [{ autogenerate: { directory: 'guides' } }],
				},
				{
					label: 'Game',
					items: [{ autogenerate: { directory: 'game' } }],
				},
				{
					label: 'Icons',
					collapsed: false,
					items: [
						{ label: 'Browse all', link: '/icons/' },
						{
							label: 'Categories',
							collapsed: true,
							items: [
								{
									label: 'Action',
									link: '/icons/category/action/',
								},
								{
									label: 'Commerce',
									link: '/icons/category/commerce/',
								},
								{
									label: 'Communication',
									link: '/icons/category/comms/',
								},
								{
									label: 'Files',
									link: '/icons/category/file/',
								},
								{
									label: 'Gamedev',
									link: '/icons/category/game/',
								},
								{
									label: 'Gaming platforms',
									link: '/icons/category/gaming/',
								},
								{
									label: 'Media',
									link: '/icons/category/media/',
								},
								{
									label: 'Navigation',
									link: '/icons/category/navigation/',
								},
								{
									label: 'Sci-fi',
									link: '/icons/category/sci-fi/',
								},
								{
									label: 'Social',
									link: '/icons/category/social/',
								},
								{
									label: 'Tech',
									link: '/icons/category/tech/',
								},
								{ label: 'UI', link: '/icons/category/ui/' },
								{
									label: 'Weapons',
									link: '/icons/category/weapon/',
								},
								{
									label: 'Weather',
									link: '/icons/category/weather/',
								},
							],
						},
						{
							label: 'Featured',
							collapsed: true,
							items: [
								{ label: 'Steam', link: '/icons/steam/' },
								{ label: 'GitHub', link: '/icons/github/' },
								{ label: 'Discord', link: '/icons/discord/' },
								{ label: 'itch.io', link: '/icons/itch/' },
								{ label: 'Bluesky', link: '/icons/bluesky/' },
								{ label: 'Sword', link: '/icons/sword/' },
								{ label: 'Shield', link: '/icons/shield/' },
								{ label: 'Crown', link: '/icons/crown/' },
								{ label: 'Rust', link: '/icons/rust/' },
								{ label: 'Python', link: '/icons/python/' },
								{ label: 'React', link: '/icons/react/' },
								{ label: 'Docker', link: '/icons/docker/' },
							],
						},
					],
				},
				{
					label: 'Account',
					items: [{ autogenerate: { directory: 'auth' } }],
				},
				{
					label: 'Journal',
					link: 'https://kbve.com/journal/',
					attrs: {
						target: '_blank',
						rel: 'noopener',
					},
				},
			],
		}),
		react(),
		sitemap({
			// The sitemap lists what should be indexed. The auth hand-offs and
			// the 404 carry noindex, and a sitemap naming them is a
			// contradiction search consoles report as an error.
			filter: (page) => !/^https:\/\/rareicon\.com\/(auth|404)\//.test(page),
			serialize: createSitemapLastmod({
				appDir: fileURLToPath(new URL('.', import.meta.url)),
			}),
			i18n: {
				defaultLocale: 'en',
				locales: {
					en: 'en',
				},
			},
		}),
	],
	vite: {
		define: {
			__RAREICON_VERSION__: JSON.stringify(version),
		},
		plugins: [tailwindcss(), playIsolation],
		resolve: {
			dedupe: ['react', 'react-dom', 'react/jsx-runtime'],
		},
		// Both packages ship TypeScript source with extensionless imports, which
		// only a bundler can resolve. Externalised, node loads them itself and
		// any server-rendered island that reaches them is a 500 -- which is
		// what /auth/login/ was, so sign-in had no page to start from.
		ssr: {
			noExternal: ['@kbve/astro', '@kbve/droid'],
		},
	},
});
