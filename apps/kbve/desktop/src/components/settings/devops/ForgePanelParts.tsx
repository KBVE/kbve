import React, { useState } from 'react';
import { useTranslation } from 'react-i18next';
import { Loader2, LogIn } from 'lucide-react';

type Noun = 'issues' | 'prs';

export const PanelSpinner: React.FC = () => (
	<div className="flex items-center justify-center p-8">
		<Loader2 className="h-6 w-6 animate-spin text-logo-primary" />
	</div>
);

export const NotSignedIn: React.FC<{ noun: Noun }> = ({ noun }) => {
	const { t } = useTranslation();
	return (
		<div className="flex flex-col items-center justify-center p-8 text-center">
			<LogIn className="mb-3 h-12 w-12 text-mid-gray/50" />
			<p className="mb-2 text-sm text-mid-gray">
				{t(`devops.${noun}.notAuthenticated`)}
			</p>
			<p className="mb-4 text-xs text-mid-gray/70">
				{t(`devops.${noun}.notAuthenticatedHint`)}
			</p>
			<code className="rounded bg-mid-gray/20 px-3 py-2 text-xs">
				{t(`devops.${noun}.authCommand`)}
			</code>
		</div>
	);
};

export const RepoPicker: React.FC<{
	noun: Noun;
	initial: string;
	onPick: (repo: string) => void;
	onCancel: () => void;
}> = ({ noun, initial, onPick, onCancel }) => {
	const { t } = useTranslation();
	const [value, setValue] = useState(initial);
	const pick = () => value.trim() && onPick(value.trim());
	return (
		<div className="flex flex-col gap-3">
			<p className="text-sm text-mid-gray">{t(`devops.${noun}.configureRepo`)}</p>
			<div className="flex gap-2">
				<input
					type="text"
					value={value}
					autoFocus
					onChange={(e) => setValue(e.target.value)}
					placeholder={t(`devops.${noun}.repoPlaceholder`)}
					className="flex-1 rounded border border-mid-gray/20 bg-mid-gray/10 px-3 py-2 text-sm focus:border-logo-primary focus:outline-none"
					onKeyDown={(e) => {
						if (e.key === 'Enter') pick();
						if (e.key === 'Escape') onCancel();
					}}
				/>
				<button
					onClick={pick}
					disabled={!value.trim()}
					className="rounded bg-logo-primary px-3 py-2 text-sm hover:bg-logo-primary/90 disabled:opacity-50">
					{t(`devops.${noun}.setRepo`)}
				</button>
			</div>
		</div>
	);
};
