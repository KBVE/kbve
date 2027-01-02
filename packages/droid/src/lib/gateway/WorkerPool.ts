import type { WorkerMessage, WorkerResponse } from './types';

export interface WorkerPoolConfig {
	size: number;
	workerUrl: string | URL;
}

export class WorkerPool {
	private workers: Worker[] = [];
	private poolSize: number;
	private roundRobinIndex = 0;
	private pending = new Map<
		string,
		{
			resolve: (value: unknown) => void;
			reject: (reason?: unknown) => void;
			workerId: number;
		}
	>();
	private workerUrl: string | URL;
	private workerRetryCount = new Map<number, number>();
	private workerRetryTimers = new Map<
		number,
		ReturnType<typeof setTimeout>
	>();

	private readonly MAX_RETRY_ATTEMPTS = 3;
	private readonly BASE_RETRY_DELAY_MS = 1000;
	private readonly MAX_RETRY_DELAY_MS = 8000;
	private readonly REQUEST_TIMEOUT_MS = 30000;

	constructor(config: WorkerPoolConfig) {
		this.poolSize = config.size;
		this.workerUrl = config.workerUrl;
	}

	async init(): Promise<void> {
		console.log(
			`[WorkerPool] Initializing pool with ${this.poolSize} workers`,
		);

		for (let i = 0; i < this.poolSize; i++) {
			try {
				const worker = new Worker(this.workerUrl, {
					type: 'module',
					name: `db-worker-${i}`,
				});

				worker.onmessage = (e: MessageEvent) =>
					this.handleMessage(e.data, i);
				worker.onerror = (err) => this.handleError(err, i);

				this.workers.push(worker);
				console.log(`[WorkerPool] Worker ${i} initialized`);
			} catch (err) {
				console.error(
					`[WorkerPool] Failed to create worker ${i}:`,
					err,
				);
				throw err;
			}
		}

		await Promise.all(
			this.workers.map((_worker, i) =>
				this.sendToWorker(i, {
					id: crypto.randomUUID(),
					type: 'ping',
					payload: {},
				}),
			),
		);

		console.log('[WorkerPool] All workers ready');
	}

	private getNextWorker(): number {
		const workerId = this.roundRobinIndex;
		this.roundRobinIndex = (this.roundRobinIndex + 1) % this.poolSize;
		return workerId;
	}

	private sendToWorker<T>(
		workerId: number,
		message: WorkerMessage,
	): Promise<T> {
		return new Promise<T>((resolve, reject) => {
			const worker = this.workers[workerId];
			if (!worker) {
				return reject(new Error(`Worker ${workerId} not available`));
			}

			const timer = setTimeout(() => {
				if (this.pending.has(message.id)) {
					this.pending.delete(message.id);
					reject(
						new Error(
							`Worker ${workerId} request ${message.type} timed out after ${this.REQUEST_TIMEOUT_MS}ms`,
						),
					);
				}
			}, this.REQUEST_TIMEOUT_MS);

			this.pending.set(message.id, {
				resolve: (value: unknown) => {
					clearTimeout(timer);
					resolve(value as T);
				},
				reject: (err: unknown) => {
					clearTimeout(timer);
					reject(err);
				},
				workerId,
			});

			try {
				worker.postMessage(message);
			} catch (err) {
				clearTimeout(timer);
				this.pending.delete(message.id);
				reject(err);
			}
		});
	}

	send<T>(type: string, payload?: unknown): Promise<T> {
		const workerId = this.getNextWorker();
		const id = crypto.randomUUID();
		const message: WorkerMessage = { id, type, payload };

		return this.sendToWorker<T>(workerId, message);
	}

