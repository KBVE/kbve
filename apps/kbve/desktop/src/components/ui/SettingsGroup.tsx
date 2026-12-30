import React from 'react';

interface SettingsGroupProps {
	title?: string;
	description?: string;
	children: React.ReactNode;
	/** Off for children that are rows carrying their own padding. */
	inset?: boolean;
}

export const SettingsGroup: React.FC<SettingsGroupProps> = ({
	title,
	description,
	children,
	inset = true,
}) => {
	return (
		<div className="min-w-0 space-y-3">
			{title && (
				<div className="px-1">
					<h2 className="text-section">{title}</h2>
					{description && (
						<p className="text-caption text-mid-gray mt-1">
							{description}
						</p>
					)}
				</div>
			)}
			<div className="bg-background border border-mid-gray/20 rounded-[var(--radius-card)] overflow-visible">
				<div
					className={`divide-y divide-mid-gray/20 ${inset ? 'p-5' : ''}`}>
					{children}
				</div>
			</div>
		</div>
	);
};
