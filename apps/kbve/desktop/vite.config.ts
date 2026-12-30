import { defineConfig } from 'vite';
import react from '@vitejs/plugin-react';
import tailwindcss from '@tailwindcss/vite';
import { resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const host = process.env.TAURI_DEV_HOST;
const root = fileURLToPath(new URL('.', import.meta.url));

import type { Plugin } from 'vite';

// Webview console is invisible in dev; the index.html boot guard POSTs
// errors here so they show up in the `cargo tauri dev` terminal.
function clientLog(): Plugin {
	return {
		name: 'kbve-client-log',
		configureServer(server) {
			server.middlewares.use('/__client_log', (req, res) => {
				let body = '';
				req.on('data', (c) => (body += c));
				req.on('end', () => {
					console.log('[webview]', body);
					res.statusCode = 204;
					res.end();
				});
			});
		},
	};
}

export default defineConfig({
	plugins: [
		react(),
		tailwindcss(),
		clientLog(),
	],
	resolve: {
		alias: [
			{ find: '@', replacement: resolve(root, 'src') },
			{
				find: 'react-i18next',
				replacement: resolve(root, 'src/i18n/react-i18next.ts'),
			},
		],
	},
	clearScreen: false,
	server: {
		port: 1421,
		strictPort: true,
		// Pre-transform the entry (and run dep optimization) at server start,
		// so the webview's first load never races the optimizer.
		warmup: {
			clientFiles: ['./src/main.tsx', './src/overlay/index.html'],
		},
		host: host || false,
		watch: {
			ignored: ['**/src-tauri/**'],
		},
	},
	build: {
		target: 'esnext',
		minify: !process.env.TAURI_DEBUG,
		sourcemap: !!process.env.TAURI_DEBUG,
		rollupOptions: {
			input: {
				main: resolve(root, 'index.html'),
				overlay: resolve(root, 'src/overlay/index.html'),
			},
		},
	},
});
