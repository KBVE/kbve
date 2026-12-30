import { defineConfig, fontProviders } from 'astro/config';
import starlight from '@astrojs/starlight';
// TODO: Re-enable once starlight-site-graph supports Zod 4 / Astro 6
// import starlightSiteGraph from 'starlight-site-graph';
import tailwindcss from '@tailwindcss/vite';
import react from '@astrojs/react';
import sitemap from '@astrojs/sitemap';
import worker from '@astropub/worker';
import { unified } from '@astrojs/markdown-remark';
import rehypeEmptyCode from './src/lib/rehype-empty-code.mjs';
import rehypeLinkAttrs from './src/lib/rehype-link-attrs.mjs';
import remarkMermaidBaked from './src/lib/remark-mermaid-baked.mjs';
import { createSitemapFilter } from './src/lib/sitemap-filter.mjs';
import { createSitemapLastmod } from '@kbve/astro/sitemap/lastmod';
import { readFileSync } from 'node:fs';
import https from 'node:https';
import { fileURLToPath } from 'node:url';
import { EXTERNAL_DOCS_ROOTS } from './src/lib/external-docs.mjs';

const DASH_PROXY_PREFIX = '/__dashproxy';

function dashProxyDevIntegration() {
	const attach = (server) => {
		console.log('[dash-proxy] dev proxy registered →', DASH_PROXY_PREFIX);
		server.middlewares.use((req, res, next) => {
			if (!req.url?.startsWith(DASH_PROXY_PREFIX + '/')) {
				return next();
			}
			const path = req.url.slice(DASH_PROXY_PREFIX.length);
			const upstream = https.request(
				{
					hostname: 'kbve.com',
					port: 443,
					path,
					method: req.method,
					headers: { ...req.headers, host: 'kbve.com' },
				},
				(upRes) => {
					res.writeHead(upRes.statusCode || 502, upRes.headers);
					upRes.pipe(res);
				},
			);
			upstream.on('error', (err) => {
				console.error('[dash-proxy] error', err.message);
				res.statusCode = 502;
				res.end('dash proxy error');
			});
			req.pipe(upstream);
		});
	};
	return {
		name: 'kbve-dash-proxy-dev',
		hooks: {
			'astro:server:setup': ({ server }) => attach(server),
		},
	};
}

// Inlined into <head> so it runs before the (edge-injected, async) ad script.
// Neutralizes malvertising forced redirects without removing AdSense.
const redirectGuard = readFileSync(
	fileURLToPath(new URL('./src/lib/redirect-guard.js', import.meta.url)),
	'utf-8',
);

