import { bindTips, hideTip } from '@kbve/astro/tooltip/tip';
import {
	showItemModal,
	showListModal,
	type KanbanItemInfo,
	type KanbanListInfo,
} from './kanbanItemModal';
import { COLUMN_ORDER, readKanbanData, type KanbanData } from './kanbanData';

/**
 * Server-drawn charts carry their click targets as data-kb-* attributes:
 *
 *   data-kb-list-col / -list-date    the list modal for that column or date
 *   data-kb-item + data-kb-col       the item modal
 *
 * Hover is data-tip, bound by the shared tooltip.
 */
export function bindKanbanChart(
	chart: HTMLElement,
	data: KanbanData,
): () => void {
	const unbindTips = bindTips(chart, { follow: 'pointer' });

	const onClick = (e: MouseEvent) => {
		const el = (e.target as Element | null)?.closest<HTMLElement>(
			'[data-kb-item],[data-kb-list-col],[data-kb-list-date]',
		);
		if (!el || !chart.contains(el)) return;
		const col = el.dataset.kbCol ?? el.dataset.kbListCol;

		if (el.dataset.kbItem) {
			const number = Number(el.dataset.kbItem);
			const item = (col ? (data.columns[col] ?? []) : []).find(
				(i) => i.number === number,
			);
			if (!item) return;
			e.preventDefault();
			e.stopPropagation();
			hideTip();
			showItemModal({ ...item, column: col });
			return;
		}

		let items: KanbanItemInfo[];
		let title: string;
		if (el.dataset.kbListCol) {
			title = el.dataset.kbListCol;
			items = (data.columns[title] ?? []).map((i) => ({
				...i,
				column: title,
			}));
		} else {
			title = el.dataset.kbListDate ?? '';
			items = COLUMN_ORDER.flatMap((c) =>
				(data.columns[c] ?? [])
					.filter((i) => i.date === title)
					.map((i) => ({ ...i, column: c })),
			);
		}
		e.preventDefault();
		e.stopPropagation();
		hideTip();
		showListModal({
			title,
			subtitle: el.dataset.kbSubtitle ?? '',
			accentColor: el.dataset.kbAccent ?? '',
			items,
		});
	};

	chart.addEventListener('click', onClick);

	return () => {
		chart.removeEventListener('click', onClick);
		unbindTips();
	};
}

/**
 * Bind every `[data-kb-chart]` once it nears the viewport, so a chart nobody
 * scrolls to never loads the tooltip or modal code.
 */
export function bindKanbanCharts(root: ParentNode = document): () => void {
	const data = readKanbanData();
	const charts = Array.from(
		root.querySelectorAll<HTMLElement>('[data-kb-chart]'),
	);
	if (!data || charts.length === 0) return () => {};

	const unbind: Array<() => void> = [];
	const observer = new IntersectionObserver(
		(entries) => {
			for (const entry of entries) {
				if (!entry.isIntersecting) continue;
				observer.unobserve(entry.target);
				const el = entry.target as HTMLElement;
				unbind.push(bindKanbanChart(el, data));
			}
		},
		{ rootMargin: '200px' },
	);
	for (const chart of charts) observer.observe(chart);

	return () => {
		observer.disconnect();
		for (const fn of unbind) fn();
	};
}

export type { KanbanItemInfo, KanbanListInfo };
