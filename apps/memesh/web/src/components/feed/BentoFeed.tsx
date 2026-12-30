import { useState, useCallback, useRef, useEffect, useMemo } from 'react';
import { animated, useTrail } from '@react-spring/web';
import BentoMemeCard from './BentoMemeCard';
import MemeLightbox from './MemeLightbox';
import type { FeedMeme } from '../../lib/memeService';

interface BentoFeedProps {
	memes: FeedMeme[];
	hasMore: boolean;
	loadingMore: boolean;
	userReactions: Map<string, number>;
	userSaves: Set<string>;
	onReact: (memeId: string, reaction: number) => void;
	onSave: (memeId: string) => void;
	onUnsave: (memeId: string) => void;
	onComment: (memeId: string) => void;
	onShare: (memeId: string) => void;
	onReport: (memeId: string) => void;
	onLoadMore: () => void;
}

export default function BentoFeed({
	memes,
	hasMore,
	loadingMore,
	userReactions,
	userSaves,
	onReact,
	onSave,
	onUnsave,
	onComment,
	onShare,
	onReport,
	onLoadMore,
}: BentoFeedProps) {
	const [expandedIndex, setExpandedIndex] = useState<number | null>(null);
	const sentinelRef = useRef<HTMLDivElement>(null);
	const prevCount = useRef(0);

	// Track how many memes were already rendered for entrance animation
	const animateFrom = useMemo(() => {
		const from = prevCount.current;
		prevCount.current = memes.length;
		return from;
	}, [memes.length]);

	// Trail animation — smooth ease-out-quart, no spring overshoot
	const trail = useTrail(memes.length, {
		from: { opacity: 0, y: 20 },
		to: { opacity: 1, y: 0 },
		config: { tension: 170, friction: 26, clamp: true },
	});

	// Infinite scroll sentinel
	useEffect(() => {
		if (!sentinelRef.current || !hasMore) return;

		const observer = new IntersectionObserver(
			(entries) => {
				if (entries[0]?.isIntersecting && hasMore && !loadingMore) {
					onLoadMore();
				}
			},
			{ rootMargin: '400px' },
		);

		observer.observe(sentinelRef.current);
		return () => observer.disconnect();
	}, [hasMore, loadingMore, onLoadMore]);

	// The open meme is addressed by #<id>, so a viewer can be linked to and the
	// browser's own Back closes it -- which on a phone is the gesture people
	// already use and which, before this, left the feed.
	//
	// Opening pushes an entry; stepping through with the arrows replaces it,
	// or Back would walk you through every meme you had flipped past instead
	// of returning you to the grid.
	const pushed = useRef(false);

	const writeHash = useCallback((id: string, replace: boolean) => {
		const url = `${window.location.pathname}${window.location.search}#${id}`;
		if (replace) window.history.replaceState(null, '', url);
		else window.history.pushState(null, '', url);
	}, []);

	const handleExpand = useCallback(
		(meme: FeedMeme) => {
			const idx = memes.findIndex((m) => m.id === meme.id);
			if (idx < 0) return;
			setExpandedIndex(idx);
			writeHash(meme.id, false);
			pushed.current = true;
		},
		[memes, writeHash],
	);

	const step = useCallback(
		(to: number) => {
			const meme = memes[to];
			if (!meme) return;
			setExpandedIndex(to);
			writeHash(meme.id, true);
		},
		[memes, writeHash],
	);

	const handlePrev = useCallback(() => {
		if (expandedIndex !== null && expandedIndex > 0) step(expandedIndex - 1);
	}, [expandedIndex, step]);

	const handleNext = useCallback(() => {
		if (expandedIndex !== null && expandedIndex < memes.length - 1) {
			step(expandedIndex + 1);
		}
	}, [expandedIndex, step, memes.length]);

	const handleClose = useCallback(() => {
		if (pushed.current) {
			// Undo our own entry rather than adding another, so Back and the
			// close button leave the same history behind them.
			pushed.current = false;
			window.history.back();
			return;
		}
		window.history.replaceState(
			null,
			'',
			window.location.pathname + window.location.search,
		);
		setExpandedIndex(null);
	}, []);

	// The hash is the source of truth: a link opened cold and a Back press
	// arrive here by the same path.
	useEffect(() => {
		const sync = () => {
			const id = decodeURIComponent(window.location.hash.slice(1));
			if (!id) {
				pushed.current = false;
				setExpandedIndex(null);
				return;
			}
			const idx = memes.findIndex((m) => m.id === id);
			setExpandedIndex(idx >= 0 ? idx : null);
		};
		sync();
		window.addEventListener('popstate', sync);
		window.addEventListener('hashchange', sync);
		return () => {
			window.removeEventListener('popstate', sync);
			window.removeEventListener('hashchange', sync);
		};
	}, [memes]);

	const expandedMeme = expandedIndex !== null ? memes[expandedIndex] : null;

	return (
		<>
			<div
				className="w-full min-h-screen px-3 md:px-6 lg:px-8 py-6 md:py-10"
				style={{ backgroundColor: '#0c0c0e' }}>
				{/* Bento grid — masonry-like columns with auto-fit */}
				<div
					className="max-w-7xl mx-auto"
					style={{
						columns: 'auto',
						columnCount: 'auto',
						columnWidth: '280px',
						columnGap: '12px',
					}}>
					{trail.map((springStyle, i) => {
						const meme = memes[i];
						const shouldAnimate = i >= animateFrom;
						// First card is hero; then every 8th for rhythm
						const isFeatured = i === 0 || (i > 0 && i % 8 === 0);
						// The entry animation lives on this wrapper rather than
						// being handed to the card as numbers. It used to read
						// `springStyle.opacity.get()` during render, which is a
						// snapshot: the value was sampled once, the component
						// never re-rendered as the spring advanced, and because
						// a trail staggers, every card after the first sampled
						// a number on its way to zero. The desktop feed has
						// been ten fully-loaded images at opacity 0.0005.
						return (
							<animated.div
								key={meme.id}
								style={{
									breakInside: 'avoid',
									marginBottom: '12px',
									...(shouldAnimate
										? {
												opacity: springStyle.opacity,
												transform: springStyle.y.to(
													(y) => `translateY(${y}px)`,
												),
											}
										: null),
								}}>
								<BentoMemeCard
									meme={meme}
									featured={isFeatured}
									onExpand={handleExpand}
								/>
							</animated.div>
						);
					})}
				</div>

				{/* Sentinel */}
				{hasMore && (
					<div ref={sentinelRef} style={{ height: 1 }} aria-hidden />
				)}

				{/* Loading more — skeleton cards */}
				{loadingMore && (
					<div
						className="max-w-7xl mx-auto mt-3"
						style={{
							columns: 'auto',
							columnCount: 'auto',
							columnWidth: '280px',
							columnGap: '12px',
						}}>
						{[...Array(4)].map((_, i) => (
							<div
								key={i}
								style={{
									breakInside: 'avoid',
									marginBottom: '12px',
								}}>
								<div
									className="rounded-xl overflow-hidden"
									style={{
										aspectRatio:
											i % 2 === 0 ? '4 / 3' : '3 / 4',
										background:
											'linear-gradient(110deg, #161618 30%, #1e1e21 50%, #161618 70%)',
										backgroundSize: '200% 100%',
										animation:
											'shimmer 1.5s ease-in-out infinite',
										animationDelay: `${i * 100}ms`,
									}}
								/>
							</div>
						))}
					</div>
				)}

				{/* End of feed */}
				{!hasMore && memes.length > 0 && (
					<div className="flex items-center justify-center py-20">
						<p
							className="text-[13px] tracking-widest uppercase"
							style={{ color: '#3a3a3f' }}>
							End of feed
						</p>
					</div>
				)}
			</div>

			{/* Lightbox */}
			{expandedMeme && (
				<MemeLightbox
					meme={expandedMeme}
					userReaction={userReactions.get(expandedMeme.id) ?? null}
					isSaved={userSaves.has(expandedMeme.id)}
					onReact={onReact}
					onSave={onSave}
					onUnsave={onUnsave}
					onComment={onComment}
					onShare={onShare}
					onReport={onReport}
					onClose={handleClose}
					onPrev={
						expandedIndex !== null && expandedIndex > 0
							? handlePrev
							: null
					}
					onNext={
						expandedIndex !== null &&
						expandedIndex < memes.length - 1
							? handleNext
							: null
					}
				/>
			)}
		</>
	);
}
