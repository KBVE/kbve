import { ToastContainer, ModalOverlay } from '@kbve/astro';

export function OverlayShell() {
	return (
		<>
			<ToastContainer position="bottom-right" maxVisible={5} />
			<ModalOverlay id="generic" title="Notice" />
		</>
	);
}
