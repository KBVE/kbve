/**
 * The release this site was built as.
 *
 * Substituted at build time by Vite from the version in the project's
 * package.json -- see astro.config.mjs for why that file is the one read.
 * Declared rather than imported: it does not exist until the bundler replaces
 * it.
 */
declare const __DISCORDSH_VERSION__: string;

export const VERSION: string = __DISCORDSH_VERSION__;
