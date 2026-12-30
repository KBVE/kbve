import { useEffect, useState } from 'react';
import { TipCards } from '@kbve/astro/tooltip';
import './kanbanItemTip.css';
import { Loader2, GitPullRequest, CircleDot, ExternalLink } from 'lucide-react';
import {
	COLUMN_COLORS,
	COLUMN_ORDER,
	labelColor,
	readKanbanData,
	type KanbanData,
	type KanbanItem,
} from './kanbanData';

// Astro renders this component on the server too, and the modal (gsap) is
// browser-only. It loads on first click rather than at import, which also
// keeps it out of the server render.
const modal = () => import('./kanbanItemModal');

interface Props {
	/** Per-column counts for the tab strip. */
	summary: Record<string, number>;
	/** The tab and its rows arrive from the server render; the other tabs'
	 * rows are read from the page's embedded data once hydrated. */
	initialTab: string;
	initialItems: KanbanItem[];
}

const DONE_DISPLAY_LIMIT = 25;

function ItemTip({ item }: { item: KanbanItem }) {
	const kind = item.type === 'ISSUE' ? 'Issue' : 'Merge Request';
	return (
		<>
			<div className="kb-item-tip__title">{item.title}</div>
			<div className="kb-item-tip__meta">
				#{item.number} · {kind} · {item.state} · {item.date || 'No date'}
			</div>
			{item.labels.length > 0 && (
				<div className="kb-item-tip__labels">{item.labels.join(', ')}</div>
			)}
			{item.assignees.length > 0 && (
				<div className="kb-item-tip__people">
					Assignees: {item.assignees.join(', ')}
				</div>
			)}
		</>
	);
}

function ItemRow({
	item,
	column,
}: {
	item: KanbanItem;
	column: string;
}) {
	const isIssue = item.type === 'ISSUE';

	return (
		<a
			href={item.url}
			target="_blank"
			rel="noopener noreferrer"
			data-astro-prefetch
			onClick={(e) => {
				// Left click = modal, ctrl/meta/middle = normal link behavior
				if (!e.ctrlKey && !e.metaKey && e.button === 0) {
					e.preventDefault();
					void modal().then((m) =>
							m.showItemModal({ ...item, column }),
						);
				}
			}}
			data-kb-row={item.number}
			style={{
				display: 'flex',
				alignItems: 'center',
				gap: '0.75rem',
				padding: '10px 14px',
				borderBottom: '1px solid var(--sl-color-gray-5, #262626)',
				textDecoration: 'none',
				color: 'var(--sl-color-text, #e6edf3)',
				transition: 'background 0.15s',
				cursor: 'pointer',
			}}
			onMouseOver={(e) => {
				(e.currentTarget as HTMLElement).style.background =
					'rgba(255,255,255,0.03)';
			}}
			onMouseOut={(e) => {
				(e.currentTarget as HTMLElement).style.background =
					'transparent';
			}}>
			<span
				style={{
					flexShrink: 0,
					color: isIssue ? '#22c55e' : '#8b5cf6',
					display: 'flex',
				}}>
				{isIssue ? (
					<CircleDot size={14} />
				) : (
					<GitPullRequest size={14} />
				)}
			</span>
			<span
				style={{
					flexShrink: 0,
					fontSize: '0.8rem',
					fontWeight: 600,
					color: 'var(--sl-color-gray-3, #8b949e)',
					fontVariantNumeric: 'tabular-nums',
					minWidth: 45,
				}}>
				#{item.number}
			</span>
			<span
				style={{
					flex: 1,
					fontSize: '0.8rem',
					overflow: 'hidden',
					textOverflow: 'ellipsis',
					whiteSpace: 'nowrap',
					minWidth: 0,
				}}>
				{item.title}
			</span>
			<span
				style={{
					display: 'flex',
					gap: 4,
					flexShrink: 0,
					flexWrap: 'wrap',
					justifyContent: 'flex-end',
					maxWidth: 180,
				}}>
				{item.labels.slice(0, 3).map((label) => (
					<span
						key={label}
						style={{
							fontSize: '0.6rem',
							padding: '1px 6px',
							borderRadius: 10,
							border: `1px solid ${labelColor(label)}`,
							color: labelColor(label),
							whiteSpace: 'nowrap',
							lineHeight: 1.5,
						}}>
						{label}
					</span>
				))}
			</span>
			{item.date && (
				<span
					style={{
						flexShrink: 0,
						fontSize: '0.7rem',
						color: 'var(--sl-color-gray-4, #6b7280)',
						fontVariantNumeric: 'tabular-nums',
						minWidth: 68,
						textAlign: 'right',
					}}>
					{item.date}
				</span>
			)}
			<ExternalLink
				size={11}
				style={{
					flexShrink: 0,
					color: 'var(--sl-color-gray-4, #6b7280)',
				}}
			/>
		</a>
	);
}

