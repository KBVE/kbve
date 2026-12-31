import { defineConfig } from 'vite';
import { cuts } from './cuts.vite.ts';
import { files } from './files.vite.ts';

export default defineConfig({
	// Discord serves an Activity from a mapped folder, so every URL is relative.
	base: './',
	plugins: [cuts(), files()],
	worker: { plugins: () => [files()] },
	server: {
		host: '127.0.0.1',
		port: 5230,
		// Supabase lets no page of 127.0.0.1 ask it.
		// The zone, if one runs here with a SAVES_DB, keeps the characters.
		proxy: { '/saves': 'http://127.0.0.1:7211', '/supabase': { target: 'https://supabase.kbve.com', changeOrigin: true, rewrite: (path) => path.replace(/^\/supabase/, '') } },
	},
});
