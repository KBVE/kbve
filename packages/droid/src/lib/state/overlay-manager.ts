import type { Remote } from 'comlink';
import type { CanvasWorkerAPI } from '../workers/canvas-worker';
import { addToast, removeToast } from './toasts';
import { openTooltip, closeTooltip, openModal, closeModal } from './ui';
import type {
	ToastPayload,
	TooltipPayload,
	ModalPayload,
} from '../types/ui-event-types';

export type RenderPath = 'dom' | 'canvas' | 'auto';

interface OverlayManagerConfig {
	preferredPath: RenderPath;
	canvasWorker?: Remote<CanvasWorkerAPI>;
}

export class OverlayManager {
	private path: RenderPath;
	private canvasWorker: Remote<CanvasWorkerAPI> | null;
	private canvasBound = false;

	constructor(config: OverlayManagerConfig) {
		this.path = config.preferredPath;
		this.canvasWorker = config.canvasWorker ?? null;
	}

	private get effectivePath(): 'dom' | 'canvas' {
		if (this.path === 'canvas' && this.canvasBound && this.canvasWorker) {
			return 'canvas';
		}
		if (this.path === 'auto' && this.canvasBound && this.canvasWorker) {
			return 'canvas';
		}
		return 'dom';
	}

	async bindCanvas(
		canvasEl: HTMLCanvasElement,
		dbGet: (key: string) => Promise<string | null>,
	): Promise<void> {
		if (!this.canvasWorker) {
			console.warn('[OverlayManager] No canvas worker available');
			return;
		}
		const offscreen = canvasEl.transferControlToOffscreen();
		await this.canvasWorker.bindUICanvas(offscreen, dbGet);
		this.canvasBound = true;
	}

	toast(payload: ToastPayload): void {
		if (this.effectivePath === 'canvas') {
			void this.canvasWorker?.addCanvasToast(payload);
		}
		addToast(payload);
	}

	dismissToast(id: string): void {
		if (this.effectivePath === 'canvas') {
			void this.canvasWorker?.removeCanvasToast(id);
		}
		removeToast(id);
	}

	showTooltip(payload: TooltipPayload): void {
		if (this.effectivePath === 'canvas') {
			void this.canvasWorker?.showCanvasTooltip(payload);
		}
		openTooltip(payload.id);
	}

	hideTooltip(id?: string): void {
		if (this.effectivePath === 'canvas') {
			void this.canvasWorker?.showCanvasTooltip(null);
		}
		closeTooltip(id);
	}

	showModal(payload: ModalPayload): void {
		if (this.effectivePath === 'canvas') {
			void this.canvasWorker?.showCanvasModal(payload);
		}
		openModal(payload.id);
	}

	hideModal(id?: string): void {
		if (this.effectivePath === 'canvas') {
			void this.canvasWorker?.showCanvasModal(null);
		}
		closeModal(id);
	}

	setPath(path: RenderPath): void {
		this.path = path;
	}

	async destroy(): Promise<void> {
		if (this.canvasBound && this.canvasWorker) {
			await this.canvasWorker.unbindUICanvas();
			this.canvasBound = false;
		}
	}
}
