// Worker URL imports using Vite's ?worker&url static import syntax.
// Vite bundles these workers and provides servable URLs automatically.
//
// Resolved through @kbve/droid's export map rather than by walking five levels
// up into its source tree. Those subpaths point at the same files; the package
// boundary is what makes moving either project someone else's problem instead
// of a broken relative path.

import dbWorkerUrl from '@kbve/droid/lib/workers/db-worker?worker&url';
import wsWorkerUrl from '@kbve/droid/lib/workers/ws-worker?worker&url';
import canvasWorkerUrl from '@kbve/droid/lib/workers/canvas-worker?worker&url';

export const workerURLs: Record<string, string> = {
	dbWorker: dbWorkerUrl,
	wsWorker: wsWorkerUrl,
	canvasWorker: canvasWorkerUrl,
};
