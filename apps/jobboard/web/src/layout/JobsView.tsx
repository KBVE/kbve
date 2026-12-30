import { useEffect, useState } from 'react';
import {
	useInfiniteQuery,
	useMutation,
	useQueryClient,
	type InfiniteData,
} from '@tanstack/react-query';
import {
	acceptGigApplication,
	fetchGigApplications,
	fetchMyGigApplications,
	fetchMyGigs,
	moveGigApplication,
} from '../api/client';
import type { Gig, GigApplication } from '../api/types';
import { ApplicationState } from '../components/ApplicationState';
import { fieldCls, labelCls } from '../components/form';
import { Button, EmptyState, ErrorNote, More, Spinner } from '../components/ui';
import { isUserId, namedTotal, toCents } from '../lib/agreedRate';
import { useAuth } from '../lib/auth';
import { formatMoney, formatProposal } from '../lib/format';

const GIG_STATES: Record<Gig['status'], string> = {
	0: 'Draft',
	1: 'Held for review',
	2: 'Open',
	4: 'Filled',
	8: 'Closed',
	16: 'Expired',
};

const flat = <P, T>(
	data: InfiniteData<P> | undefined,
	rows: (page: P) => T[],
): T[] => data?.pages.flatMap(rows) ?? [];

export function JobsView() {
	const { user } = useAuth();
	if (!user) return null;
	return (
		<div className="space-y-10 text-zinc-100">
			{user.can_take && <MyApplications userId={user.id} />}
			{user.can_post && <MyGigs userId={user.id} />}
		</div>
	);
}

function Failure({ error }: { error: Error | null }) {
	return error ? (
		<p role="alert" className="mt-2 text-sm text-red-400">
			{error.message}
		</p>
	) : null;
}

function MyApplications({ userId }: { userId: string }) {
	const queryClient = useQueryClient();
	const query = useInfiniteQuery({
		queryKey: ['my-gig-applications', userId, 'all'],
		queryFn: ({ pageParam }) => fetchMyGigApplications({ cursor: pageParam }),
		initialPageParam: undefined as string | undefined,
		getNextPageParam: (last) => last.next_cursor ?? undefined,
	});
	const withdraw = useMutation({
		mutationFn: (id: string) => moveGigApplication(id, 'withdraw'),
		onSettled: () =>
			queryClient.invalidateQueries({
				queryKey: ['my-gig-applications', userId],
			}),
	});
	const applications = flat(query.data, (p) => p.applications);

	return (
		<section>
			<h2 className="font-display text-2xl font-bold">Your applications</h2>
			<div className="mt-4 space-y-3">
				{query.isPending ? (
					<Spinner label="Loading applications…" />
				) : query.isLoadingError ? (
					<ErrorNote error={query.error} />
				) : applications.length === 0 ? (
					<EmptyState
						title="No applications yet"
						hint="Open a gig and apply; it shows here."
					/>
				) : (
					applications.map((a) => (
						<div key={a.id} className="panel p-4">
							<div className="flex flex-wrap items-start justify-between gap-3">
								<div className="min-w-0">
									<a
										href={`/gigs/${a.gig_id}`}
										className="font-semibold hover:text-quest-200">
										{a.gig_title}
									</a>
									<div className="text-xs text-zinc-400">
										{formatProposal(a)}
									</div>
								</div>
								{a.status <= 1 && (
									<Button
										variant="ghost"
										disabled={withdraw.isPending}
										onClick={() => withdraw.mutate(a.id)}>
										Withdraw
									</Button>
								)}
							</div>
							<div className="mt-2">
								<ApplicationState application={a} />
							</div>
							{withdraw.variables === a.id && (
								<Failure error={withdraw.error} />
							)}
						</div>
					))
				)}
				<More query={query} />
			</div>
		</section>
	);
}

