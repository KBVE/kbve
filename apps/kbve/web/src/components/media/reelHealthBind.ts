import { finder, listen, scheduler, setText } from '../dashboard/binder';
import { HEALTH_CELLS, healthCells } from './reelHealth';
import { $reelHealth } from './reelService';

export function bindReelHealth(root: HTMLElement): () => void {
	const find = finder(root);
	const paint = () => {
		const cells = healthCells($reelHealth.get());
		for (const [id] of HEALTH_CELLS) {
			const el = find<HTMLElement>(`[data-rl-stat="${id}"]`);
			if (!el) continue;
			const c = cells[id];
			setText(el.querySelector('[data-v]'), c.value);
			setText(el.querySelector('[data-n]'), c.note);
			el.dataset['tone'] = c.tone;
			el.title = c.title;
		}
	};
	const unlisten = listen([$reelHealth], scheduler(paint));
	paint();
	return unlisten;
}
