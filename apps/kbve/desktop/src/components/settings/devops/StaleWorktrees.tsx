import React, { useCallback, useEffect, useMemo, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { Loader2, RefreshCcw, Trash2 } from 'lucide-react';
import { commands, type WorktreeHealth } from '@/bindings';
import { DEFAULT_REPO } from '@/lib/forge';
import { loadActiveRepo } from '@/lib/forgeCache';
import { resolveCheckout } from '@/lib/checkout';
import { toast } from '@/stores/toastStore';

function reasons(
	h: WorktreeHealth,
	t: ReturnType<typeof useTranslation>['t'],
) {
	const out: string[] = [];
	if (h.missing) out.push(t('devops.stale.missing'));
	if (h.merged) out.push(t('devops.stale.merged'));
	if (h.upstream_gone) out.push(t('devops.stale.gone'));
	if (h.dirty) out.push(t('devops.stale.dirty'));
	if (h.in_use) out.push(t('devops.stale.inUse', { session: h.in_use }));
	if (h.idle_days !== null)
		out.push(t('devops.stale.idle', { days: h.idle_days }));
	return out.join(', ');
}

/** Finished worktrees, picked for removal, and long untouched ones shown for a look. */
export const StaleWorktrees: React.FC = () => {
	const { t } = useTranslation();
	const [checkout, setCheckout] = useState<string | null>(null);
	const [items, setItems] = useState<WorktreeHealth[] | null>(null);
	const [picked, setPicked] = useState<ReadonlySet<string>>(new Set());
	const [busy, setBusy] = useState<'scan' | 'clean' | null>(null);
	const [confirming, setConfirming] = useState(false);

	const scan = useCallback(
		async (path: string) => {
			setBusy('scan');
			const result = await commands.staleWorktrees(path);
			setBusy(null);
			if (result.status !== 'ok') {
				toast.error(t('devops.stale.scanFailed'), result.error);
				return;
			}
			setItems(result.data);
			setPicked(new Set(result.data.filter((h) => h.stale).map((h) => h.path)));
		},
		[t],
	);

	useEffect(() => {
		let live = true;
		void loadActiveRepo()
			.then((repo) => resolveCheckout(repo ?? DEFAULT_REPO))
			.then((path) => {
				if (!live || !path) return;
				setCheckout(path);
				void scan(path);
			});
		return () => {
			live = false;
		};
	}, [scan]);

	const sorted = useMemo(
		() =>
			[...(items ?? [])].sort(
				(a, b) =>
					Number(b.stale) - Number(a.stale) ||
					(b.idle_days ?? 0) - (a.idle_days ?? 0),
			),
		[items],
	);

	const toggle = (path: string) =>
		setPicked((prev) => {
			const next = new Set(prev);
			if (!next.delete(path)) next.add(path);
			return next;
		});

	const clean = async () => {
		if (!checkout) return;
		setBusy('clean');
		const result = await commands.cleanStaleWorktrees(checkout, [...picked]);
		setBusy(null);
		setConfirming(false);
		if (result.status !== 'ok') {
			toast.error(t('devops.stale.cleanFailed'), result.error);
			return;
		}
		toast.success(
			t('devops.stale.cleaned'),
			t('devops.stale.cleanedDetail', {
				removed: result.data.removed.length,
				kept: result.data.kept.length,
			}),
		);
		await scan(checkout);
	};

	if (!checkout)
		return (
			<p className="p-4 text-caption text-mid-gray">
				{t('devops.stale.noCheckout')}
			</p>
		);

	return (
		<div className="flex flex-col gap-3 p-4">
			<div className="flex items-center justify-between gap-3">
				<p className="text-sm text-mid-gray">
					{items === null
						? t('devops.stale.scanning')
						: t('devops.stale.summary', {
								stale: items.filter((h) => h.stale).length,
								shown: items.length,
							})}
				</p>
				<div className="flex items-center gap-2">
					<button
						type="button"
						className="ui-btn"
						disabled={busy !== null}
						onClick={() => void scan(checkout)}>
						{busy === 'scan' ? (
							<Loader2 className="h-4 w-4 animate-spin" />
						) : (
							<RefreshCcw className="h-4 w-4" />
						)}
						{t('devops.stale.rescan')}
					</button>
					{confirming && (
						<button
							type="button"
							className="ui-btn"
							onClick={() => setConfirming(false)}>
							{t('devops.stale.cancel')}
						</button>
					)}
					<button
						type="button"
						className={confirming ? 'ui-btn ui-btn--primary' : 'ui-btn'}
						disabled={busy !== null || picked.size === 0}
						onClick={() => (confirming ? void clean() : setConfirming(true))}>
						{busy === 'clean' ? (
							<Loader2 className="h-4 w-4 animate-spin" />
						) : (
							<Trash2 className="h-4 w-4" />
						)}
						{confirming
							? t('devops.stale.confirm', { count: picked.size })
							: t('devops.stale.remove', { count: picked.size })}
					</button>
				</div>
			</div>
			{sorted.length > 0 && (
				<ul className="flex max-h-96 flex-col overflow-y-auto">
					{sorted.map((h) => (
						<li
							key={h.path}
							className="border-b border-mid-gray/15 last:border-b-0">
							<label
								className={`flex items-start gap-3 px-1 py-2 ${h.stale ? 'cursor-pointer' : 'opacity-70'}`}>
								<input
									type="checkbox"
									className="mt-1"
									checked={picked.has(h.path)}
									disabled={!h.stale}
									onChange={() => toggle(h.path)}
								/>
								<span className="min-w-0 flex-1">
									<span className="block truncate text-sm" title={h.path}>
										{h.branch ?? h.path.split('/').pop()}
									</span>
									<span
										className="block truncate text-xs text-mid-gray"
										title={h.path}>
										{reasons(h, t)}
									</span>
								</span>
							</label>
						</li>
					))}
				</ul>
			)}
		</div>
	);
};
