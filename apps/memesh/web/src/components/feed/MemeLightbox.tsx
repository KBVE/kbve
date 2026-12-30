import { useEffect, useCallback, useState, useMemo, useRef } from 'react';
import { useSpring, animated, config } from '@react-spring/web';
import { X, ChevronLeft, ChevronRight, ExternalLink, Link2, User } from 'lucide-react';
import ReactionBar from './ReactionBar';
import type { FeedMeme } from '../../lib/memeService';
import {
	resolveMediaKind,
	parseYouTubeUrl,
	youTubeEmbedUrl,
	type MediaKind,
} from '../../lib/media';

interface MemeLightboxProps {
	meme: FeedMeme;
	userReaction: number | null;
	isSaved: boolean;
	onReact: (memeId: string, reaction: number) => void;
	onSave: (memeId: string) => void;
	onUnsave: (memeId: string) => void;
	onComment: (memeId: string) => void;
	onShare: (memeId: string) => void;
	onReport: (memeId: string) => void;
	onClose: () => void;
	onPrev: (() => void) | null;
	onNext: (() => void) | null;
}

// One shape for every control in the chrome. They were five different sizes of
// translucent circle scattered over the image, which reads as debug overlay
// rather than as a viewer.
const CHROME =
	'inline-flex h-10 w-10 items-center justify-center rounded-full text-white/80 ' +
	'transition-colors hover:bg-white/15 hover:text-white ' +
	'focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--sl-color-text-accent,#22d3ee)] ' +
	'focus-visible:ring-offset-2 focus-visible:ring-offset-black';

const FOCUSABLE =
	'a[href], button:not([disabled]), iframe, video[controls], [tabindex]:not([tabindex="-1"])';

