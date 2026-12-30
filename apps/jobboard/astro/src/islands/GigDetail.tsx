import { Fragment, type ReactNode } from 'react';
import { useQuery } from '@tanstack/react-query';
import { jobPosting, breadcrumbList, type SchemaNode } from '@kbve/core';
import { fetchGig, isMissing } from '@web/api/client';
import type { Gig } from '@web/api/types';
import { Avatar, EmptyState, ErrorNote, TagRow } from '@web/components/ui';
import { formatBudget, formatCredits, LOCATION_LABELS, relativeTime } from '@web/lib/format';
import { Seo, abs, ogImage } from '@web/lib/seo';
import { Apply } from './Apply';
import { withQuery } from './query';
import { Bar } from './Bar';
import { usePathParam } from './urlSearch';
import { vtName } from './vt';

const plainText = (md: string, max = 160): string =>
	md
		.replace(/[#*_`>[\]()!]/g, '')
		.replace(/\s+/g, ' ')
		.trim()
		.slice(0, max);

function gigHead(gig: Gig) {
	const path = `/gigs/${gig.slug ?? gig.id}`;
	const desc = plainText(gig.description);
	return {
		title: `${gig.title} · KBVE Jobs`,
		description: desc,
		path,
		image: ogImage('gig', gig.slug ?? gig.id),
		type: 'article' as const,
		jsonLd: [
			...(gig.status === 2
				? [
						jobPosting({
							title: gig.title,
							description: desc,
							url: abs(path),
							datePosted: gig.created_at,
							validThrough: gig.deadline ?? undefined,
							salaryMin: gig.budget_min || undefined,
							salaryMax: gig.budget_max || undefined,
							currency: gig.currency,
							remote: gig.location_pref === 0,
							location: LOCATION_LABELS[gig.location_pref],
						}),
					]
				: []),
			breadcrumbList([
				['Gigs', abs('/gigs')],
				[gig.title, abs(path)],
			]),
		] as SchemaNode[],
	};
}

/** A held gig exists only for its poster and staff, so a missing one is asked for again as them. */
async function readGig(id: string): Promise<Gig> {
	try {
		return await fetchGig(id);
	} catch (error) {
		if (!isMissing(error)) throw error;
		const { signedIn } = await import('./boot');
		if (!(await signedIn())) throw error;
		return fetchGig(id);
	}
}

/** A gig: read from the url by the shell. */
export const GigDetail = withQuery(function GigDetail() {
	const id = usePathParam();
	const { data: gig, error } = useQuery({
		queryKey: ['gig', id],
		queryFn: () => readGig(id!),
		enabled: !!id,
	});

	if (error && isMissing(error))
		return (
			<div className="mx-auto max-w-5xl">
				<EmptyState
					title="This gig isn’t here"
					hint="The link may be wrong, or the gig was taken down."
				/>
				<div className="text-center">
					<a href="/gigs" className="text-sm text-quest-300 hover:text-quest-200">
						Browse open gigs
					</a>
				</div>
			</div>
		);
	if (!gig && error) return <ErrorNote error={error} />;
	if (!gig) return <GigSkeleton />;

	const tags = [...gig.disciplines, ...gig.tools, ...gig.skills];
	const credits = formatCredits(gig);
	const deadline = gig.deadline
		? new Intl.DateTimeFormat('en-US', { dateStyle: 'medium' }).format(
				Date.parse(gig.deadline),
			)
		: 'Flexible';

	return (
		<div className="mx-auto max-w-5xl">
			<HeadOf gig={gig} />
			<a href="/gigs" className="text-sm text-zinc-400 hover:text-quest-300">
				← All gigs
			</a>

			<div className="mt-4 grid gap-8 lg:grid-cols-[1fr_18rem]">
				<article>
					<h1
						className="font-display text-3xl font-bold leading-tight"
						style={vtName('gig', gig.id)}>
						{gig.title}
					</h1>
					<p className="mt-2 text-lg text-zinc-300">{gig.summary}</p>

					{gig.poster && (
						<div className="mt-4 flex items-center gap-3">
							<Avatar
								src={gig.poster.avatar_url}
								alt={gig.poster.org_name || gig.poster.display_name}
								size={36}
							/>
							<div className="text-sm">
								<div className="font-medium text-zinc-200">
									{gig.poster.org_name || gig.poster.display_name}
								</div>
								<div className="text-zinc-500">
									Posted by {gig.poster.display_name} ·{' '}
									{relativeTime(gig.published_at)}
								</div>
							</div>
						</div>
					)}

					<div className="mt-6">
						<TagRow items={tags} />
					</div>

					<div className="prose-invert mt-8 space-y-4 leading-relaxed text-zinc-300">
						<Markdown text={gig.description} />
					</div>
				</article>

				<aside className="lg:sticky lg:top-6 lg:self-start">
					<div className="panel space-y-4 p-5">
						<div>
							<div className="text-xs uppercase tracking-wide text-zinc-500">
								Budget
							</div>
							<div className="font-display text-2xl font-bold text-loot-400">
								{formatBudget(gig)}
							</div>
							{credits && (
								<div className="mt-1 text-xs text-zinc-400">
									Contracts for {credits.replace(/^Up/, 'up')}
								</div>
							)}
						</div>
						<Meta label="Location" value={LOCATION_LABELS[gig.location_pref]} />
						<Meta label="Deadline" value={deadline} />
						<Meta label="Applicants" value={String(gig.applicant_count)} />

						<Apply gig={gig} />
					</div>
				</aside>
			</div>
		</div>
	);
});

function HeadOf({ gig }: { gig: Gig }) {
	const { jsonLd, ...seo } = gigHead(gig);
	return <Seo seo={seo} jsonLd={jsonLd} />;
}

function GigSkeleton() {
	return (
		<div className="mx-auto max-w-5xl" aria-busy="true">
			<Bar className="h-4 w-20" />
			<div className="mt-4 grid gap-8 lg:grid-cols-[1fr_18rem]">
				<div className="space-y-4">
					<Bar className="h-9 w-3/4" />
					<Bar className="h-6 w-full" />
					<Bar className="h-9 w-64" />
					<Bar className="h-6 w-1/2" />
					<Bar className="h-40 w-full" />
				</div>
				<Bar className="h-72 w-full" />
			</div>
		</div>
	);
}

function Meta({ label, value }: { label: string; value: string }) {
	return (
		<div className="flex items-center justify-between border-t border-zinc-800/70 pt-3 text-sm">
			<span className="text-zinc-500">{label}</span>
			<span className="font-medium text-zinc-200">{value}</span>
		</div>
	);
}

// Minimal, safe inline markdown: paragraphs split on blank lines; **bold** and
// *italic* spans. No HTML injection — we build React nodes, never dangerouslySet.
function Markdown({ text }: { text: string }) {
	const paragraphs = text.trim().split(/\n{2,}/);
	return (
		<>
			{paragraphs.map((p, i) => (
				<p key={i}>{inline(p)}</p>
			))}
		</>
	);
}

function inline(text: string): ReactNode[] {
	const tokens = text.split(/(\*\*[^*]+\*\*|\*[^*]+\*)/g);
	return tokens.map((tok, i) => {
		if (tok.startsWith('**') && tok.endsWith('**')) {
			return (
				<strong key={i} className="font-semibold text-zinc-100">
					{tok.slice(2, -2)}
				</strong>
			);
		}
		if (tok.startsWith('*') && tok.endsWith('*')) {
			return <em key={i}>{tok.slice(1, -1)}</em>;
		}
		return <Fragment key={i}>{tok}</Fragment>;
	});
}
