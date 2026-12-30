// Portfolio media renderer — the portfolio-first, "show the work" core feature.
// Heavy embeds (YouTube / itch.io builds) are click-to-play so the profile stays
// fast and we don't hammer third parties on load (itch.io's own pattern).

import { useState } from 'react';
import type { Media, PortfolioItem } from '../api/types';
import { TagRow } from './ui';
import {
	EMBED_REFERRER_POLICY,
	ITCH_SANDBOX,
	YOUTUBE_SANDBOX,
	itchEmbedUrl,
	parseHttps,
	safeAssetUrl,
	youtubeEmbedUrl,
} from './portfolioUrl';

function ClickToPlay({
	media,
	src,
	poster,
	sandbox,
}: {
	media: Media;
	src: string;
	sandbox: string;
	poster: string | null;
}) {
	const [playing, setPlaying] = useState(false);
	if (playing) {
		return (
			<iframe
				src={src}
				title={media.caption}
				sandbox={sandbox}
				referrerPolicy={EMBED_REFERRER_POLICY}
				allow="autoplay; fullscreen; encrypted-media"
				allowFullScreen
				className="aspect-video w-full rounded-lg border border-zinc-800"
			/>
		);
	}
	return (
		<button
			type="button"
			onClick={() => setPlaying(true)}
			style={
				poster
					? { backgroundImage: `url(${JSON.stringify(poster)})` }
					: undefined
			}
			className="group relative flex aspect-video w-full items-center justify-center overflow-hidden rounded-lg border border-zinc-800 bg-zinc-900 bg-cover bg-center">
			<span className="absolute inset-0 bg-black/40 transition group-hover:bg-black/25" />
			<span className="relative flex flex-col items-center gap-2">
				<span className="flex h-14 w-14 items-center justify-center rounded-full bg-quest-500/90 text-2xl text-white shadow-lg shadow-quest-900/50">
					▶
				</span>
				<span className="rounded bg-black/60 px-2 py-0.5 text-xs font-medium text-zinc-100">
					Click to play
				</span>
			</span>
		</button>
	);
}

export function MediaView({ media }: { media: Media }) {
	const url = safeAssetUrl(media.url);
	const poster = safeAssetUrl(media.poster_url);
	switch (media.kind) {
		case 'image':
			if (!url) return null;
			return (
				<img
					src={url}
					alt={media.caption}
					loading="lazy"
					referrerPolicy="no-referrer"
					className="aspect-video w-full rounded-lg border border-zinc-800 bg-zinc-900 object-cover"
				/>
			);
		case 'video':
			if (!url) return null;
			return (
				<video
					controls
					poster={poster ?? undefined}
					src={url}
					className="aspect-video w-full rounded-lg border border-zinc-800 bg-black"
				/>
			);
		case 'audio':
			if (!url) return null;
			return (
				<div className="rounded-lg border border-zinc-800 bg-zinc-900/60 p-4">
					<audio controls src={url} className="w-full" />
				</div>
			);
		case 'youtube': {
			const src = youtubeEmbedUrl(media.url);
			if (!src) return null;
			return (
				<ClickToPlay
					media={media}
					src={src}
					poster={poster}
					sandbox={YOUTUBE_SANDBOX}
				/>
			);
		}
		case 'itch': {
			const src = itchEmbedUrl(media.url);
			if (src) {
				return (
					<ClickToPlay
						media={media}
						src={src}
						poster={poster}
						sandbox={ITCH_SANDBOX}
					/>
				);
			}
			const link = parseHttps(media.url);
			if (!link) return null;
			return (
				<a
					href={link.href}
					target="_blank"
					rel="noopener noreferrer nofollow"
					className="block rounded-lg border border-zinc-800 bg-zinc-900/60 p-4 text-sm text-quest-400 underline">
					{media.caption || link.hostname}
				</a>
			);
		}
		default:
			return null;
	}
}

export function PortfolioCard({ item }: { item: PortfolioItem }) {
	return (
		<div className="panel overflow-hidden">
			{item.media[0] ? <MediaView media={item.media[0]} /> : null}
			<div className="space-y-2 p-4">
				<h4 className="font-display font-semibold text-zinc-100">
					{item.title}
				</h4>
				<p className="text-sm text-zinc-400">{item.description}</p>
				{item.media[0]?.caption ? (
					<p className="text-xs text-zinc-500">{item.media[0].caption}</p>
				) : null}
				<TagRow items={item.tags} />
			</div>
		</div>
	);
}
