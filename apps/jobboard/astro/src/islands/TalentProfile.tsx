import { useQuery } from '@tanstack/react-query';
import { fetchTalentByHandle, isMissing } from '@web/api/client';
import type { TalentProfile as Profile } from '@web/api/types';
import { PortfolioCard } from '@web/components/PortfolioMedia';
import {
	Avatar,
	BadgePill,
	EmptyState,
	ErrorNote,
	RankPill,
	Stars,
	TagRow,
} from '@web/components/ui';
import { person, breadcrumbList, type SchemaNode } from '@kbve/core';
import {
	AVAILABILITY_LABELS,
	AVAILABILITY_TONE,
	formatRate,
	rankProgress,
} from '@web/lib/format';
import { RANKS } from '@web/lib/ranks';
import { Seo, abs, ogImage } from '@web/lib/seo';
import { Bar } from './Bar';
import { withQuery } from './query';
import { usePathParam } from './urlSearch';
import { vtName } from './vt';

function talentHead(t: Profile) {
	const path = `/talent/${t.handle}`;
	return {
		title: `${[t.display_name, t.headline].filter(Boolean).join(' — ')} · KBVE Jobs`,
		description: t.headline || `${t.display_name} on KBVE Jobs.`,
		path,
		image: ogImage('talent', t.handle),
		type: 'profile' as const,
		jsonLd: [
			person({
				id: abs(path) + '#person',
				name: t.display_name,
				url: abs(path),
				image: t.avatar_url || undefined,
				jobTitle: t.headline || undefined,
			}),
			breadcrumbList([
				['Talent', abs('/talent')],
				[t.display_name, abs(path)],
			]),
		] as SchemaNode[],
	};
}

function HeadOf({ t }: { t: Profile }) {
	const { jsonLd, ...seo } = talentHead(t);
	return <Seo seo={seo} jsonLd={jsonLd} />;
}

function TalentProfileSkeleton() {
	return (
		<div className="mx-auto max-w-5xl" aria-busy="true">
			<Bar className="h-4 w-24" />

			<header className="panel mt-4 flex flex-col gap-5 p-6 sm:flex-row sm:items-start">
				<Bar className="h-24 w-24 shrink-0 rounded-full" />
				<div className="flex-1 space-y-3">
					<Bar className="h-7 w-56" />
					<Bar className="h-4 w-72 max-w-full" />
					<Bar className="h-4 w-64 max-w-full" />
					<Bar className="h-4 w-40" />
				</div>
			</header>

			<section className="mt-5 grid gap-5 lg:grid-cols-[1fr_18rem]">
				<div className="space-y-5">
					<div className="panel space-y-3 p-5">
						<Bar className="h-5 w-20" />
						<Bar className="h-6 w-full" />
						<Bar className="h-6 w-5/6" />
						<Bar className="h-6 w-2/3" />
					</div>
					<div className="space-y-3">
						<Bar className="h-6 w-28" />
						<div className="grid gap-5 sm:grid-cols-2">
							<Bar className="h-40 w-full" />
							<Bar className="h-40 w-full" />
						</div>
					</div>
				</div>
				<aside className="space-y-5">
					<div className="panel space-y-3 p-5">
						<Bar className="h-4 w-24" />
						<Bar className="h-8 w-20" />
						<Bar className="h-2 w-full" />
						<Bar className="h-3 w-40" />
					</div>
				</aside>
			</section>
		</div>
	);
}

