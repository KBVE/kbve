import { defineConfig } from 'astro/config';
import starlight from '@astrojs/starlight';
import tailwindcss from '@tailwindcss/vite';
import react from '@astrojs/react';
import worker from '@astropub/worker';
import sitemap from '@astrojs/sitemap';
import { fileURLToPath } from 'node:url';
import { createSitemapLastmod } from '../../../packages/npm/astro/sitemap/lastmod.mjs';


export default defineConfig({
  site: 'https://chat.kbve.com',
  output: 'static',
  outDir: '../../../dist/apps/astro-irc',
  prefetch: true,
  integrations: [
    worker(),
    starlight({
      title: 'KBVE Chat',
      favicon: '/favicon.svg',
      head: [
        {
          tag: 'meta',
          attrs: { property: 'og:image', content: 'https://chat.kbve.com/og.png' },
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
          attrs: { name: 'twitter:image', content: 'https://chat.kbve.com/og.png' },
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
          attrs: { name: 'theme-color', content: '#13131c' },
        },
      ],
      social: [
        { icon: 'github', label: 'GitHub', href: 'https://github.com/kbve/kbve' },
        { icon: 'discord', label: 'Discord', href: 'https://kbve.com/discord' },
      ],
      customCss: [
        './src/styles/global.css',
      ],
      components: {
        Header: './src/components/header/Header.astro',
        Footer: './src/components/starlight/Footer.astro',
      },
      sidebar: [
        {
          label: 'Guides',
          items: [{ autogenerate: { directory: 'guides' } }],
        },
      ],
    }),
    react(),
    sitemap({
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
    plugins: [tailwindcss()],
  },
});
