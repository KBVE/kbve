import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';

import { defineConfig } from 'astro/config';
import starlight from '@astrojs/starlight';
import tailwindcss from '@tailwindcss/vite';
import react from '@astrojs/react';

/// The api crate manifest is the single source of the deployed version; the
/// site ships inside that image, so its footer reports the same number.
function apiVersion() {
  try {
    const manifest = readFileSync(
      fileURLToPath(new URL('../api/Cargo.toml', import.meta.url)),
      'utf8',
    );
    return manifest.match(/^version\s*=\s*"([^"]+)"/m)?.[1] ?? 'dev';
  } catch {
    return 'dev';
  }
}

process.env.PUBLIC_HERBMAIL_VERSION = apiVersion();

export default defineConfig({
  site: 'https://herbmail.com',
  outDir: '../../../dist/apps/herbmail-web',
  integrations: [
    starlight({
      title: 'Herbmail',
      favicon: '/favicon.svg',
      head: [
        {
          tag: 'meta',
          attrs: { property: 'og:image', content: 'https://herbmail.com/og.png' },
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
          attrs: { name: 'twitter:image', content: 'https://herbmail.com/og.png' },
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
          attrs: { name: 'theme-color', content: '#0e1512' },
        },
      ],
      social: [],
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
  ],
  vite: {
    plugins: [tailwindcss()],
  },
});