	private handleMessage(response: WorkerResponse, workerId: number) {
		const { id, ok, data, error, code } = response;

		if (!id) {
			console.warn(
				`[WorkerPool] Worker ${workerId} sent message without ID:`,
				response,
			);
			return;
		}

		const pending = this.pending.get(id);
		if (!pending) {
			console.warn(
				`[WorkerPool] Received response for unknown request ${id}`,
			);
			return;
		}

		this.pending.delete(id);

		if (ok) {
			pending.resolve(data);
		} else {
			pending.reject(
				Object.assign(new Error(error || 'Worker request failed'), {
					...(code ? { code } : {}),
				}),
			);
		}
	}

	private handleError(error: ErrorEvent, workerId: number) {
		console.error(`[WorkerPool] Worker ${workerId} error:`, error);

		const failedRequests: string[] = [];
		for (const [id, pending] of this.pending.entries()) {
			if (pending.workerId === workerId) {
				pending.reject(
					new Error(`Worker ${workerId} crashed: ${error.message}`),
				);
				failedRequests.push(id);
			}
		}

		failedRequests.forEach((id) => this.pending.delete(id));

		this.scheduleWorkerRecreation(workerId);
	}

	private scheduleWorkerRecreation(workerId: number) {
		const retryCount = this.workerRetryCount.get(workerId) || 0;

		if (retryCount >= this.MAX_RETRY_ATTEMPTS) {
			console.error(
				`[WorkerPool] Worker ${workerId} has failed ${retryCount} times. Giving up.`,
			);
			this.workerRetryCount.delete(workerId);
			return;
		}

		const delay = Math.min(
			this.BASE_RETRY_DELAY_MS * Math.pow(2, retryCount),
			this.MAX_RETRY_DELAY_MS,
		);

		console.log(
			`[WorkerPool] Scheduling worker ${workerId} recreation in ${delay}ms (attempt ${retryCount + 1}/${this.MAX_RETRY_ATTEMPTS})`,
		);

		const existingTimer = this.workerRetryTimers.get(workerId);
		if (existingTimer) {
			clearTimeout(existingTimer);
		}

		const timer = setTimeout(() => {
			this.workerRetryTimers.delete(workerId);
			this.recreateWorker(workerId);
		}, delay);

		this.workerRetryTimers.set(workerId, timer);
		this.workerRetryCount.set(workerId, retryCount + 1);
	}

	private async recreateWorker(workerId: number) {
		const retryCount = this.workerRetryCount.get(workerId) || 0;
		console.log(
			`[WorkerPool] Attempting to recreate worker ${workerId} (attempt ${retryCount}/${this.MAX_RETRY_ATTEMPTS})`,
		);

		try {
			const worker = new Worker(this.workerUrl, {
				type: 'module',
				name: `db-worker-${workerId}`,
			});

			worker.onmessage = (e: MessageEvent) =>
				this.handleMessage(e.data, workerId);
			worker.onerror = (err) => this.handleError(err, workerId);

			this.workers[workerId] = worker;

			await this.sendToWorker(workerId, {
				id: crypto.randomUUID(),
				type: 'ping',
				payload: {},
			});

			console.log(
				`[WorkerPool] Worker ${workerId} recreated successfully`,
			);
			this.workerRetryCount.delete(workerId);
		} catch (err) {
			console.error(
				`[WorkerPool] Failed to recreate worker ${workerId}:`,
				err,
			);
		}
	}

	terminate() {
		console.log('[WorkerPool] Terminating all workers');

		this.workerRetryTimers.forEach((timer) => clearTimeout(timer));
		this.workerRetryTimers.clear();
		this.workerRetryCount.clear();

		this.workers.forEach((worker, i) => {
			try {
				worker.terminate();
			} catch (err) {
				console.error(
					`[WorkerPool] Error terminating worker ${i}:`,
					err,
				);
			}
		});

		this.workers = [];
		this.pending.clear();
	}

	getStats() {
		return {
			size: this.poolSize,
			activeWorkers: this.workers.length,
			pendingRequests: this.pending.size,
			nextWorker: this.roundRobinIndex,
		};
	}
}