function MyGigs({ userId }: { userId: string }) {
	const query = useInfiniteQuery({
		queryKey: ['my-gigs', userId],
		queryFn: ({ pageParam }) => fetchMyGigs(pageParam),
		initialPageParam: undefined as string | undefined,
		getNextPageParam: (last) => last.next_cursor ?? undefined,
	});
	const [open, setOpen] = useState<string | null>(null);
	const gigs = flat(query.data, (p) => p.gigs);

	return (
		<section>
			<h2 className="font-display text-2xl font-bold">Your gigs</h2>
			<div className="mt-4 space-y-3">
				{query.isPending ? (
					<Spinner label="Loading gigs…" />
				) : query.isLoadingError ? (
					<ErrorNote error={query.error} />
				) : gigs.length === 0 ? (
					<EmptyState
						title="No gigs yet"
						hint="Post one to hear from takers."
					/>
				) : (
					gigs.map((gig) => (
						<div key={gig.id} className="panel p-4">
							<div className="flex flex-wrap items-center justify-between gap-3">
								<div className="min-w-0">
									<a
										href={`/gigs/${gig.id}`}
										className="font-semibold hover:text-quest-200">
										{gig.title}
									</a>
									<div className="text-xs text-zinc-400">
										{GIG_STATES[gig.status]}
									</div>
								</div>
								<button
									type="button"
									aria-expanded={open === gig.id}
									disabled={gig.applicant_count === 0}
									onClick={() => setOpen(open === gig.id ? null : gig.id)}
									className="rounded-lg border border-zinc-700 px-4 py-2 text-sm font-semibold transition hover:border-quest-500 hover:text-quest-200 disabled:cursor-not-allowed disabled:opacity-50">
									{gig.applicant_count === 1
										? '1 applicant'
										: `${gig.applicant_count} applicants`}
								</button>
							</div>
							{open === gig.id && <Applicants gig={gig} userId={userId} />}
						</div>
					))
				)}
				<More query={query} />
			</div>
		</section>
	);
}

function Applicants({ gig, userId }: { gig: Gig; userId: string }) {
	const query = useInfiniteQuery({
		queryKey: ['gig-applications', userId, gig.id],
		queryFn: ({ pageParam }) => fetchGigApplications(gig.id, pageParam),
		initialPageParam: undefined as string | undefined,
		getNextPageParam: (last) => last.next_cursor ?? undefined,
	});
	const queryClient = useQueryClient();
	const status = query.data?.pages[0]?.applications[0]?.gig_status;
	// Listing applicants reopens a gig whose contract was cancelled, after the gig itself was read.
	useEffect(() => {
		if (status !== undefined && status !== gig.status)
			void queryClient.invalidateQueries({ queryKey: ['my-gigs', userId] });
	}, [status, gig.status, queryClient, userId]);
	if (query.isPending) return <Spinner label="Loading applicants…" />;
	if (query.isLoadingError) return <ErrorNote error={query.error} />;
	return (
		<div className="mt-4 space-y-4 border-t border-zinc-800/70 pt-4">
			{flat(query.data, (p) => p.applications).map((a) => (
				<Applicant key={a.id} application={a} gig={gig} userId={userId} />
			))}
			<More query={query} />
		</div>
	);
}

