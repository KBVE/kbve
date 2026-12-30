import React, { useEffect } from 'react';
import { useTranslation } from 'react-i18next';
import {
	cleanupDevOpsStore,
	initializeDevOpsStore,
} from '@/stores/devopsStore';
import { ViewTabs } from '../../ViewTabs';
import { DevOpsBoard } from './DevOpsBoard';
import { DevOpsSettings } from './DevOpsSettings';
import { SessionModalHost, TmuxSessionsGrid } from './TmuxSessionsGrid';

interface DevOpsLayoutProps {
	terminal?: React.ReactNode;
	toolbar?: React.ReactNode;
}

export const DevOpsLayout: React.FC<DevOpsLayoutProps> = ({
	terminal,
	toolbar,
}) => {
	const { t } = useTranslation();

	useEffect(() => {
		initializeDevOpsStore();
		return cleanupDevOpsStore;
	}, []);

	const tabs = [
		{ id: 'board', label: t('devops.tabs.board'), content: <DevOpsBoard /> },
		{
			id: 'sessions',
			label: t('devops.tabs.sessions'),
			content: <TmuxSessionsGrid />,
		},
		...(terminal
			? [
					{
						id: 'terminal',
						label: t('devops.tabs.terminal'),
						content: terminal,
					},
				]
			: []),
		{
			id: 'settings',
			label: t('devops.tabs.settings'),
			content: <DevOpsSettings />,
		},
	];

	return (
		<div className="flex h-full min-h-0 w-full flex-col">
			<ViewTabs tabs={tabs} end={toolbar} persist={['terminal']} />
			<SessionModalHost />
		</div>
	);
};
