import { defineConfig } from 'astro/config';
import starlight from '@astrojs/starlight';
import tailwindcss from '@tailwindcss/vite';
import react from '@astrojs/react';
import sitemap from '@astrojs/sitemap';
import { fileURLToPath } from 'node:url';
import { readFileSync } from 'node:fs';

// The release this site is being built as, read from the version.toml that
// docs/project/discordsh.mdx names -- the file version-sync stamps the doc's
// version into before a build reads it. A version restated anywhere else is
// one that goes stale on the first release nobody remembered to edit it for.
//
// Read here rather than in the component that shows it, because this file runs
// in plain node: anything under src/ is bundled by Vite, which rewrites
// import.meta.url, and a path resolved against it lands somewhere else.
const versionToml = readFileSync(
  fileURLToPath(new URL('../version.toml', import.meta.url)),
  'utf8',
);
const version = versionToml.match(/^version *= *"([^"]+)"/m)?.[1];
if (!version) {
  throw new Error('no version line in ../version.toml');
}

// The pages that set noindex, and the ones with nothing to index.
const NOT_INDEXED = ['/auth/', '/dashboard/', '/discord/', '/offline/', '/profile/', '/s/', '/settings/', '/staff/', '/v/'];

export default defineConfig({
  // Starlight forced this before 0.43; the site's CSS is written against it.
  scopedStyleStrategy: 'where',
  site: 'https://discord.sh/',
  outDir: './dist',
  integrations: [
    starlight({
      title: 'Discord.sh',
      // This site has its own 404 in src/pages, and two routes claiming /404 is
      // a warning today and a build error in a later Astro.
      disable404Route: true,
      // A root locale: a named one prefixes sidebar links with /en/, which 404s.
      locales: { root: { label: 'English', lang: 'en' } },
      favicon: '/favicon.svg',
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
          attrs: { name: 'theme-color', content: '#0a0a0f' },
        },
        {
          tag: 'meta',
          attrs: { name: 'apple-mobile-web-app-title', content: 'Discord.sh' },
        },
        { tag: 'meta', attrs: { property: 'og:image', content: 'https://discord.sh/og.png' } },
        { tag: 'meta', attrs: { name: 'twitter:card', content: 'summary_large_image' } },
        { tag: 'meta', attrs: { name: 'twitter:image', content: 'https://discord.sh/og.png' } },
        { tag: 'link', attrs: { rel: 'icon', type: 'image/x-icon', href: '/favicon.ico' } },
        { tag: 'link', attrs: { rel: 'preconnect', href: 'https://hcaptcha.com' } },
        { tag: 'link', attrs: { rel: 'preconnect', href: 'https://assets.hcaptcha.com' } },
      ],
      routeMiddleware: './src/routeData.ts',
      social: [
        { icon: 'discord', label: 'Discord', href: 'https://kbve.com/discord' },
      ],
      customCss: [
        './src/styles/global.css',
      ],
      components: {
        Header: './src/components/header/Header.astro',
        Footer: './src/components/starlight/Footer.astro',
        MobileMenuToggle: './src/components/starlight/MobileMenuToggle.astro',
        ThemeProvider: './src/components/starlight/ThemeProvider.astro',
        ThemeSelect: './src/components/starlight/ThemeSelect.astro',
      },
      sidebar: [
        {
          label: 'Servers',
          items: [
            { label: 'List your server', link: '/servers/submit/' },
            { autogenerate: { directory: 'servers' } },
          ],
        },
        {
          label: 'Guides',
          items: [{ autogenerate: { directory: 'guides' } }],
        },
      ],
    }),
    react(),
    // Starlight brings its own sitemap unless one is here, and its own lists
    // every page: sign-in, the dashboard, staff, and the empty /s/ shell.
    sitemap({
      filter: (page) => !NOT_INDEXED.some((path) => new URL(page).pathname.startsWith(path)),
      customSitemaps: ['https://discord.sh/sitemap-listings.xml'],
    }),
  ],
  vite: {
    define: {
      __DISCORDSH_VERSION__: JSON.stringify(version),
    },
    plugins: [tailwindcss()],
  },
});