export function Applicant({
	application: a,
	gig,
	userId,
}: {
	application: GigApplication;
	gig: Pick<Gig, 'id' | 'status'>;
	userId: string;
}) {
	const queryClient = useQueryClient();
	const [accepting, setAccepting] = useState(false);
	// A failed accept may still have filled the gig, so both are read again either way.
	const refresh = () =>
		Promise.all([
			queryClient.invalidateQueries({
				queryKey: ['gig-applications', userId, gig.id],
			}),
			queryClient.invalidateQueries({ queryKey: ['my-gigs', userId] }),
		]);
	const move = useMutation({
		mutationFn: (to: 'shortlist' | 'decline') => moveGigApplication(a.id, to),
		onSettled: refresh,
	});

	const undecided = a.status <= 1;
	const unproposed = a.status === 2 && !a.engagement?.contract_id;
	const canAccept = undecided && gig.status === 2 && a.currency === 'USD';
	const finish = useMutation({
		mutationFn: (e: { arbiter_id: string; agreed_rate: number }) =>
			acceptGigApplication(a.id, e),
		onSettled: refresh,
	});
	const { arbiter_id, agreed_rate } = a.engagement ?? {};

	return (
		<article>
			<div className="flex flex-wrap items-baseline justify-between gap-3">
				<div className="min-w-0">
					{a.applicant?.handle ? (
						<a
							href={`/talent/${a.applicant.handle}`}
							className="font-semibold hover:text-quest-200">
							@{a.applicant.handle}
						</a>
					) : (
						<span className="font-semibold">Former member</span>
					)}
					<div className="text-xs text-zinc-400">{a.applicant?.headline}</div>
				</div>
				<div className="font-semibold text-loot-400">{formatProposal(a)}</div>
			</div>
			<p className="mt-2 whitespace-pre-line break-words text-sm text-zinc-300">
				{a.cover_message}
			</p>
			{a.portfolio_items.length > 0 && (
				<p className="mt-2 text-xs text-zinc-400">
					Shows: {a.portfolio_items.map((p) => p.title).join(', ')}
				</p>
			)}
			<div className="mt-3 flex flex-wrap items-center gap-2">
				<ApplicationState application={a} />
				{a.status === 0 && (
					<Button
						variant="outline"
						disabled={move.isPending}
						onClick={() => move.mutate('shortlist')}>
						Shortlist
					</Button>
				)}
				{undecided && (
					<Button
						variant="ghost"
						disabled={move.isPending}
						onClick={() => move.mutate('decline')}>
						Decline
					</Button>
				)}
				{canAccept && !accepting && (
					<Button disabled={move.isPending} onClick={() => setAccepting(true)}>
						Accept
					</Button>
				)}
				{unproposed && arbiter_id && agreed_rate && (
					<Button
						disabled={finish.isPending}
						onClick={() => finish.mutate({ arbiter_id, agreed_rate })}>
						{finish.isPending
							? 'Proposing…'
							: `Propose the ${formatMoney(agreed_rate, a.currency)} contract`}
					</Button>
				)}
			</div>
			{undecided && gig.status === 2 && a.currency !== 'USD' && (
				<p className="mt-2 text-xs text-zinc-400">
					Only a gig priced in USD can become a contract.
				</p>
			)}
			<Failure error={move.error ?? finish.error} />
			{canAccept && accepting && (
				<AcceptForm
					application={a}
					onSettled={refresh}
					onCancel={() => setAccepting(false)}
				/>
			)}
		</article>
	);
}

function AcceptForm({
	application,
	onSettled,
	onCancel,
}: {
	application: GigApplication;
	onSettled: () => Promise<unknown>;
	onCancel: () => void;
}) {
	const [total, setTotal] = useState(() => namedTotal(application));
	const [arbiter, setArbiter] = useState('');
	const cents = toCents(total);
	const accept = useMutation({
		mutationFn: (agreed: number) =>
			acceptGigApplication(application.id, {
				arbiter_id: arbiter.trim(),
				agreed_rate: agreed,
			}),
		onSettled,
	});

	return (
		<form
			className="mt-4 max-w-md space-y-3"
			onSubmit={(e) => {
				e.preventDefault();
				if (cents !== null) accept.mutate(cents);
			}}>
			<label className="block">
				<span className={labelCls}>Total price ($)</span>
				<input
					className={fieldCls}
					inputMode="decimal"
					value={total}
					onChange={(e) => setTotal(e.target.value)}
				/>
			</label>
			<label className="block">
				<span className={labelCls}>Arbiter’s user id</span>
				<input
					className={fieldCls}
					autoComplete="off"
					spellCheck={false}
					placeholder="00000000-0000-0000-0000-000000000000"
					value={arbiter}
					onChange={(e) => setArbiter(e.target.value)}
				/>
			</label>
			<p className="text-xs text-zinc-400">
				This fills the gig and proposes a contract at $1 = 1,000,000 credits.
				Nothing is escrowed until the taker and the arbiter accept it too.
			</p>
			<div className="flex gap-2">
				<Button
					type="submit"
					disabled={accept.isPending || cents === null || !isUserId(arbiter)}>
					{accept.isPending ? 'Proposing…' : 'Accept and propose'}
				</Button>
				<Button variant="ghost" onClick={onCancel}>
					Cancel
				</Button>
			</div>
			<Failure error={accept.error} />
		</form>
	);
}