export default function ReactKanbanBrowser({
	summary,
	initialTab,
	initialItems,
}: Props) {
	const [data, setData] = useState<KanbanData | null>(null);
	const [failed, setFailed] = useState(false);
	const [activeTab, setActiveTab] = useState(initialTab);

	// After mount, not during render: the first client render has to match the
	// server's, which only had the initial tab.
	useEffect(() => {
		const embedded = readKanbanData();
		setData(embedded);
		setFailed(!embedded);
	}, []);

	const activeItems: KanbanItem[] | null = data
		? (data.columns[activeTab] ?? [])
		: activeTab === initialTab
			? initialItems
			: null;
	const isDone = activeTab === 'Done';
	const displayItems =
		activeItems && isDone
			? activeItems.slice(0, DONE_DISPLAY_LIMIT)
			: (activeItems ?? []);

	return (
		<div style={{ position: 'relative' }}>
			<div
				style={{
					borderRadius: 12,
					border: '1px solid var(--sl-color-gray-5, #262626)',
					background: 'var(--sl-color-bg-nav, #111)',
					overflow: 'hidden',
				}}>
				<div
					style={{
						display: 'flex',
						borderBottom:
							'1px solid var(--sl-color-gray-5, #262626)',
						overflowX: 'auto',
						scrollbarWidth: 'none',
					}}>
					{COLUMN_ORDER.map((col) => {
						const count = summary[col] ?? 0;
						const isActive = col === activeTab;
						const color = COLUMN_COLORS[col] ?? '#6b7280';
						return (
							<button
								key={col}
								onClick={() => setActiveTab(col)}
								style={{
									display: 'flex',
									alignItems: 'center',
									gap: 6,
									padding: '12px 16px',
									background: 'transparent',
									border: 'none',
									borderBottom: isActive
										? `2px solid ${color}`
										: '2px solid transparent',
									color: isActive
										? 'var(--sl-color-text, #e6edf3)'
										: 'var(--sl-color-gray-3, #8b949e)',
									fontSize: '0.8rem',
									fontWeight: isActive ? 600 : 400,
									cursor: 'pointer',
									whiteSpace: 'nowrap',
									transition:
										'color 0.15s, border-color 0.15s',
									flexShrink: 0,
								}}>
								{col}
								<span
									style={{
										fontSize: '0.65rem',
										padding: '1px 6px',
										borderRadius: 10,
										background: isActive
											? `${color}22`
											: 'var(--sl-color-gray-5, #262626)',
										color: isActive
											? color
											: 'var(--sl-color-gray-4, #6b7280)',
										fontWeight: 600,
										fontVariantNumeric: 'tabular-nums',
									}}>
									{count}
								</span>
							</button>
						);
					})}
				</div>

				<div style={{ minHeight: 200 }}>
					{activeItems === null ? (
						failed ? (
							<div
								style={{
									padding: 24,
									fontSize: '0.85rem',
									color: 'var(--sl-color-gray-4)',
								}}>
								Failed to load kanban items
							</div>
						) : (
							<div
								style={{
									display: 'flex',
									alignItems: 'center',
									justifyContent: 'center',
									minHeight: 200,
									gap: 8,
									color: 'var(--sl-color-gray-3, #8b949e)',
								}}>
								<Loader2
									size={18}
									style={{
										animation: 'spin 1s linear infinite',
									}}
								/>
								<span style={{ fontSize: '0.85rem' }}>
									Loading items...
								</span>
							</div>
						)
					) : displayItems.length === 0 ? (
						<div
							style={{
								padding: 32,
								textAlign: 'center',
								fontSize: '0.85rem',
								color: 'var(--sl-color-gray-4, #6b7280)',
							}}>
							No items in {activeTab}
						</div>
					) : (
						<>
							{displayItems.map((item) => (
								<ItemRow
									key={item.number}
									item={item}
									column={activeTab}
								/>
							))}
							{isDone &&
								activeItems !== null &&
								activeItems.length > DONE_DISPLAY_LIMIT && (
									<div
										style={{
											padding: '12px 14px',
											textAlign: 'center',
											fontSize: '0.75rem',
											color: 'var(--sl-color-gray-4, #6b7280)',
											borderTop:
												'1px solid var(--sl-color-gray-5, #262626)',
										}}>
										Showing {DONE_DISPLAY_LIMIT} of{' '}
										{activeItems.length} completed items
									</div>
								)}
						</>
					)}
				</div>
			</div>

			<TipCards selector="[data-kb-row]" className="kb-item-tip" side="top">
				{(el) => {
					const item = displayItems?.find(
						(i) => i.number === Number(el.dataset.kbRow),
					);
					return item ? <ItemTip item={item} /> : null;
				}}
			</TipCards>
		</div>
	);
}
