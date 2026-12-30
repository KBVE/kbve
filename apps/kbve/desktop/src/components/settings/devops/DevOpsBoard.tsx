import React from 'react';
import { useTranslation } from 'react-i18next';
import { IssueQueue } from './IssueQueue';
import { PullRequestPanel } from './PullRequestPanel';
import { AgentsAtWork } from './AgentsAtWork';
import { WorkflowsPanel } from './WorkflowsPanel';
import { SettingsGroup } from '../../ui/SettingsGroup';

export const DevOpsBoard: React.FC = () => {
	const { t } = useTranslation();
	return (
		<div className="flex flex-col gap-8">
			<AgentsAtWork />
			<WorkflowsPanel />
			<div className="grid grid-cols-1 gap-8 xl:grid-cols-2">
				<SettingsGroup
					title={t('devops.issues.title')}
					description={t('devops.issues.description')}>
					<IssueQueue />
				</SettingsGroup>
				<SettingsGroup
					title={t('devops.prs.title')}
					description={t('devops.prs.description')}>
					<PullRequestPanel />
				</SettingsGroup>
			</div>
		</div>
	);
};
