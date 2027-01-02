import dbWorkerUrl from '@kbve/droid/lib/workers/db-worker?worker&url';
import wsWorkerUrl from '@kbve/droid/lib/workers/ws-worker?worker&url';
import canvasWorkerUrl from '@kbve/droid/lib/workers/canvas-worker?worker&url';

export const workerURLs: Record<string, string> = {
	dbWorker: dbWorkerUrl,
	wsWorker: wsWorkerUrl,
	canvasWorker: canvasWorkerUrl,
};
