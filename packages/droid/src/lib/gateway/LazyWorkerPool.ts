import { WorkerPool } from './WorkerPool';

export interface LazyWorkerPoolConfig {
	size: number;
	workerUrl: string | URL;
}

/**
 * The DB pool only serves from.* and rpc calls, and session readiness never
 * needs it, so its workers are not spawned until the first such call. Starting
 * them in init() put N unused worker boots on the critical path of every
 * signed-in page.
 */
export class LazyWorkerPool {
	private pool?: WorkerPool;
	private starting?: Promise<WorkerPool>;
	private initPayload?: unknown;
	private terminated = false;

	constructor(private readonly config: LazyWorkerPoolConfig) {}

	configure(initPayload: unknown) {
		this.initPayload = initPayload;
		this.terminated = false;
	}

	get started(): boolean {
		return !!this.pool;
	}

	async send<T>(type: string, payload?: unknown): Promise<T> {
		const pool = await this.ensure();
		return pool.send<T>(type, payload);
	}

	private ensure(): Promise<WorkerPool> {
		if (this.pool) return Promise.resolve(this.pool);
		if (this.starting) return this.starting;
		if (this.terminated) {
			return Promise.reject(new Error('Worker pool terminated'));
		}
		if (this.initPayload === undefined) {
			return Promise.reject(new Error('Worker pool not initialized'));
		}

		const initPayload = this.initPayload;
		const pool = new WorkerPool(this.config);
		this.starting = (async () => {
			try {
				await pool.init();
				await Promise.all(
					Array.from({ length: this.config.size }, () =>
						pool.send('init', initPayload),
					),
				);
				if (this.terminated) {
					throw new Error('Worker pool terminated during startup');
				}
				this.pool = pool;
				return pool;
			} catch (err) {
				// A half-started pool would leak workers and a cached
				// rejection would make one failure permanent.
				pool.terminate();
				throw err;
			} finally {
				this.starting = undefined;
			}
		})();
		return this.starting;
	}

	terminate() {
		this.terminated = true;
		this.pool?.terminate();
		this.pool = undefined;
	}
}
