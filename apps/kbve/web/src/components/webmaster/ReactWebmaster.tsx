import { memo, useCallback, useEffect, useState } from 'react';
import { Trash2, X } from 'lucide-react';
import { cn } from '@/lib/utils';
import { webmasterService } from './serviceWebmaster';

const labelClass =
	'text-xs uppercase tracking-wider text-[var(--sl-color-gray-3,#8b949e)]';

const chipClass = cn(
	'inline-flex items-center gap-1 px-2 py-1 rounded-full',
	'bg-[var(--bento-glass-bg,#161b22)]',
	'border border-[var(--bento-hairline-strong,#30363d)]',
	'text-sm text-[var(--sl-color-text,#e6edf3)]',
);

const HistoryChip = memo(function HistoryChip({ d }: { d: string }) {
	const onSelect = useCallback(() => webmasterService.setDomain(d), [d]);
	const onRemove = useCallback(
		() => webmasterService.removeFromHistory(d),
		[d],
	);
	return (
		<div className={chipClass}>
			<button
				type="button"
				onClick={onSelect}
				className="hover:text-[var(--sl-color-accent-high,#79c0ff)]">
				{d}
			</button>
			<button
				type="button"
				onClick={onRemove}
				aria-label={`Remove ${d}`}
				className="text-[var(--sl-color-gray-3,#8b949e)] hover:text-[var(--sl-color-orange,#f0883e)]">
				<X size={12} />
			</button>
		</div>
	);
});

// History lives in localStorage, so the server markup is always empty and the
// first client render must match it; chips arrive in an effect, into the slot
// AstroWebmasterTool reserves for them.
function HistoryChips() {
	const [history, setHistory] = useState<readonly string[]>([]);
	useEffect(
		() =>
			// Toggled here rather than in a separate effect: subscribe calls back
			// synchronously with the stored value, so the inline script's
			// reservation is never dropped on the empty first render.
			webmasterService.$history.subscribe((next) => {
				document
					.querySelector('.webmaster-history')
					?.toggleAttribute('data-has-history', next.length > 0);
				setHistory(next);
			}),
		[],
	);
	const onClear = useCallback(() => webmasterService.clearHistory(), []);

	// The wrapper stays so client:visible always has an element to observe.
	if (history.length === 0) return <div />;

	return (
		<div className="flex flex-col gap-2">
			<div className="flex items-center justify-between">
				<span className={labelClass}>Recent</span>
				<button
					type="button"
					onClick={onClear}
					className="inline-flex items-center gap-1 text-xs text-[var(--sl-color-gray-3,#8b949e)] hover:text-[var(--sl-color-text,#e6edf3)]">
					<Trash2 size={12} />
					Clear
				</button>
			</div>
			<div className="flex flex-wrap gap-2">
				{history.map((d) => (
					<HistoryChip key={d} d={d} />
				))}
			</div>
		</div>
	);
}

export default function ReactWebmaster() {
	useEffect(() => {
		const unsubField = webmasterService.bindDomainField();
		const unsubTools = webmasterService.bindToolButtons();
		return () => {
			unsubField();
			unsubTools();
		};
	}, []);

	return <HistoryChips />;
}
