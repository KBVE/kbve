import { SITE_GRAPH_WORKER_SOURCE } from './worker-source';
import type { SiteGraphData } from '../types';

let activePort: MessagePort | null = null;
let activeWorker: SharedWorker | null = null;
let blobUrl: string | null = null;

interface PendingResolver {
	resolve: (data: SiteGraphData) => void;
	reject: (err: Error) => void;
}
const pending = new Map<string, PendingResolver>();

function attachListener(port: MessagePort): void {
	port.onmessage = (e: MessageEvent) => {
		const { type, requestId, data, message } = e.data ?? {};
		if (!requestId) return;
		const resolver = pending.get(requestId);
		if (!resolver) return;
		pending.delete(requestId);
		if (type === 'data') resolver.resolve(data);
		else if (type === 'error') resolver.reject(new Error(message));
	};
}

export function setSiteGraphWorker(port: MessagePort | null): void {
	activePort = port;
	if (port) {
		attachListener(port);
		port.start?.();
	}
}

export function getSiteGraphWorkerPort(): MessagePort | null {
	return activePort;
}

export function clearSiteGraphWorker(): void {
	activePort = null;
	activeWorker = null;
	if (blobUrl) {
		try {
			URL.revokeObjectURL(blobUrl);
		} catch {
		}
		blobUrl = null;
	}
}

export function createSiteGraphWorker(): SharedWorker | null {
	if (activeWorker) return activeWorker;
	if (typeof SharedWorker === 'undefined') return null;
	if (typeof Blob === 'undefined' || typeof URL === 'undefined') return null;

	try {
		const blob = new Blob([SITE_GRAPH_WORKER_SOURCE], {
			type: 'application/javascript',
		});
		blobUrl = URL.createObjectURL(blob);
		activeWorker = new SharedWorker(blobUrl, { name: 'kbve-sitegraph' });
		setSiteGraphWorker(activeWorker.port);
		return activeWorker;
	} catch {
		blobUrl = null;
		activeWorker = null;
		return null;
	}
}

function resolveEndpoint(endpoint: string): string {
	try {
		if (typeof window === 'undefined') return endpoint;
		return new URL(endpoint, window.location.href).toString();
	} catch {
		return endpoint;
	}
}

const WORKER_TIMEOUT_MS = 10_000;

export function fetchViaWorker(
	endpoint: string,
	timeoutMs = WORKER_TIMEOUT_MS,
): Promise<SiteGraphData> | null {
	const port = activePort;
	if (!port) return null;
	const requestId = `${Date.now()}-${Math.random().toString(36).slice(2)}`;
	const absoluteEndpoint = resolveEndpoint(endpoint);
	return new Promise<SiteGraphData>((resolve, reject) => {
		const timer = setTimeout(() => {
			if (pending.delete(requestId)) {
				reject(new Error('SiteGraph worker timed out'));
			}
		}, timeoutMs);
		pending.set(requestId, {
			resolve: (data) => {
				clearTimeout(timer);
				resolve(data);
			},
			reject: (err) => {
				clearTimeout(timer);
				reject(err);
			},
		});
		try {
			port.postMessage({
				type: 'get',
				endpoint: absoluteEndpoint,
				requestId,
			});
		} catch (err) {
			clearTimeout(timer);
			pending.delete(requestId);
			reject(err instanceof Error ? err : new Error(String(err)));
		}
	});
}
