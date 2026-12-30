/**
 * The release this site was built as.
 *
 * Substituted at build time by Vite from the value astro.config.mjs reads out
 * of the server's version.toml -- see the comment there for why that file is
 * the one asked. Declared rather than imported: it does not exist until the
 * bundler replaces it.
 */
declare const __RAREICON_VERSION__: string;

export const VERSION: string = __RAREICON_VERSION__;
