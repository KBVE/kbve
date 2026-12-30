import type { ReactNode } from 'react';
import { ExternalLink, Star } from 'lucide-react';
import { buildInviteUrl } from '@/lib/servers';
import type { ListingDetail } from '@/lib/servers';
import { renderMarkdown } from '@/lib/markdown';
import { ago, describe, number } from './listingModel';
import { Stars } from './Stars';

// The listing as markup and nothing else. discordsh-web writes this same
// markup (server/src/page.rs) into the page before any script runs; this copy
// is for when it could not, and the two must stay alike, class for class.
// Everything interactive is an empty [data-slot] the islands fill.

function Fact({
	id,
	label,
	children,
}: {
	id: string;
	label: string;
	children: ReactNode;
}) {
	return (
		<div className="dsl-fact" data-stat={id}>
			<dt>{label}</dt>
			<dd>{children}</dd>
		</div>
	);
}

function Slot({ name }: { name: string }) {
	return <div data-slot={name} />;
}

export function ListingView({ l, now }: { l: ListingDetail; now: number }) {
	const v = describe(l);
	const lead = v.categories[0];

	return (
		<article className="dsl-page" data-listing={l.listing_id}>
			<nav className="dsl-crumbs" aria-label="Breadcrumb">
				<a href={v.directory}>{v.isBot ? 'Bots' : 'Servers'}</a>
				{lead && (
					<>
						<span aria-hidden="true">/</span>
						<a href={v.categoryLink(lead.id)}>{lead.label}</a>
					</>
				)}
			</nav>

			<header className="dsl-hero">
				<div
					className="dsl-banner"
					style={
						v.banner
							? undefined
							: {
									background: `linear-gradient(120deg, hsl(${v.hue} 50% 30%), hsl(${v.hue + 40} 55% 20%))`,
								}
					}>
					{v.banner && <img src={v.banner} alt="" />}
				</div>
				<div className="dsl-hero-body">
					<span className="dsl-icon">
						{v.icon ? (
							<img src={v.icon} alt="" width={96} height={96} />
						) : (
							l.name.trim().charAt(0).toUpperCase()
						)}
					</span>
					<div className="dsl-title">
						<h1>{l.name}</h1>
						{(l.verified || l.featured || v.language) && (
							<div className="dsl-pills">
								<span data-slot="verified" />
								{l.featured && (
									<span className="dsl-pill dsl-pill-star">
										<Star size={12} fill="currentColor" />{' '}
										Featured
									</span>
								)}
								{v.language && (
									<span className="dsl-pill">
										{v.language.label}
									</span>
								)}
							</div>
						)}
						<p className="dsl-summary">{l.summary}</p>
					</div>
					<div className="dsl-primary">
						{v.join ? (
							<a
								className="dsl-btn dsl-btn-primary dsl-btn-lg"
								href={v.join}
								target="_blank"
								rel="noopener noreferrer"
								data-join="">
								<ExternalLink size={17} />{' '}
								{v.isBot ? 'Invite' : 'Join'}
							</a>
						) : (
							<span className="dsl-quiet dsl-dead">
								The invite has stopped working.
							</span>
						)}
						{v.live && <Slot name="vote" />}
					</div>
				</div>
			</header>

			<Slot name="tools" />
			<Slot name="status" />

			<div className="dsl-body">
				<div className="dsl-col">
					<section className="dsl-about">
						<h2>About</h2>
						<div className="dsl-text dsl-prose">
							{renderMarkdown(l.description || l.summary)}
						</div>
						<Slot name="about-hint" />
					</section>
					<Slot name="reviews" />
				</div>

				<aside className="dsl-side">
					<section
						className="dsl-card"
						aria-labelledby="dsl-glance-title">
						<h2 id="dsl-glance-title">At a glance</h2>
						<dl className="dsl-facts">
							{v.isBot ? (
								<Fact id="servers" label="Servers">
									{number.format(l.server_count ?? 0)}
								</Fact>
							) : (
								<>
									{(l.member_count ?? 0) > 0 && (
										<Fact id="members" label="Members">
											{number.format(l.member_count ?? 0)}
										</Fact>
									)}
									{(l.presence_count ?? 0) > 0 && (
										<Fact id="online" label="Online">
											<span
												className="dsl-dot"
												aria-hidden="true"
											/>
											{number.format(
												l.presence_count ?? 0,
											)}
										</Fact>
									)}
								</>
							)}
							<Fact id="month" label="Votes this month">
								{number.format(l.month_votes)}
							</Fact>
							<Fact id="votes" label="All-time votes">
								{number.format(l.vote_count)}
							</Fact>
							<Fact id="rating" label="Rating">
								{l.rating_count > 0 && l.rating_avg != null ? (
									<span className="dsl-fact-rating">
										<Stars value={l.rating_avg} size="sm" />
										<span>
											{l.rating_avg.toFixed(1)} from{' '}
											{l.rating_count} review
											{l.rating_count === 1 ? '' : 's'}
										</span>
									</span>
								) : (
									<span className="dsl-quiet">
										No ratings yet
									</span>
								)}
							</Fact>
							<Fact id="listed" label="Listed">
								{v.listed}
							</Fact>
							{l.bumped_at && (
								<Fact id="bumped" label="Last bumped">
									{ago(l.bumped_at, now)}
								</Fact>
							)}
							{v.language && (
								<Fact id="language" label="Language">
									{v.language.label}
								</Fact>
							)}
						</dl>
					</section>

					{v.categories.length > 0 && (
						<section>
							<h2>Categories</h2>
							<div className="dsl-chips">
								{v.categories.map((c) => (
									<a
										key={c.id}
										className="dsl-chip"
										href={v.categoryLink(c.id)}>
										{c.label}
									</a>
								))}
							</div>
						</section>
					)}
					{l.tags.length > 0 && (
						<section>
							<h2>Tags</h2>
							<div className="dsl-chips">
								{l.tags.map((t) => (
									<a
										key={t}
										className="dsl-chip"
										href={`${v.directory}?tag=${encodeURIComponent(t)}#directory`}>
										#{t}
									</a>
								))}
							</div>
						</section>
					)}
					{v.isBot &&
						(v.website ||
							v.source ||
							l.support_invite ||
							l.prefix) && (
							<section>
								<h2>Links</h2>
								<ul className="dsl-links">
									{l.prefix && (
										<li>
											Prefix <code>{l.prefix}</code>
										</li>
									)}
									{v.website && (
										<li>
											<a
												href={v.website}
												target="_blank"
												rel="noopener nofollow ugc">
												Website
											</a>
										</li>
									)}
									{v.source && (
										<li>
											<a
												href={v.source}
												target="_blank"
												rel="noopener nofollow ugc">
												Source code
											</a>
										</li>
									)}
									{l.support_invite && (
										<li>
											<a
												href={buildInviteUrl(
													l.support_invite,
												)}
												target="_blank"
												rel="noopener nofollow ugc">
												Support server
											</a>
										</li>
									)}
								</ul>
							</section>
						)}
					<Slot name="badge" />
					<Slot name="report" />
				</aside>
			</div>

			<Slot name="related" />
		</article>
	);
}

export function Gone({
	title,
	body,
	retry,
}: {
	title: string;
	body: string;
	retry?: () => void;
}) {
	return (
		<div className="dsl-panel dsl-gone">
			<h1>{title}</h1>
			<p>{body}</p>
			<div className="dsl-row">
				<a className="dsl-btn dsl-btn-primary" href="/#directory">
					Back to the directory
				</a>
				{retry && (
					<button
						type="button"
						className="dsl-btn"
						data-retry=""
						onClick={retry}>
						Try again
					</button>
				)}
			</div>
		</div>
	);
}
