import { useState, type ReactNode } from 'react';

export interface ViewTab {
	id: string;
	label: string;
	content: ReactNode;
}

interface ViewTabsProps {
	tabs: ViewTab[];
	initialTab?: string;
	/** Beside the tabs, at the strip's end. */
	end?: ReactNode;
	/** Panes that stay mounted while hidden; every pane does when omitted. */
	persist?: string[];
}

// Persisted panes are display-toggled so stateful content (terminal sessions,
// downloads in flight) survives tab switches.
export function ViewTabs({ tabs, initialTab, end, persist }: ViewTabsProps) {
	const [active, setActive] = useState(initialTab ?? tabs[0]?.id);
	const kept = (id: string) => !persist || persist.includes(id);

	return (
		<div className="flex h-full min-h-0 flex-col gap-5">
			<div className="ui-tabs flex items-end gap-6">
				<div role="tablist" className="flex items-end gap-1">
					{tabs.map((tab) => (
						<button
							key={tab.id}
							type="button"
							role="tab"
							aria-selected={active === tab.id}
							onClick={() => setActive(tab.id)}
							className="ui-tab">
							{tab.label}
						</button>
					))}
				</div>
				{end && (
					<div className="ml-auto flex items-center gap-3 pb-2">{end}</div>
				)}
			</div>
			{tabs.map((tab) =>
				active === tab.id || kept(tab.id) ? (
					<div
						key={tab.id}
						role="tabpanel"
						className="flex min-h-0 flex-1 flex-col gap-4"
						style={{
							display: active === tab.id ? undefined : 'none',
						}}>
						{tab.content}
					</div>
				) : null,
			)}
		</div>
	);
}
