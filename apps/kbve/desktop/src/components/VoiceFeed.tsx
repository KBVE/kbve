export interface FeedMessage {
	role: string;
	content: string;
	speaker?: string;
	skipped?: boolean;
	/** What Amy said in Discord: holding, reply, command, onichan, relay, master or typed. */
	kind?: string;
	/** Why a Discord turn was taken as hers: name, conversation or none. */
	why?: string;
	/** The owner talked over this line and she stopped. */
	cut?: boolean;
}

const WHY_LABEL: Record<string, string> = {
	name: 'You, to Amy',
	conversation: 'You, in conversation',
	none: 'You, not for Amy',
};

const KIND_LABEL: Record<string, string> = {
	holding: 'Amy, while thinking',
	reply: 'Amy',
	command: 'Amy, quick answer',
	onichan: 'Onichan',
	relay: 'Amy, passing on the master',
	master: 'Master',
	typed: 'Amy, typed by you',
};

export function feedLabel(m: FeedMessage): string {
	if (m.role === 'user') return (m.why && WHY_LABEL[m.why]) || 'You';
	const who = (m.kind && KIND_LABEL[m.kind]) || 'Onichan';
	return m.cut ? `${who}, cut off` : who;
}

const muted = { color: 'var(--color-text-muted)' } as const;

export function VoiceFeed({
	feed,
	empty,
}: {
	feed: FeedMessage[];
	empty: string;
}) {
	return (
		<div
			className="flex max-h-72 flex-col gap-2 overflow-y-auto rounded-lg p-3"
			style={{ backgroundColor: 'var(--color-bg)' }}>
			{feed.length === 0 && (
				<p className="text-caption" style={muted}>
					{empty}
				</p>
			)}
			{feed.map((m, i) => (
				<div
					key={i}
					className="flex flex-col gap-0.5"
					style={{
						alignItems: m.role === 'user' ? 'flex-end' : 'flex-start',
					}}>
					<span className="text-caption" style={muted}>
						{feedLabel(m)}
					</span>
					<p
						className="text-body max-w-[85%] rounded-lg px-3 py-1.5"
						style={{
							backgroundColor:
								m.role === 'user'
									? 'var(--color-accent)'
									: 'var(--color-surface)',
							color:
								m.role === 'user'
									? 'var(--color-bg)'
									: 'var(--color-text)',
							opacity: m.skipped || m.kind === 'holding' ? 0.6 : 1,
							fontStyle: m.kind === 'holding' ? 'italic' : undefined,
						}}>
						{m.content}
					</p>
				</div>
			))}
		</div>
	);
}
