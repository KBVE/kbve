import { useState } from 'react';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useForm } from 'react-hook-form';
import { zodResolver } from '@hookform/resolvers/zod';
import { z } from 'zod';
import {
	applyToGig,
	fetchMyGigApplications,
	fetchMyPortfolio,
} from '@web/api/client';
import { ApplicationState } from '@web/components/ApplicationState';
import type { ApplyInput, Gig } from '@web/api/types';
import { Button, ListPending } from '@web/components/ui';
import { fieldCls, errBorder, FieldMessage } from '@web/components/form';
import { useAuth } from '@web/lib/auth';
import { bootSession } from './boot';
import { NotOpen, SignedOut } from './Apply';

bootSession();

const applyGigSchema = z.object({
	cover: z
		.string()
		.trim()
		.min(1, { message: 'Add a short cover message' })
		.max(2000, { message: 'Max 2000 characters' }),
	portfolio: z.array(z.string()).max(20, { message: 'At most 20 pieces' }),
	rate: z.string().refine((v) => v === '' || Number(v) >= 0, {
		message: 'Must be 0 or more',
	}),
});

type ApplyGigValues = z.infer<typeof applyGigSchema>;

export function ApplyLive({ gig }: { gig: Gig }) {
	const { user, loading, error } = useAuth();
	const queryClient = useQueryClient();
	const [open, setOpen] = useState(false);

	const {
		register,
		handleSubmit,
		formState: { errors },
	} = useForm<ApplyGigValues>({
		resolver: zodResolver(applyGigSchema),
		mode: 'onBlur',
		defaultValues: { cover: '', rate: '', portfolio: [] },
	});

	const mineKey = ['my-gig-applications', user?.id, gig.id];
	const mine = useQuery({
		queryKey: mineKey,
		queryFn: () => fetchMyGigApplications({ gig_id: gig.id }),
		enabled: !!user?.can_take,
	});
	const portfolio = useQuery({
		queryKey: ['my-portfolio', user?.id],
		queryFn: fetchMyPortfolio,
		enabled: !!user?.can_take && open,
	});

	const mutation = useMutation({
		mutationFn: (input: ApplyInput) => applyToGig(gig.id, input),
		onSuccess: (application) => {
			queryClient.setQueryData(mineKey, {
				applications: [application],
				next_cursor: null,
			});
			queryClient.invalidateQueries({
				queryKey: ['my-gig-applications', user?.id, 'all'],
			});
			queryClient.invalidateQueries({ queryKey: ['gig', gig.id] });
			queryClient.invalidateQueries({ queryKey: ['gigs'] });
		},
	});

	const onSubmit = (v: ApplyGigValues) =>
		mutation.mutate({
			cover_message: v.cover.trim(),
			proposed_rate: Math.round(Number(v.rate || 0) * 100),
			proposed_rate_type: gig.budget_type,
			portfolio_item_ids: v.portfolio,
		});

	if (!user) return gig.status === 2 ? <SignedOut /> : <NotOpen />;

	if (gig.poster && gig.poster.handle === user.handle) {
		return (
			<a
				href="/dashboard#jobs"
				className="block w-full rounded-lg border border-zinc-700 px-4 py-2 text-center text-sm font-semibold text-zinc-100 transition hover:border-quest-500 hover:text-quest-200">
				Review applicants
			</a>
		);
	}

	if (loading) {
		return (
			<Button className="w-full" disabled>
				Checking your account…
			</Button>
		);
	}

	if (error || mine.isLoadingError) {
		return (
			<p role="alert" className="text-center text-xs text-red-400">
				Your account could not be checked. Reload to try again.
			</p>
		);
	}

	if (!user.can_take) {
		return (
			<p className="rounded-lg border border-zinc-800 px-3 py-2 text-center text-xs text-zinc-400">
				Your account isn’t approved as a taker yet.
			</p>
		);
	}

	const application = mine.data?.applications[0];
	if (application) {
		return (
			<div className="space-y-2 rounded-lg border border-zinc-800 px-3 py-3 text-sm">
				<ApplicationState application={application} />
				<a
					href="/dashboard#jobs"
					className="block text-xs text-quest-300 hover:text-quest-200">
					All your applications
				</a>
			</div>
		);
	}

	if (gig.status !== 2) {
		return <NotOpen />;
	}

	if (!open) {
		return (
			<>
				<Button
					className="w-full"
					disabled={mine.isPending}
					onClick={() => setOpen(true)}>
					Apply to this gig
				</Button>
				<p className="text-center text-xs text-zinc-500">
					Paid by milestone from a KBVE contract
				</p>
			</>
		);
	}

	return (
		<form className="space-y-3" onSubmit={handleSubmit(onSubmit)} noValidate>
			<div>
				<textarea
					className={`${fieldCls} min-h-24 ${errBorder(errors.cover)}`}
					placeholder="Why you're a fit — link the relevant work."
					{...register('cover')}
				/>
				<FieldMessage error={errors.cover} />
			</div>
			<div>
				<input
					type="number"
					min={0}
					className={`${fieldCls} ${errBorder(errors.rate)}`}
					placeholder="Proposed rate ($)"
					{...register('rate')}
				/>
				<FieldMessage error={errors.rate} />
			</div>
			<ListPending query={portfolio} what="work you can show" />
			{portfolio.data && portfolio.data.portfolio.length > 0 && (
				<fieldset className="space-y-1.5">
					<legend className="text-xs text-zinc-400">
						Work to show with it
					</legend>
					{portfolio.data.portfolio.map((item) => (
						<label
							key={item.id}
							className="flex items-center gap-2 text-sm text-zinc-300">
							<input
								type="checkbox"
								value={item.id}
								className="accent-quest-500"
								{...register('portfolio')}
							/>
							{item.title}
						</label>
					))}
					<FieldMessage error={errors.portfolio} />
				</fieldset>
			)}
			{mutation.isError && (
				<p role="alert" className="text-sm text-red-400">
					{mutation.error.message}
				</p>
			)}
			<Button
				type="submit"
				className="w-full"
				disabled={mutation.isPending || !portfolio.data}>
				{mutation.isPending ? 'Sending…' : 'Send application'}
			</Button>
		</form>
	);
}
