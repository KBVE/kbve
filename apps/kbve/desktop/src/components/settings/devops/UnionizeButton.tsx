import React, { useState } from 'react';
import { useTranslation } from 'react-i18next';
import { Loader2, Users } from 'lucide-react';
import { commands } from '@/bindings';
import { isResearch } from '@/lib/agentRefs';
import { useDevOpsStore } from '@/stores/devopsStore';
import { toast } from '@/stores/toastStore';

/** Asks every worker to record its progress and leave, then closes the master. */
export const UnionizeButton: React.FC = () => {
	const { t } = useTranslation();
	const [confirming, setConfirming] = useState(false);
	const [sending, setSending] = useState(false);
	const refreshSessions = useDevOpsStore((s) => s.refreshSessions);
	const agents = useDevOpsStore(
		(s) =>
			s.sessions.filter(
				(x) => x.name.startsWith('handy-') && !isResearch(x.name),
			).length,
	);

	const unionize = async () => {
		setSending(true);
		try {
			const result = await commands.unionizeSessions();
			if (result.status === 'ok') {
				toast.success(
					t('devops.unionize.sent'),
					t('devops.unionize.sentDetail', {
						workers: result.data.notified.length,
						skipped: result.data.skipped.length,
					}),
				);
				if (result.data.unknown.length > 0) {
					toast.error(
						t('devops.unionize.unknown'),
						result.data.unknown.join(', '),
					);
				}
				await refreshSessions(false);
			} else {
				toast.error(t('devops.unionize.failed'), result.error);
			}
		} finally {
			setSending(false);
			setConfirming(false);
		}
	};

	return (
		<div className="unionize">
			<div className="min-w-0">
				<h3 className="text-heading">{t('devops.unionize.title')}</h3>
				<p className="text-caption text-mid-gray">
					{confirming
						? t('devops.unionize.confirm', { count: agents })
						: t('devops.unionize.description')}
				</p>
			</div>
			<div className="flex shrink-0 items-center gap-2">
				{confirming && (
					<button
						type="button"
						className="ui-btn"
						onClick={() => setConfirming(false)}
						disabled={sending}>
						{t('devops.unionize.cancel')}
					</button>
				)}
				<button
					type="button"
					className={confirming ? 'ui-btn ui-btn--primary' : 'ui-btn'}
					disabled={sending || agents === 0}
					onClick={() => (confirming ? void unionize() : setConfirming(true))}>
					{sending ? (
						<Loader2 className="h-4 w-4 animate-spin" />
					) : (
						<Users className="h-4 w-4" />
					)}
					{confirming ? t('devops.unionize.go') : t('devops.unionize.title')}
				</button>
			</div>
		</div>
	);
};