export default function MemeLightbox({
	meme,
	userReaction,
	isSaved,
	onReact,
	onSave,
	onUnsave,
	onComment,
	onShare,
	onReport,
	onClose,
	onPrev,
	onNext,
}: MemeLightboxProps) {
	const mediaKind = useMemo(
		() => resolveMediaKind(meme.asset_url, meme.format),
		[meme.asset_url, meme.format],
	);
	const [closing, setClosing] = useState(false);
	const panelRef = useRef<HTMLDivElement>(null);
	const titleId = `lightbox-title-${meme.id}`;

	const still = useMemo(
		() =>
			typeof window !== 'undefined' &&
			window.matchMedia('(prefers-reduced-motion: reduce)').matches,
		[],
	);

	const backdropSpring = useSpring({
		opacity: closing ? 0 : 1,
		immediate: still,
		config: { duration: 200 },
	});

	const contentSpring = useSpring({
		opacity: closing ? 0 : 1,
		scale: closing ? 0.97 : 1,
		immediate: still,
		config: config.stiff,
	});

	const memeSpring = useSpring({
		opacity: 1,
		from: { opacity: 0.6 },
		reset: true,
		immediate: still,
		config: { tension: 300, friction: 28 },
		key: meme.id,
	});

	const handleClose = useCallback(() => {
		setClosing(true);
		setTimeout(onClose, still ? 0 : 180);
	}, [onClose, still]);

	const handleKeyDown = useCallback(
		(e: KeyboardEvent) => {
			if (e.key === 'Escape') {
				handleClose();
				return;
			}
			if (e.key === 'ArrowLeft' && onPrev) onPrev();
			else if (e.key === 'ArrowRight' && onNext) onNext();
			else if (e.key === 'Tab') {
				// Without this, Tab walks out of the dialog and into the feed
				// underneath it, which is still there and still focusable.
				const panel = panelRef.current;
				if (!panel) return;
				const stops = Array.from(
					panel.querySelectorAll<HTMLElement>(FOCUSABLE),
				).filter((el) => el.offsetParent !== null);
				if (stops.length === 0) return;
				const first = stops[0];
				const last = stops[stops.length - 1];
				if (e.shiftKey && document.activeElement === first) {
					e.preventDefault();
					last.focus();
				} else if (!e.shiftKey && document.activeElement === last) {
					e.preventDefault();
					first.focus();
				}
			}
		},
		[handleClose, onPrev, onNext],
	);

	useEffect(() => {
		const opener = document.activeElement as HTMLElement | null;
		document.body.style.overflow = 'hidden';
		window.addEventListener('keydown', handleKeyDown);
		panelRef.current?.focus();
		return () => {
			document.body.style.overflow = '';
			window.removeEventListener('keydown', handleKeyDown);
			// Back to whatever card was clicked, so a keyboard reader is not
			// dropped at the top of the document on every close.
			opener?.focus?.();
		};
	}, [handleKeyDown]);

	return (
		<animated.div
			className="fixed inset-0 z-50"
			style={{ opacity: backdropSpring.opacity }}>
			<div
				className="absolute inset-0 bg-black/85 backdrop-blur-md"
				onClick={handleClose}
			/>

			<animated.div
				ref={panelRef}
				tabIndex={-1}
				role="dialog"
				aria-modal="true"
				aria-labelledby={titleId}
				className="relative z-10 mx-auto flex h-full w-full max-w-6xl flex-col outline-none"
				style={{
					opacity: contentSpring.opacity,
					transform: contentSpring.scale.to((s) => `scale(${s})`),
				}}>
				{/* One bar, one row of controls. The scrim is what keeps them
				    legible over a bright image without boxing each in its own
				    black disc. */}
				<header
					className="flex shrink-0 items-center gap-2 px-3 py-2.5 sm:px-4"
					style={{
						background:
							'linear-gradient(to bottom, rgba(0,0,0,0.7), transparent)',
					}}>
					<h2
						id={titleId}
						className="min-w-0 flex-1 truncate text-sm font-semibold sm:text-base"
						style={{ color: 'var(--sl-color-white, #e2e8f0)' }}>
						{meme.title || 'Untitled'}
					</h2>

					<button
						type="button"
						onClick={() => onShare(meme.id)}
						className={CHROME}
						aria-label="Copy link to this meme"
						title="Copy link">
						<Link2 size={18} />
					</button>
					<a
						href={`/#${meme.id}`}
						target="_blank"
						rel="noopener noreferrer"
						className={CHROME}
						aria-label="Open this meme in a new tab"
						title="Open in new tab">
						<ExternalLink size={18} />
					</a>
					<button
						type="button"
						onClick={handleClose}
						className={CHROME}
						aria-label="Close">
						<X size={20} />
					</button>
				</header>

				<div className="flex min-h-0 flex-1 flex-col gap-3 px-3 pb-3 sm:px-4 md:flex-row md:items-stretch md:gap-5 md:pb-5">
					<animated.div
						className="relative flex min-h-0 flex-1 items-center justify-center"
						style={{ opacity: memeSpring.opacity }}>
						{onPrev && (
							<button
								type="button"
								onClick={onPrev}
								className={`absolute left-0 z-10 bg-black/50 backdrop-blur-md ${CHROME}`}
								aria-label="Previous meme">
								<ChevronLeft size={22} />
							</button>
						)}

						<LightboxMedia meme={meme} mediaKind={mediaKind} />

						{onNext && (
							<button
								type="button"
								onClick={onNext}
								className={`absolute right-0 z-10 bg-black/50 backdrop-blur-md ${CHROME}`}
								aria-label="Next meme">
								<ChevronRight size={22} />
							</button>
						)}
					</animated.div>

					{/* Byline, tags and the reaction bar as one panel. The bar
					    used to float as a separate column beside the image,
					    which on a phone left it competing with the image for a
					    width neither could have. */}
					<aside className="flex w-full shrink-0 flex-col justify-end gap-2.5 md:w-64">
						{meme.author_name ? (
							<a
								href={`https://kbve.com/@${meme.author_name}`}
								target="_blank"
								rel="noopener noreferrer"
								className="group flex items-center gap-2 rounded-lg focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--sl-color-text-accent,#22d3ee)]">
								<Avatar meme={meme} />
								<span
									className="truncate text-sm font-medium group-hover:underline"
									style={{
										color: 'var(--sl-color-gray-2, #a1a1aa)',
									}}>
									@{meme.author_name}
								</span>
							</a>
						) : (
							<div className="flex items-center gap-2">
								<Avatar meme={meme} />
								<span
									className="text-sm"
									style={{
										color: 'var(--sl-color-gray-3, #71717a)',
									}}>
									Unknown
								</span>
							</div>
						)}

						{meme.tags.length > 0 && (
							<div className="flex flex-wrap gap-1.5">
								{meme.tags.slice(0, 5).map((tag) => (
									<span
										key={tag}
										className="rounded-full px-2.5 py-0.5 text-[11px] text-white/50"
										style={{
											backgroundColor:
												'rgba(255,255,255,0.08)',
										}}>
										#{tag}
									</span>
								))}
							</div>
						)}

						<ReactionBar
							memeId={meme.id}
							reactionCount={meme.reaction_count}
							saveCount={meme.save_count}
							commentCount={meme.comment_count}
							shareCount={meme.share_count}
							userReaction={userReaction}
							isSaved={isSaved}
							onReact={onReact}
							onSave={onSave}
							onUnsave={onUnsave}
							onComment={onComment}
							onShare={onShare}
							onReport={onReport}
							orientation="horizontal"
						/>
					</aside>
				</div>
			</animated.div>
		</animated.div>
	);
}

