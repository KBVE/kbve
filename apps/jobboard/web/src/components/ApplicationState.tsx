import type { GigApplication } from '../api/types';
import { contractHref } from '../lib/format';

const LABELS: Record<
	GigApplication['status'],
	{ label: string; tone: string }
> = {
	0: { label: 'Sent', tone: 'text-quest-300' },
	1: { label: 'Shortlisted', tone: 'text-quest-200' },
	2: { label: 'Accepted', tone: 'text-emerald-300' },
	3: { label: 'Declined', tone: 'text-zinc-400' },
	4: { label: 'Withdrawn', tone: 'text-zinc-400' },
};

/** Where an application stands and, once accepted, its contract. */
export function ApplicationState({
	application,
}: {
	application: Pick<GigApplication, 'status' | 'engagement'>;
}) {
	const { label, tone } = LABELS[application.status];
	const contract = application.engagement?.contract_id;
	return (
		<div className="flex flex-wrap items-baseline gap-x-3 gap-y-1 text-sm">
			<span className={`font-semibold ${tone}`}>{label}</span>
			{contract ? (
				<a
					href={contractHref(contract)}
					className="text-quest-300 underline hover:text-quest-200">
					Open the contract
				</a>
			) : application.status === 2 ? (
				<span className="text-xs text-zinc-400">
					The contract is not proposed yet
				</span>
			) : null}
		</div>
	);
}
