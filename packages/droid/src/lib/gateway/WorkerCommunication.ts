import type { BroadcastEvent } from './types';

export class WorkerCommunication {
	private bc: BroadcastChannel | null = null;
	private listeners = new Map<string, Set<(payload: unknown) => void>>();
	private channelName: string;

	constructor(channelName = 'supabase_events') {
		this.channelName = channelName;
		this.initBroadcastChannel();
	}

	private initBroadcastChannel() {
		try {
			if (typeof BroadcastChannel !== 'undefined') {
				this.bc = new BroadcastChannel(this.channelName);
				this.bc.onmessage = (e: MessageEvent) =>
					this.handleBroadcast(e.data);
			}
		} catch (err) {
			console.error(
				'[WorkerCommunication] Failed to initialize BroadcastChannel:',
				err,
			);
		}
	}

	broadcast(event: BroadcastEvent) {
		if (this.bc) {
			try {
				this.bc.postMessage(event);
			} catch (err) {
				console.error('[WorkerCommunication] Broadcast failed:', err);
			}
		}
	}

	private handleBroadcast(event: BroadcastEvent) {
		this.emit(event.type, event.data ?? event);
	}

	on(event: string, callback: (payload: unknown) => void): () => void {
		if (!this.listeners.has(event)) {
			this.listeners.set(event, new Set());
		}
		this.listeners.get(event)?.add(callback);

		return () => {
			const set = this.listeners.get(event);
			if (set) {
				set.delete(callback);
				if (set.size === 0) {
					this.listeners.delete(event);
				}
			}
		};
	}

	private emit(event: string, payload: unknown) {
		const listeners = this.listeners.get(event);
		if (listeners) {
			listeners.forEach((cb) => {
				try {
					cb(payload);
				} catch (err) {
					console.error(
						`[WorkerCommunication] Listener error for ${event}:`,
						err,
					);
				}
			});
		}
	}

	hasBroadcastChannel(): boolean {
		return this.bc !== null;
	}

	close() {
		if (this.bc) {
			this.bc.close();
			this.bc = null;
		}
		this.listeners.clear();
	}
}

let _instance: WorkerCommunication | null = null;

export function getWorkerCommunication(
	channelName?: string,
): WorkerCommunication {
	if (!_instance) {
		_instance = new WorkerCommunication(channelName);
	}
	return _instance;
}