/** A profile: read from the url by the shell. */
export const TalentProfile = withQuery(function TalentProfile() {
	const handle = usePathParam();
	const { data: t, error } = useQuery({
		queryKey: ['talent', handle],
		queryFn: () => fetchTalentByHandle(handle!),
		enabled: !!handle,
	});

	if (error && isMissing(error))
		return (
			<div className="mx-auto max-w-5xl">
				<EmptyState
					title="No such profile"
					hint="The link may be wrong, or this person is not listed."
				/>
				<div className="text-center">
					<a
						href="/talent"
						className="text-sm text-quest-300 hover:text-quest-200">
						Browse talent
					</a>
				</div>
			</div>
		);
	if (!t && error) return <ErrorNote error={error} />;
	if (!t) return <TalentProfileSkeleton />;

	const progress = rankProgress(t.reputation, t.rank);
	const tagged = t.disciplines.length + t.tools.length + t.skills.length > 0;

	return (
		<div className="mx-auto max-w-5xl">
			<HeadOf t={t} />
			<a href="/talent" className="text-sm text-zinc-400 hover:text-quest-300">
				← All talent
			</a>

			<header className="panel mt-4 flex flex-col gap-5 p-6 sm:flex-row sm:items-start">
				<span className="shrink-0" style={vtName('talent-avatar', t.handle)}>
					<Avatar src={t.avatar_url} alt={t.display_name} size={96} />
				</span>
				<div className="flex-1">
					<div className="flex flex-wrap items-center gap-3">
						<h1
							className="font-display text-2xl font-bold"
							style={vtName('talent-name', t.handle)}>
							{t.display_name}
						</h1>
						<RankPill tier={t.rank} label={RANKS[t.rank].label} />
					</div>
					<p className="mt-1 text-zinc-300">{t.headline}</p>
					<div className="mt-2 flex flex-wrap items-center gap-x-4 gap-y-1 text-sm text-zinc-400">
						{t.location && <span>{t.location} ·</span>}
						{t.years_experience > 0 && (
							<span>{t.years_experience} yrs exp ·</span>
						)}
						<span className={AVAILABILITY_TONE[t.availability]}>
							{AVAILABILITY_LABELS[t.availability]}
						</span>
						<span className="text-loot-400">· {formatRate(t)}</span>
					</div>
					<div className="mt-3">
						<Stars value={t.rating_avg} count={t.rating_count} />
					</div>
				</div>
			</header>

			<section className="mt-5 grid gap-5 lg:grid-cols-[1fr_18rem]">
				<div className="space-y-5">
					{t.bio && (
						<div className="panel p-5">
							<h2 className="mb-3 font-display text-lg font-semibold">About</h2>
							<p className="whitespace-pre-line break-words text-zinc-300">
								{t.bio}
							</p>
						</div>
					)}
					<div className="panel p-5">
						<h2 className="mb-3 font-display text-lg font-semibold">Skills</h2>
						{tagged ? (
							<div className="space-y-3">
								<TagRow items={t.disciplines} />
								<TagRow items={t.tools} />
								<TagRow items={t.skills} />
							</div>
						) : (
							<p className="text-sm text-zinc-400">No skills listed yet.</p>
						)}
					</div>

					<div>
						<h2 className="mb-3 font-display text-xl font-semibold">
							Portfolio
						</h2>
						{t.portfolio.length > 0 ? (
							<div className="grid gap-5 sm:grid-cols-2">
								{t.portfolio.map((item) => (
									<PortfolioCard key={item.id} item={item} />
								))}
							</div>
						) : (
							<p className="text-sm text-zinc-400">No work shown yet.</p>
						)}
					</div>
				</div>

				<aside className="space-y-5 lg:sticky lg:top-6 lg:self-start">
					{/* Reputation ladder — progression earned from real signals. */}
					<div className="panel p-5">
						<h3 className="text-xs font-semibold uppercase tracking-wide text-zinc-500">
							Reputation
						</h3>
						<div className="mt-2 flex items-baseline gap-2">
							<span className="font-display text-2xl font-bold text-quest-300">
								{t.reputation.toLocaleString()}
							</span>
							<span className="text-xs text-zinc-500">XP</span>
						</div>
						<div className="mt-3 h-2 overflow-hidden rounded-full bg-zinc-800">
							<div
								className="h-full rounded-full bg-linear-to-r from-quest-600 to-quest-400"
								style={{
									width: `${Math.round(progress.pct * 100)}%`,
								}}
							/>
						</div>
						<p className="mt-2 text-xs text-zinc-400">
							{progress.next
								? `${progress.toNext.toLocaleString()} XP to ${progress.nextLabel}`
								: 'Max rank — Legend'}
						</p>
					</div>

					{t.badges.length > 0 && (
						<div className="panel p-5">
							<h3 className="mb-3 text-xs font-semibold uppercase tracking-wide text-zinc-500">
								Badges
							</h3>
							<div className="flex flex-wrap gap-2">
								{t.badges.map((b) => (
									<BadgePill key={b.id} badge={b} />
								))}
							</div>
						</div>
					)}
				</aside>
			</section>
		</div>
	);
});