export default defineConfig({
	// Starlight forced this before 0.43; the site's CSS is written against it.
	scopedStyleStrategy: 'where',
	// Self-hosted at build so first paint is not gated on a third-party
	// stylesheet, and so Astro can emit metric-matched fallbacks: swapping
	// Georgia for Lora/Playfair then does not reflow the page.
	fonts: [
		{
			provider: fontProviders.google(),
			name: 'Playfair Display',
			cssVariable: '--kbve-font-display-face',
			weights: ['400 700'],
			styles: ['normal', 'italic'],
			subsets: ['latin'],
			fallbacks: ['Palatino Linotype', 'Georgia', 'serif'],
		},
		{
			provider: fontProviders.google(),
			name: 'Lora',
			cssVariable: '--kbve-font-body-face',
			weights: ['400 600'],
			styles: ['normal', 'italic'],
			subsets: ['latin'],
			fallbacks: ['Georgia', 'Times New Roman', 'serif'],
		},
	],
	site: 'https://kbve.com',
	output: 'static',
	trailingSlash: 'always',
	outDir: './dist',
	// server/src/site.rs's ASSETS says why this is not _astro.
	build: { assets: '_kbve' },
	redirects: {
		'/dashboard/profile/': '/dashboard/',
		'/dashboard/gameops/vibeshine/': '/dashboard/vm/win-2-gmktec/',
		'/settings/': '/dashboard/',
		'/dashboard/graph/': '/graph/',
		'/dashboard/deps/': '/dashboard/security/#dependencies',
		'/dashboard/report/': '/dashboard/security/#workspace',
		'/dashboard/graph-explorer/': '/graph/',
		'/projects/': '/project/',
		'/project/graph-service/': '/project/graph/',
		'/project/mc-lobby/': '/project/mc/',
		'/project/mc-velocity/': '/project/mc/',
		'/project/kbve-mc/': '/project/mc/',
		'/project/discordsh-bot/': '/project/discordsh/',
		'/project/discordsh-web/': '/project/discordsh/',
		'/project/cryptothrone-server/': '/project/',
		'/project/cryptothrone/': '/project/',
		'/project/kbveitemdb/': '/project/kbveregistry/',
		'/project/kbvemapdb/': '/project/kbveregistry/',
		'/project/kbvenpcdb/': '/project/kbveregistry/',
		'/project/kbvequestdb/': '/project/kbveregistry/',
		'/project/kbveagones/': '/project/kbverows/',
		'/project/kbvecombat/': '/project/kbvegameplay/',
		'/project/kbvehexworld/': '/project/kbveworld/',
		'/project/kbvelibgit/': '/application/unreal/',
		'/project/kbvewasm/': '/application/unreal/',
		'/project/unreal-chuck-beta/': '/application/unreal/',
		'/project/unreal-chuck-dev/': '/application/unreal/',
		'/project/unreal-rentearth/': '/application/unreal/',
		'/project/unreal-rareicon/': '/application/unreal/',
		'/project/rentearth-web/': '/project/rentearth/',
		'/project/herbmail-web/': '/project/herbmail/',
		'/project/cityvote-web/': '/project/cityvote/',
		'/github/': '/git/',
		'/arcade/isometric/': '/arcade/',
		'/isometric/': '/arcade/',
		'/arcade/rareicon/': 'https://rareicon.com/play/',
		'/gaming/bitcraft/': '/gaming/',
		'/gaming/titanfall/': '/gaming/',
	},
	image: {
		domains: ['images.unsplash.com'],
	},
	// Prefetch warms destination HTML on hover so ClientRouter's swap
	// has zero wait-for-network latency on the common case. `hover`
	// strategy avoids the bandwidth cost of `viewport`/`load` while
	// still feeling instant. `prefetchAll: true` opts every internal
	// link in by default — individual links can opt out with
	// `data-astro-prefetch="false"`.
	prefetch: {
		prefetchAll: true,
		defaultStrategy: 'hover',
	},
	markdown: {
		processor: unified({
			remarkPlugins: [remarkMermaidBaked],
			rehypePlugins: [rehypeEmptyCode, rehypeLinkAttrs],
		}),
	},
	integrations: [
		dashProxyDevIntegration(),
		worker(),
		starlight({
			title: 'KBVE',
			favicon: '/favicon.ico',
			defaultLocale: 'root',
			locales: {
				root: { label: 'English', lang: 'en' },
			},
			editLink: {
				baseUrl:
					'https://github.com/KBVE/kbve/edit/main/apps/kbve/web',
			},
			// Expressive Code prunes shiki's theme list down to the themes it uses
			// itself, which are Starlight's own -- leaving none for astro's <Code>,
			// which BentoDoc renders with shiki's default github-dark.
			expressiveCode: { removeUnusedThemes: false },
			customCss: ['./src/styles/global.css'],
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
			routeMiddleware: './src/starlightRouteData.ts',
			components: {
				SiteTitle: './src/components/navigation/SiteTitle.astro',
				PageTitle: './src/components/navigation/PageTitle.astro',
				PageSidebar: './src/components/pagesidebar/PageSidebar.astro',
				Footer: './src/components/footer/AstroFooter.astro',
				ThemeProvider: './src/components/theme/ThemeProvider.astro',
				Head: './src/components/navigation/Head.astro',
				Header: './src/components/navigation/Header.astro',
				Sidebar: './src/components/navigation/Sidebar.astro',
				MarkdownContent:
					'./src/components/dashboard/MarkdownContent.astro',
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
					attrs: { name: 'theme-color', content: '#121312' },
				},
				{
					// Ad redirect guard — must execute before any ad script.
					tag: 'script',
					content: redirectGuard,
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
						content: 'KBVE',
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
						content: 'https://kbve.com/assets/images/brand/og-card.png',
					},
				},
				{
					tag: 'meta',
					attrs: {
						property: 'og:image:type',
						content: 'image/png',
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
						content: 'KBVE — open-source games, tools, and cloud infrastructure',
					},
				},
				{
					tag: 'meta',
					attrs: {
						name: 'twitter:image',
						content: 'https://kbve.com/assets/images/brand/og-card.png',
					},
				},
				{
					tag: 'meta',
					attrs: {
						name: 'twitter:image:alt',
						content: 'KBVE — open-source games, tools, and cloud infrastructure',
					},
				},
			],
			// TODO: Re-enable once starlight-site-graph supports Zod 4 / Astro 6
			// plugins: [starlightSiteGraph({ ... })],
			sidebar: [
				{
					label: 'Dashboard',
					collapsed: true,
					items: [
						{ label: 'Overview', link: '/dashboard/', attrs: { 'data-auth-visibility': 'auth' } },
						{ label: 'Portal', link: '/dashboard/portal/', attrs: { 'data-auth-visibility': 'staff' } },
						{
							label: 'Workspace',
							collapsed: true,
							items: [
								{ label: 'Kanban', link: '/dashboard/kanban/', attrs: { 'data-auth-visibility': 'auth' } },
								{ label: 'Graph', link: '/graph/', attrs: { 'data-auth-visibility': 'auth' } },
								{ label: 'Security', link: '/dashboard/security/', attrs: { 'data-auth-visibility': 'auth' } },
							],
						},
						{
							label: 'Agents',
							collapsed: true,
							items: [
								{ label: 'Overview', link: '/dashboard/agents/', attrs: { 'data-auth-visibility': 'auth' } },
								{ label: 'GitHub', link: '/dashboard/agents/github/', attrs: { 'data-auth-visibility': 'auth' } },
								{ label: 'DiscordSH', link: '/dashboard/agents/discordsh/', attrs: { 'data-auth-visibility': 'auth' } },
							],
						},
						{ label: 'API', link: '/dashboard/api/' },
						{ label: 'IDE', link: '/dashboard/ide/', attrs: { 'data-auth-visibility': 'staff' } },
						{
							label: 'GameOps',
							collapsed: true,
							items: [
								{ label: 'Overview', link: '/dashboard/gameops/', attrs: { 'data-auth-visibility': 'staff' } },
							],
						},
					],
				},
				{
					label: 'Project',
					collapsed: true,
					items: [{ label: 'Overview', link: '/project/' }],
				},
				{
					label: 'Media',
					collapsed: true,
					items: [
						{ label: 'Reel', link: '/media/reel/', attrs: { 'data-auth-visibility': 'staff' } },
					],
				},
				{
					label: 'Gaming',
					collapsed: true,
					items: [
						{ label: 'Overview', link: '/gaming/' },
						{
							label: 'Minecraft',
							collapsed: true,
							items: [{ label: 'Overview', link: '/mc/' }],
						},
						{
							label: 'Palworld',
							collapsed: true,
							items: [
								{ label: 'Overview', link: '/palworld/' },
								{ label: 'Map', link: '/palworld/map/' },
								{ label: 'Village Shop', link: '/palworld/palshop/village/' },
							],
						},
						{ label: 'League of Legends', link: '/gaming/lol/' },
						{ label: 'RimWorld', link: '/gaming/rimworld/' },
						{ label: 'WoW macros', link: '/gaming/wow/' },
						{ label: 'OSRS', link: '/osrs/' },

					],
				},
				{
					label: 'Applications',
					collapsed: true,
					items: [{ label: 'Overview', link: '/application/' }],
				},
				{
					label: 'Assets',
					collapsed: true,
					items: [
						{
							label: 'Crypto',
							items: [{ label: 'Overview', link: '/crypto/' }],
						},
						{
							label: 'Stocks',
							items: [{ label: 'Overview', link: '/stock/' }],
						},
					],
				},
				{
					label: 'Game Data',
					collapsed: true,
					items: [
						{
							label: 'GDD',
							items: [{ label: 'Overview', link: '/gdd/' }],
						},
						{
							label: 'ItemDB',
							items: [{ label: 'Overview', link: '/itemdb/' }],
						},
						{
							label: 'QuestDB',
							items: [{ label: 'Overview', link: '/questdb/' }],
						},
						{
							label: 'MapDB',
							items: [{ label: 'Overview', link: '/mapdb/' }],
						},
						{
							label: 'NpcDB',
							items: [{ label: 'Overview', link: '/npcdb/' }],
						},
						{
							label: 'TileDB',
							items: [{ label: 'Overview', link: '/tiledb/grass/' }],
						},
						{
							label: 'AbilityDB',
							items: [{ label: 'Overview', link: '/abilitydb/' }],
						},
						{
							label: 'SpellDB',
							items: [{ label: 'Overview', link: '/spelldb/' }],
						},
						{
							label: 'StatusDB',
							items: [{ label: 'Overview', link: '/statusdb/' }],
						},
						{
							label: 'CallingDB',
							items: [{ label: 'Overview', link: '/callingdb/' }],
						},
						{
							label: 'BattleDB',
							items: [{ label: 'Overview', link: '/battledb/' }],
						},
						{
							label: 'RuleDB',
							items: [{ label: 'Overview', link: '/ruledb/' }],
						},
						{
							label: 'ProfessionDB',
							items: [{ label: 'Overview', link: '/professiondb/' }],
						},
						{
							label: 'VehicleDB',
							items: [{ label: 'Overview', link: '/vehicledb/' }],
						},
						{
							label: 'DialogueDB',
							items: [{ label: 'Overview', link: '/dialoguedb/' }],
						},
					],
				},
				{
					label: 'Theory',
					collapsed: true,
					items: [{ label: 'Overview', link: '/theory/' }],
				},
				{
					label: 'Blog',
					collapsed: true,
					items: [{ label: 'Overview', link: '/blog/' }, 
						{
					label: 'Journal',
					collapsed: true,
					items: [{ label: 'Overview', link: '/journal/' }],
				}
					],
				},
				{
					label: 'Recipe',
					collapsed: true,
					items: [{ label: 'Overview', link: '/recipe/mango-juice/' }],
				},
				{
					label: 'Guides',
					collapsed: true,
					items: [{ label: 'Overview', link: '/guides/' }],
				},
				{
					label: 'Legal',
					collapsed: true,
					items: [{ label: 'Overview', link: '/legal/' }],
				},
			],
		}),
		react(),
		sitemap({
			filter: createSitemapFilter(
				fileURLToPath(new URL('.', import.meta.url)),
			),
			serialize: createSitemapLastmod({
				appDir: fileURLToPath(new URL('.', import.meta.url)),
				extraRoots: EXTERNAL_DOCS_ROOTS,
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
		plugins: [tailwindcss()],
		define: {
			'process.env.JEST_WORKER_ID': 'undefined',
			__DEV__: 'false',
			global: 'globalThis',
		},
		resolve: {
			// Most pages live in docs/, outside this package, and node would
			// resolve their imports from there -- up to a workspace root where pnpm
			// hoists nothing. Dedupe resolves these from the site instead. The
			// worker integration injects its polyfill into every module, the
			// workspace packages' included, so it is resolved the same way.
			dedupe: [
				'@astrojs/starlight',
				'@astropub/worker',
				'@kbve/droid',
				'@kbve/astro',
				'@kbve/arcade',
				'nanostores',
				'@nanostores/persistent',
			],
		},
		build: {
			rollupOptions: {
				// guacamole-common-js is loaded via vendored ESM at runtime behind
				// an @vite-ignore dynamic import — externalize so Rollup never
				// parses it.
				external: ['fsevents', /^\.\.\/pkg/, 'guacamole-common-js'],
			},
		},
		optimizeDeps: {
			include: ['@scalar/api-reference'],
			exclude: [
				'fsevents',
				'guacamole-common-js',
				'@kbve/droid',
				'@kbve/astro',
				'@kbve/arcade',
			],
		},
		ssr: {
			// These export raw TypeScript. Left external, dev SSR hands them to
			// node, which cannot follow their extensionless imports.
			noExternal: ['@kbve/droid', '@kbve/astro', '@kbve/arcade'],
			external: ['guacamole-common-js'],
		},
	},
});
