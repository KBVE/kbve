declare module 'd3-sankey' {
	export function sankey<N = unknown, L = unknown>(): any;
	export function sankeyLinkHorizontal(): any;
	export const sankeyLeft: any;
	export const sankeyRight: any;
	export const sankeyCenter: any;
	export const sankeyJustify: any;
}
declare module 'guacamole-common-js';
declare module '@novnc/novnc' {
	export default class RFB extends EventTarget {
		constructor(target: HTMLElement, channel: WebSocket);
		viewOnly: boolean;
		scaleViewport: boolean;
		focus(options?: FocusOptions): void;
		disconnect(): void;
		sendCtrlAltDel(): void;
	}
}
