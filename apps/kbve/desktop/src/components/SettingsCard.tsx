interface SettingsCardProps {
	title: string;
	children: React.ReactNode;
}

export function SettingsCard({ title, children }: SettingsCardProps) {
	return (
		<section className="flex flex-col gap-3">
			<h2 className="text-section px-1">{title}</h2>
			<div
				className="settings-card overflow-hidden rounded-[var(--radius-card)] border"
				style={{
					backgroundColor: 'var(--color-surface)',
					borderColor: 'var(--color-border)',
				}}>
				{children}
			</div>
		</section>
	);
}