function Avatar({ meme }: { meme: FeedMeme }) {
	if (meme.author_avatar) {
		return (
			<img
				src={meme.author_avatar}
				alt=""
				className="h-7 w-7 shrink-0 rounded-full"
				style={{ boxShadow: '0 0 0 2px rgba(255,255,255,0.1)' }}
			/>
		);
	}
	return (
		<div
			className="flex h-7 w-7 shrink-0 items-center justify-center rounded-full"
			style={{
				backgroundColor: 'var(--sl-color-accent-low, #164e63)',
			}}>
			<User
				size={14}
				style={{ color: 'var(--sl-color-text-accent, #22d3ee)' }}
			/>
		</div>
	);
}

const MEDIA_STYLE = {
	border: '1px solid rgba(255,255,255,0.08)',
	boxShadow: '0 8px 32px rgba(0,0,0,0.4)',
};

const FIT = 'max-h-full max-w-full object-contain rounded-2xl';

function LightboxMedia({
	meme,
	mediaKind,
}: {
	meme: FeedMeme;
	mediaKind: MediaKind;
}) {
	if (mediaKind === 'youtube') {
		const yt = parseYouTubeUrl(meme.asset_url);
		if (yt) {
			return (
				<iframe
					src={youTubeEmbedUrl(yt)}
					title={meme.title || 'Video'}
					className="rounded-2xl"
					style={{
						...MEDIA_STYLE,
						width: '100%',
						maxWidth: 854,
						aspectRatio: '16 / 9',
					}}
					allow="accelerometer; autoplay; clipboard-write; encrypted-media; gyroscope; picture-in-picture"
					referrerPolicy="strict-origin-when-cross-origin"
					allowFullScreen
				/>
			);
		}
	}

	if (mediaKind === 'video') {
		return (
			<video
				src={meme.asset_url}
				className={FIT}
				style={MEDIA_STYLE}
				autoPlay
				loop
				controls
				playsInline
			/>
		);
	}

	// A GIF is an image. It was going into <video src>, which renders nothing
	// at all -- the same mistake the grid card was making, and the reason two
	// of the stock entries opened onto an empty viewer.
	return (
		<img
			src={meme.asset_url}
			alt={meme.title || 'Meme'}
			className={`${FIT} select-none`}
			style={MEDIA_STYLE}
			draggable={false}
		/>
	);
}
