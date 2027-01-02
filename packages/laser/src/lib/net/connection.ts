export type ConnectionStatus =
	| 'connecting'
	| 'connected'
	| 'reconnecting'
	| 'closed';

export interface ConnectionState {
	status: ConnectionStatus;
	reason?: string;
	attempts: number;
	nextRetryMs?: number;
}

export interface ReconnectingSocketOptions {
	url: string | (() => string);
	protocols?: () => string[];
	maxAttempts?: number;
	baseDelayMs?: number;
	maxDelayMs?: number;
	closeReason?: (code: number, reason: string, everOpened: boolean) => string;
	shouldReconnect?: () => boolean;
}

export interface ReconnectingSocketHandlers {
	onOpen?: (ws: WebSocket) => void;
	onMessage?: (ev: MessageEvent) => void;
	onState?: (state: ConnectionState) => void;
}

const DEFAULT_BASE_DELAY = 1000;
const DEFAULT_MAX_DELAY = 15000;

export function defaultCloseReason(
	code: number,
	reason: string,
	everOpened: boolean,
): string {
	const trimmed = reason.trim();
	if (everOpened) {
		if (code === 1000) return 'disconnected';
		return trimmed || `server dropped connection (code ${code})`;
	}
	if (code === 1006) return 'cannot reach server — down or rejected';
	return trimmed || `connection refused (code ${code})`;
}

export class ReconnectingSocket {
	private ws: WebSocket | null = null;
	private closed = false;
	private attempts = 0;
	private everOpened = false;
	private timer = 0;
	private state: ConnectionState = { status: 'connecting', attempts: 0 };
	private readonly opts: Required<
		Omit<ReconnectingSocketOptions, 'url' | 'protocols' | 'shouldReconnect'>
	> &
		Pick<ReconnectingSocketOptions, 'url' | 'protocols' | 'shouldReconnect'>;
	private readonly handlers: ReconnectingSocketHandlers;

	constructor(
		opts: ReconnectingSocketOptions,
		handlers: ReconnectingSocketHandlers,
	) {
		this.opts = {
			maxAttempts: 0,
			baseDelayMs: DEFAULT_BASE_DELAY,
			maxDelayMs: DEFAULT_MAX_DELAY,
			closeReason: defaultCloseReason,
			...opts,
		};
		this.handlers = handlers;
	}

	getState(): ConnectionState {
		return this.state;
	}

	isOpen(): boolean {
		return this.ws?.readyState === WebSocket.OPEN;
	}

	send(data: string | ArrayBufferView | ArrayBuffer): void {
		if (this.isOpen()) this.ws!.send(data as string);
	}

	connect(): void {
		if (this.ws) return;
		this.closed = false;
		this.everOpened = false;
		this.setState({
			status: this.attempts === 0 ? 'connecting' : 'reconnecting',
			attempts: this.attempts,
			reason: this.state.reason,
		});

		const url =
			typeof this.opts.url === 'function'
				? this.opts.url()
				: this.opts.url;
		const ws = new WebSocket(url, this.opts.protocols?.());
		ws.binaryType = 'arraybuffer';
		this.ws = ws;

		ws.addEventListener('open', () => {
			this.attempts = 0;
			this.everOpened = true;
			this.setState({ status: 'connected', attempts: 0 });
			this.handlers.onOpen?.(ws);
		});
		ws.addEventListener('message', (ev: MessageEvent) =>
			this.handlers.onMessage?.(ev),
		);
		ws.addEventListener('close', (ev: CloseEvent) => {
			this.ws = null;
			const reason = this.opts.closeReason!(
				ev.code,
				ev.reason,
				this.everOpened,
			);
			if (this.closed) {
				this.setState({ status: 'closed', attempts: this.attempts });
				return;
			}
			if (this.opts.shouldReconnect && !this.opts.shouldReconnect()) {
				this.setState({
					status: 'closed',
					attempts: this.attempts,
					reason,
				});
				return;
			}
			this.attempts += 1;
			if (
				this.opts.maxAttempts > 0 &&
				this.attempts > this.opts.maxAttempts
			) {
				this.setState({
					status: 'closed',
					attempts: this.attempts,
					reason,
				});
				return;
			}
			const delay = Math.min(
				this.opts.baseDelayMs * 2 ** (this.attempts - 1),
				this.opts.maxDelayMs,
			);
			this.setState({
				status: 'reconnecting',
				attempts: this.attempts,
				reason,
				nextRetryMs: delay,
			});
			this.timer = window.setTimeout(() => this.connect(), delay);
		});
	}

	close(): void {
		this.closed = true;
		window.clearTimeout(this.timer);
		this.ws?.close();
		this.ws = null;
		this.setState({ status: 'closed', attempts: this.attempts });
	}

	private setState(next: ConnectionState): void {
		this.state = next;
		this.handlers.onState?.(next);
	}
}
