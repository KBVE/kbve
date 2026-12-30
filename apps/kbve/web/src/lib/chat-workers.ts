// Vite ?worker&url imports — resolves to hashed, servable URLs at build time.
//
// Separate from src/workers/supabase.*: those are the gateway's own
// SharedWorkers, booted by SupabaseGateway. These are droid's, and the chat
// room needs the ws one for window.kbve.ws.

import dbWorkerUrl from '@kbve/droid/lib/workers/db-worker?worker&url';
import wsWorkerUrl from '@kbve/droid/lib/workers/ws-worker?worker&url';
import canvasWorkerUrl from '@kbve/droid/lib/workers/canvas-worker?worker&url';

export const workerURLs: Record<string, string> = {
	dbWorker: dbWorkerUrl,
	wsWorker: wsWorkerUrl,
	canvasWorker: canvasWorkerUrl,
};
