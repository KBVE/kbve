import React from 'react';
import { useTranslation } from 'react-i18next';
import { AlertCircle } from 'lucide-react';

/** Shown over the last known sessions while they cannot be read. */
export const SessionsTrouble: React.FC<{ error: string }> = ({ error }) => {
	const { t } = useTranslation();
	return (
		<div
			role="alert"
			className="flex items-start gap-3 p-3 rounded-lg bg-red-500/10 text-red-400">
			<AlertCircle className="w-5 h-5 shrink-0" />
			<div>
				<p className="text-sm font-medium">{error}</p>
				<p className="text-xs mt-0.5">
					{t('devops.sessions.lastKnown')}
				</p>
			</div>
		</div>
	);
};
