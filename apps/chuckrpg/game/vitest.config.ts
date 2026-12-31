import { defineConfig } from 'vitest/config';
import { cuts } from './cuts.vite.ts';
import { files } from './files.vite.ts';

// A file of no plans, as `bundled` writes it: node has no page to fetch /cuts.bin from.
const NO_CUTS = 'data:application/octet-stream;base64,BAAAAFtdICA=';

// Some tests walk whole levels: up to 26 s in CI, and more than a minute on a busy machine.
export default defineConfig({ plugins: [cuts(NO_CUTS), files()], test: { testTimeout: 180_000, fsModuleCachePath: 'node_modules/.vitest-cache' } });
