import { ToastContainer } from '@kbve/astro/react/ToastContainer';
import { mountIsland } from '@/lib/mountIsland';

export function mountDroidOverlays(host: HTMLElement): void {
	mountIsland(host, <ToastContainer position="top-right" maxVisible={5} />);
}
