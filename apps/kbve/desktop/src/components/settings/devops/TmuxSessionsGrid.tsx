import React, { useEffect, useState, useMemo } from 'react';
import { useTranslation } from 'react-i18next';
import { commands, TmuxSession } from '@/bindings';
import { useDevOpsStore } from '@/stores/devopsStore';
import { messageOf, useSessionMessages } from '@/stores/sessionMessages';
import { toast } from '@/stores/toastStore';
import {
	Terminal,
	Play,
	Square,
	RefreshCcw,
	Loader2,
	AlertCircle,
	Clock,
	Trash2,
	GitBranch,
	Bot,
	Maximize2,
	Minimize2,
	ExternalLink,
	X,
	Crown,
	CornerDownLeft,
	XCircle,
	ArrowUp,
	ArrowDown,
	Delete,
	RotateCcw,
	AlertTriangle,
} from 'lucide-react';
import { DEFAULT_REPO } from '@/lib/forge';
import { loadActiveRepo } from '@/lib/forgeCache';
import { resolveCheckout } from '@/lib/checkout';
import { EpicMonitor } from './EpicMonitor';
import { UnionizeButton } from './UnionizeButton';
import { SessionMessageBox } from './SessionMessageBox';
import { SessionTerminal } from './SessionTerminal';
import { SessionsTrouble } from './SessionsTrouble';
import { sessionsHeading } from '@/lib/agentRefs';

const MASTER_SESSION_NAME = 'handy-master';

interface SessionCardProps {
	session: TmuxSession;
	onKill: (name: string) => void;
	isKilling: boolean;
	onExpand: () => void;
	onRestart: (name: string) => void;
	isRestarting: boolean;
}

const SessionCard: React.FC<SessionCardProps> = ({
	session,
	onKill,
	isKilling,
	onExpand,
	onRestart,
	isRestarting,
}) => {
	const { t } = useTranslation();
	const [output, setOutput] = useState<string>('');
	const [loadingOutput, setLoadingOutput] = useState(false);

	useEffect(() => {
		const fetchOutput = async () => {
			setLoadingOutput(true);
			try {
				const result = await commands.getTmuxSessionOutput(
					session.name,
					20,
				);
				if (result.status === 'ok') {
					setOutput(result.data);
				}
			} catch {
				// Silently fail - output preview is optional
			} finally {
				setLoadingOutput(false);
			}
		};

		fetchOutput();
		// Refresh output every 5 seconds
		const interval = setInterval(fetchOutput, 5000);
		return () => clearInterval(interval);
	}, [session.name]);

	const getStatusColor = (status: string) => {
		switch (status) {
			case 'Running':
				return 'text-green-400 bg-green-500/20';
			case 'Stopped':
				return 'text-yellow-400 bg-yellow-500/20';
			default:
				return 'text-gray-400 bg-gray-500/20';
		}
	};

	const getAgentIcon = (agentType?: string) => {
		switch (agentType) {
			case 'claude':
				return <Bot className="w-4 h-4" />;
			default:
				return <Terminal className="w-4 h-4" />;
		}
	};

	const formatTimestamp = (timestamp: string) => {
		try {
			const date = new Date(timestamp);
			return date.toLocaleTimeString([], {
				hour: '2-digit',
				minute: '2-digit',
			});
		} catch {
			return timestamp;
		}
	};

	const handleOpenInTerminal = async () => {
		try {
			await commands.attachTmuxSession(session.name);
		} catch (err) {
			console.error('Failed to attach to session:', err);
		}
	};

	return (
		<div className="flex flex-col bg-mid-gray/10 rounded-xl border border-mid-gray/20 overflow-hidden hover:border-logo-primary/50 transition-colors">
			{/* Header */}
			<div className="flex items-center gap-3 p-4 border-b border-mid-gray/20">
				<div
					className={`p-2 rounded-lg ${getStatusColor(session.status)}`}>
					{session.status === 'Running' ? (
						<Play className="w-4 h-4" />
					) : (
						<Square className="w-4 h-4" />
					)}
				</div>
				<div className="flex-1 min-w-0">
					<div className="flex items-center gap-2">
						<code className="font-medium text-sm truncate">
							{session.name}
						</code>
						{session.attached && (
							<span className="text-xs px-1.5 py-0.5 rounded bg-green-500/20 text-green-400 shrink-0">
								{t('devops.sessions.attached')}
							</span>
						)}
					</div>
					{session.metadata?.agent_type && (
						<div className="flex items-center gap-1 text-xs text-mid-gray mt-0.5">
							{getAgentIcon(session.metadata.agent_type)}
							<span>{session.metadata.agent_type}</span>
						</div>
					)}
				</div>
				<button
					onClick={onExpand}
					className="p-1.5 rounded hover:bg-mid-gray/20 transition-colors"
					title={t('devops.sessions.expand')}>
					<Maximize2 className="w-4 h-4 text-mid-gray" />
				</button>
			</div>

			{/* Metadata */}
			{session.metadata && (
				<div className="px-4 py-2 text-xs text-mid-gray border-b border-mid-gray/10 space-y-1">
					{session.metadata.issue_ref && (
						<div className="flex items-center gap-1.5">
							<GitBranch className="w-3 h-3" />
							<span className="truncate">
								{session.metadata.issue_ref}
							</span>
						</div>
					)}
					{session.metadata.started_at && (
						<div className="flex items-center gap-1.5">
							<Clock className="w-3 h-3" />
							<span>
								{formatTimestamp(session.metadata.started_at)}
							</span>
						</div>
					)}
				</div>
			)}

			{/* Output preview */}
			<div
				className="flex-1 p-3 bg-black/30 min-h-[120px] max-h-[200px] overflow-hidden relative cursor-pointer hover:bg-black/40 transition-colors"
				onClick={(e) => {
					e.preventDefault();
					e.stopPropagation();
					onExpand();
				}}
				role="button"
				tabIndex={0}
				onKeyDown={(e) => {
					if (e.key === 'Enter' || e.key === ' ') {
						e.preventDefault();
						onExpand();
					}
				}}>
				{loadingOutput && !output ? (
					<div className="flex items-center justify-center h-full pointer-events-none">
						<Loader2 className="w-4 h-4 animate-spin text-mid-gray" />
					</div>
				) : (
					<pre className="text-xs font-mono text-green-400/80 whitespace-pre-wrap break-all overflow-hidden pointer-events-none select-none">
						{output || t('devops.sessions.noOutput')}
					</pre>
				)}
				{/* Gradient fade at bottom */}
				<div className="absolute bottom-0 left-0 right-0 h-8 bg-gradient-to-t from-black/50 to-transparent pointer-events-none" />
			</div>

			{/* Actions */}
			<div className="flex items-center gap-2 p-3 border-t border-mid-gray/20">
				<button
					onClick={handleOpenInTerminal}
					className="flex-1 flex items-center justify-center gap-1.5 px-3 py-1.5 text-xs font-medium rounded bg-logo-primary/20 hover:bg-logo-primary/30 text-logo-primary transition-colors">
					<ExternalLink className="w-3 h-3" />
					{t('devops.sessions.openTerminal')}
				</button>
				{/* Show restart button for stopped sessions with issue metadata */}
				{session.status === 'Stopped' &&
					session.metadata?.issue_ref && (
						<button
							onClick={() => onRestart(session.name)}
							disabled={isRestarting}
							className="flex items-center justify-center gap-1.5 px-3 py-1.5 text-xs font-medium rounded bg-yellow-500/20 hover:bg-yellow-500/30 text-yellow-400 transition-colors disabled:opacity-50"
							title={t(
								'devops.sessions.restartAgent',
								'Restart the agent in this session',
							)}>
							{isRestarting ? (
								<Loader2 className="w-3 h-3 animate-spin" />
							) : (
								<RotateCcw className="w-3 h-3" />
							)}
							{t('devops.sessions.restart', 'Restart')}
						</button>
					)}
				<button
					onClick={() => onKill(session.name)}
					disabled={isKilling}
					className="flex items-center justify-center gap-1.5 px-3 py-1.5 text-xs font-medium rounded bg-red-500/20 hover:bg-red-500/30 text-red-400 transition-colors disabled:opacity-50">
					{isKilling ? (
						<Loader2 className="w-3 h-3 animate-spin" />
					) : (
						<Trash2 className="w-3 h-3" />
					)}
					{t('devops.sessions.kill')}
				</button>
			</div>
		</div>
	);
};

interface ExpandedSessionViewProps {
	sessionName: string;
	onClose: () => void;
	onKill: (name: string) => void;
	isKilling: boolean;
	onRestart: (name: string) => void;
	isRestarting: boolean;
}

const ExpandedSessionView: React.FC<ExpandedSessionViewProps> = ({
	sessionName,
	onClose,
	onKill,
	isKilling,
	onRestart,
	isRestarting,
}) => {
	const { t } = useTranslation();
	const [isPressing, setIsPressing] = useState(false);
	const messageBusy = useSessionMessages(
		(s) => messageOf(s, sessionName).busy,
	);
	const isSending = isPressing || messageBusy;

	// Get the current session data from the store to keep it fresh
	const sessions = useDevOpsStore((state) => state.sessions);
	const session = useMemo(
		() => sessions.find((s) => s.name === sessionName),
		[sessions, sessionName],
	);

	const handleSendKeys = async (keys: string) => {
		if (isSending) return;
		setIsPressing(true);
		try {
			await commands.sendTmuxKeys(sessionName, keys);
		} catch (err) {
			console.error('Failed to send keys:', err);
		} finally {
			setIsPressing(false);
		}
	};

	const getStatusColor = (status: string) => {
		switch (status) {
			case 'Running':
				return 'text-green-400 bg-green-500/20';
			case 'Stopped':
				return 'text-yellow-400 bg-yellow-500/20';
			default:
				return 'text-gray-400 bg-gray-500/20';
		}
	};

	const getAgentIcon = (agentType?: string) => {
		switch (agentType) {
			case 'claude':
				return <Bot className="w-5 h-5" />;
			default:
				return <Terminal className="w-5 h-5" />;
		}
	};

	const formatTimestamp = (timestamp: string) => {
		try {
			const date = new Date(timestamp);
			return date.toLocaleString();
		} catch {
			return timestamp;
		}
	};

	const handleOpenInTerminal = async () => {
		try {
			await commands.attachTmuxSession(sessionName);
		} catch (err) {
			console.error('Failed to attach to session:', err);
		}
	};

	// Close on escape key
	useEffect(() => {
		const handleKeyDown = (e: KeyboardEvent) => {
			if (e.key === 'Escape') {
				onClose();
			}
		};
		window.addEventListener('keydown', handleKeyDown);
		return () => window.removeEventListener('keydown', handleKeyDown);
	}, [onClose]);

	// If session no longer exists, close the modal
	useEffect(() => {
		if (!session) {
			onClose();
		}
	}, [session, onClose]);

	// Don't render if session doesn't exist
	if (!session) {
		return null;
	}

	return (
		<div
			className="fixed inset-0 bg-black/60 backdrop-blur-sm z-50 flex items-center justify-center p-6"
			onClick={onClose}>
			<div
				className="bg-background border border-mid-gray/30 rounded-xl w-full max-w-4xl max-h-[90vh] flex flex-col overflow-hidden shadow-2xl"
				onClick={(e) => e.stopPropagation()}>
				{/* Header */}
				<div className="flex items-center gap-4 p-4 border-b border-mid-gray/20">
					<div
						className={`p-2 rounded-lg ${getStatusColor(session.status)}`}>
						{session.status === 'Running' ? (
							<Play className="w-5 h-5" />
						) : (
							<Square className="w-5 h-5" />
						)}
					</div>
					<div className="flex-1 min-w-0">
						<div className="flex items-center gap-2">
							<code className="font-semibold text-lg">
								{session.name}
							</code>
							{session.attached && (
								<span className="text-xs px-2 py-1 rounded bg-green-500/20 text-green-400">
									{t('devops.sessions.attached')}
								</span>
							)}
						</div>
						{session.metadata?.agent_type && (
							<div className="flex items-center gap-1.5 text-sm text-mid-gray mt-1">
								{getAgentIcon(session.metadata.agent_type)}
								<span>{session.metadata.agent_type}</span>
							</div>
						)}
					</div>
					<button
						onClick={onClose}
						className="p-2 rounded-lg hover:bg-mid-gray/20 transition-colors"
						type="button">
						<X className="w-5 h-5" />
					</button>
				</div>

				{/* Metadata bar */}
				<div className="flex items-center gap-6 px-4 py-3 bg-mid-gray/5 border-b border-mid-gray/10 text-sm text-mid-gray">
					{session.metadata?.issue_ref && (
						<div className="flex items-center gap-2">
							<GitBranch className="w-4 h-4" />
							<span>{session.metadata.issue_ref}</span>
						</div>
					)}
					{session.metadata?.started_at && (
						<div className="flex items-center gap-2">
							<Clock className="w-4 h-4" />
							<span
								title={t(
									'devops.sessions.startedAt',
									'Started at',
								)}>
								{formatTimestamp(session.metadata.started_at)}
							</span>
						</div>
					)}
					{session.metadata?.worktree && (
						<div className="flex items-center gap-2 truncate">
							<Terminal className="w-4 h-4 shrink-0" />
							<span className="truncate">
								{session.metadata.worktree}
							</span>
						</div>
					)}
				</div>

				{/* Live terminal attached to the tmux session */}
				<div className="h-[50vh] min-h-[300px] shrink-0">
					<SessionTerminal sessionName={sessionName} />
				</div>

				{/* Send message input */}
				<div className="flex flex-col gap-2 px-4 py-3 bg-mid-gray/10 border-t border-mid-gray/20 shrink-0">
					{/* Quick action buttons */}
					<div className="flex items-center gap-1.5">
						<span className="text-xs text-mid-gray/70 mr-1">
							{t('devops.sessions.quickKeys', 'Quick keys:')}
						</span>
						<button
							onClick={() => handleSendKeys('Enter')}
							disabled={isSending}
							className="flex items-center gap-1 px-2 py-1 text-xs rounded bg-mid-gray/20 hover:bg-mid-gray/30 transition-colors disabled:opacity-50"
							type="button"
							title="Enter">
							<CornerDownLeft className="w-3 h-3" />
							Enter
						</button>
						<button
							onClick={() => handleSendKeys('C-c')}
							disabled={isSending}
							className="flex items-center gap-1 px-2 py-1 text-xs rounded bg-red-500/20 hover:bg-red-500/30 text-red-400 transition-colors disabled:opacity-50"
							type="button"
							title="Ctrl+C (Cancel)">
							<XCircle className="w-3 h-3" />
							Ctrl+C
						</button>
						<button
							onClick={() => handleSendKeys('Escape')}
							disabled={isSending}
							className="flex items-center gap-1 px-2 py-1 text-xs rounded bg-mid-gray/20 hover:bg-mid-gray/30 transition-colors disabled:opacity-50"
							type="button"
							title="Escape">
							Esc
						</button>
						<button
							onClick={() => handleSendKeys('Up')}
							disabled={isSending}
							className="flex items-center justify-center p-1 text-xs rounded bg-mid-gray/20 hover:bg-mid-gray/30 transition-colors disabled:opacity-50"
							type="button"
							title="Up Arrow">
							<ArrowUp className="w-3 h-3" />
						</button>
						<button
							onClick={() => handleSendKeys('Down')}
							disabled={isSending}
							className="flex items-center justify-center p-1 text-xs rounded bg-mid-gray/20 hover:bg-mid-gray/30 transition-colors disabled:opacity-50"
							type="button"
							title="Down Arrow">
							<ArrowDown className="w-3 h-3" />
						</button>
						<button
							onClick={() => handleSendKeys('BSpace')}
							disabled={isSending}
							className="flex items-center gap-1 px-2 py-1 text-xs rounded bg-mid-gray/20 hover:bg-mid-gray/30 transition-colors disabled:opacity-50"
							type="button"
							title="Backspace">
							<Delete className="w-3 h-3" />
						</button>
					</div>
					<SessionMessageBox sessionName={sessionName} />
				</div>

				{/* Actions */}
				<div className="flex items-center justify-between gap-4 p-4 border-t border-mid-gray/20">
					<div className="flex items-center gap-2">
						<button
							onClick={handleOpenInTerminal}
							className="flex items-center gap-2 px-4 py-2 text-sm font-medium rounded-lg bg-logo-primary hover:bg-logo-primary/80 text-white transition-colors"
							type="button">
							<ExternalLink className="w-4 h-4" />
							{t('devops.sessions.openTerminal')}
						</button>
						{/* Show restart button for stopped sessions with issue metadata */}
						{session.status === 'Stopped' &&
							session.metadata?.issue_ref && (
								<button
									onClick={() => onRestart(session.name)}
									disabled={isRestarting}
									className="flex items-center gap-2 px-4 py-2 text-sm font-medium rounded-lg bg-yellow-500/20 hover:bg-yellow-500/30 text-yellow-400 transition-colors disabled:opacity-50"
									type="button"
									title={t(
										'devops.sessions.restartAgent',
										'Restart the agent in this session',
									)}>
									{isRestarting ? (
										<Loader2 className="w-4 h-4 animate-spin" />
									) : (
										<RotateCcw className="w-4 h-4" />
									)}
									{t('devops.sessions.restart', 'Restart')}
								</button>
							)}
					</div>
					<div className="flex items-center gap-2">
						<button
							onClick={onClose}
							className="flex items-center gap-2 px-4 py-2 text-sm font-medium rounded-lg bg-mid-gray/20 hover:bg-mid-gray/30 transition-colors"
							type="button">
							<Minimize2 className="w-4 h-4" />
							{t('devops.sessions.collapse')}
						</button>
						<button
							onClick={() => onKill(session.name)}
							disabled={isKilling}
							className="flex items-center gap-2 px-4 py-2 text-sm font-medium rounded-lg bg-red-500/20 hover:bg-red-500/30 text-red-400 transition-colors disabled:opacity-50"
							type="button">
							{isKilling ? (
								<Loader2 className="w-4 h-4 animate-spin" />
							) : (
								<Trash2 className="w-4 h-4" />
							)}
							{t('devops.sessions.kill')}
						</button>
					</div>
				</div>
			</div>
		</div>
	);
};


function useRestartAgent() {
	const { t } = useTranslation();
	const refreshSessions = useDevOpsStore((state) => state.refreshSessions);
	const [restartingSession, setRestartingSession] = useState<string | null>(
		null,
	);
	const restart = async (sessionName: string) => {
		setRestartingSession(sessionName);
		try {
			const result = await commands.restartAgentInSession(sessionName);
			if (result.status === 'ok') {
				toast.success(
					t('devops.sessions.restartSuccess', 'Agent Restarted'),
					t(
						'devops.sessions.restartSuccessMessage',
						'The agent has been restarted in session {{session}}',
						{ session: sessionName },
					),
				);
				// Refresh to update status
				await refreshSessions(false);
			} else {
				toast.error(
					t('devops.sessions.restartError', 'Failed to Restart'),
					result.error,
				);
			}
		} catch (err) {
			toast.error(
				t('devops.sessions.restartError', 'Failed to Restart'),
				err instanceof Error ? err.message : String(err),
			);
		} finally {
			setRestartingSession(null);
		}
	};

	return { restartingSession, restart };
}

/** The session modal, opened from the sessions grid or the board's at-work strip. */
export const SessionModalHost: React.FC = () => {
	const openSession = useDevOpsStore((s) => s.openSession);
	const setOpenSession = useDevOpsStore((s) => s.setOpenSession);
	const killSession = useDevOpsStore((s) => s.killSession);
	const killingSession = useDevOpsStore((s) => s.killingSession);
	const { restartingSession, restart } = useRestartAgent();
	if (!openSession) return null;
	return (
		<ExpandedSessionView
			key={openSession}
			sessionName={openSession}
			onClose={() => setOpenSession(null)}
			onKill={(name) => {
				void killSession(name);
				setOpenSession(null);
			}}
			isKilling={killingSession === openSession}
			onRestart={restart}
			isRestarting={restartingSession === openSession}
		/>
	);
};

export const TmuxSessionsGrid: React.FC = () => {
	const { t } = useTranslation();
	const setExpandedSessionName = useDevOpsStore((s) => s.setOpenSession);
	const [isStartingMaster, setIsStartingMaster] = useState(false);

	const sessions = useDevOpsStore((state) => state.sessions);
	const isLoading = useDevOpsStore((state) => state.sessionsLoading);
	const isTmuxRunning = useDevOpsStore((state) => state.isTmuxRunning);
	const error = useDevOpsStore((state) => state.sessionsError);
	const killingSession = useDevOpsStore((state) => state.killingSession);

	const refreshSessions = useDevOpsStore((state) => state.refreshSessions);
	const killSession = useDevOpsStore((state) => state.killSession);

	// Count stopped sessions that can be restarted
	const stoppedSessions = sessions.filter(
		(s) => s.status === 'Stopped' && s.metadata?.issue_ref,
	);

	const { restartingSession, restart: handleRestartAgent } = useRestartAgent();

	// Handler for recovering all stopped sessions
	const handleRecoverAll = async () => {
		try {
			const result = await commands.recoverAllAgentSessions(true, false);
			if (result.status === 'ok') {
				const succeeded = result.data.filter((r) => r.success).length;
				const failed = result.data.filter((r) => !r.success).length;
				if (succeeded > 0) {
					toast.success(
						t(
							'devops.sessions.recoverySuccess',
							'Recovery Complete',
						),
						t(
							'devops.sessions.recoverySuccessMessage',
							'Restarted {{count}} agent(s)',
							{ count: succeeded },
						),
					);
				}
				if (failed > 0) {
					toast.warning(
						t('devops.sessions.recoveryPartial', 'Some Failed'),
						t(
							'devops.sessions.recoveryPartialMessage',
							'{{count}} agent(s) could not be restarted',
							{ count: failed },
						),
					);
				}
				await refreshSessions(false);
			} else {
				toast.error(
					t('devops.sessions.recoveryError', 'Recovery Failed'),
					result.error,
				);
			}
		} catch (err) {
			toast.error(
				t('devops.sessions.recoveryError', 'Recovery Failed'),
				err instanceof Error ? err.message : String(err),
			);
		}
	};

	const heading = sessionsHeading(sessions);
	const master = sessions.find((s) => s.name === MASTER_SESSION_NAME);
	const isMasterRunning = master?.status === 'Running';
	const orderedSessions = useMemo(
		() => [
			...sessions.filter((s) => s.name === MASTER_SESSION_NAME),
			...sessions.filter((s) => s.name !== MASTER_SESSION_NAME),
		],
		[sessions],
	);

	const handleStartMaster = async () => {
		setIsStartingMaster(true);
		try {
			const repo = (await loadActiveRepo()) ?? DEFAULT_REPO;
			const checkout = await resolveCheckout(repo);
			if (!checkout) {
				toast.error(
					t('devops.master.error.start', 'Could not start the master'),
					t('devops.master.error.noCheckout', 'No local clone of {{repo}} found', {
						repo,
					}),
				);
				return;
			}
			const result = await commands.startMasterSession(repo, checkout, 'claude');
			if (result.status === 'error') {
				toast.error(
					t('devops.master.error.start', 'Could not start the master'),
					result.error,
				);
				return;
			}
			await refreshSessions(false);
			toast.success(
				t('devops.master.started', 'Master started'),
				t('devops.master.startedMessage', 'Coordinating {{repo}} from {{path}}', {
					repo,
					path: checkout,
				}),
			);
		} catch (err) {
			toast.error(
				t('devops.master.error.start', 'Could not start the master'),
				err instanceof Error ? err.message : String(err),
			);
		} finally {
			setIsStartingMaster(false);
		}
	};

	const masterButton = (
		<button
			onClick={handleStartMaster}
			disabled={isStartingMaster}
			className="flex items-center gap-2 px-4 py-2 text-sm font-medium rounded-lg bg-logo-primary hover:bg-logo-primary/80 text-white transition-colors disabled:opacity-50">
			{isStartingMaster ? (
				<Loader2 className="w-4 h-4 animate-spin" />
			) : (
				<Crown className="w-4 h-4" />
			)}
			{master
				? t('devops.master.restart', 'Restart Master')
				: t('devops.master.start', 'Start Master')}
		</button>
	);

	// Error state
	if (error && sessions.length === 0) {
		return (
			<div className="flex flex-col items-center justify-center py-16 text-center">
				<AlertCircle className="w-12 h-12 text-red-400 mb-4" />
				<p className="text-red-400 mb-4">{error}</p>
				<button
					onClick={() => refreshSessions(true)}
					className="flex items-center gap-2 px-4 py-2 rounded bg-mid-gray/20 hover:bg-mid-gray/30 transition-colors">
					<RefreshCcw className="w-4 h-4" />
					{t('devops.refresh')}
				</button>
			</div>
		);
	}

	// tmux not running
	if (!isTmuxRunning && !isLoading) {
		return (
			<div className="flex flex-col items-center justify-center py-16 text-center">
				<Terminal className="w-16 h-16 text-mid-gray/30 mb-4" />
				<p className="text-lg text-mid-gray mb-2">
					{t('devops.sessions.tmuxNotRunning')}
				</p>
				<p className="text-sm text-mid-gray/70 max-w-md">
					{t('devops.sessions.tmuxNotRunningHint')}
				</p>
			</div>
		);
	}

	// Loading state
	if (isLoading && sessions.length === 0) {
		return (
			<div className="flex items-center justify-center py-16">
				<Loader2 className="w-8 h-8 animate-spin text-logo-primary" />
			</div>
		);
	}

	// No sessions
	if (sessions.length === 0) {
		return (
			<div className="flex flex-col items-center justify-center py-16 text-center">
				<Terminal className="w-16 h-16 text-mid-gray/30 mb-4" />
				<p className="text-lg text-mid-gray mb-2">
					{t('devops.sessions.noSessions')}
				</p>
				<p className="text-sm text-mid-gray/70 max-w-md mb-6">
					{t('devops.sessions.noSessionsHint')}
				</p>
				{masterButton}
			</div>
		);
	}

	return (
		<>
			<div className="space-y-4">
				{error && <SessionsTrouble error={error} />}
				{/* Recovery banner for stopped sessions */}
				{stoppedSessions.length > 0 && (
					<div className="flex items-center gap-3 p-3 rounded-lg bg-yellow-500/10 border border-yellow-500/20">
						<AlertTriangle className="w-5 h-5 text-yellow-400 shrink-0" />
						<div className="flex-1">
							<p className="text-sm text-yellow-400 font-medium">
								{t(
									'devops.sessions.stoppedAgents',
									'{{count}} stopped agent(s) detected',
									{ count: stoppedSessions.length },
								)}
							</p>
							<p className="text-xs text-yellow-400/70">
								{t(
									'devops.sessions.stoppedAgentsHint',
									'These sessions have agents that stopped. You can restart them to continue work.',
								)}
							</p>
						</div>
						<button
							onClick={handleRecoverAll}
							disabled={restartingSession !== null}
							className="flex items-center gap-1.5 px-3 py-1.5 text-sm font-medium rounded-lg bg-yellow-500/20 hover:bg-yellow-500/30 text-yellow-400 transition-colors disabled:opacity-50">
							{restartingSession !== null ? (
								<Loader2 className="w-4 h-4 animate-spin" />
							) : (
								<RotateCcw className="w-4 h-4" />
							)}
							{t('devops.sessions.restartAll', 'Restart All')}
						</button>
					</div>
				)}

				{/* Epic Monitor - Supervisor for sub-agents */}
				<EpicMonitor />
				<UnionizeButton />

				{/* Header */}
				<div className="flex items-center justify-between">
					<div className="flex items-center gap-2">
						<span className="text-sm text-mid-gray">
							{t(heading.key, {
								count: heading.count,
								reviewers: heading.reviewers,
							})}
							{heading.research > 0 &&
								t('devops.board.andResearch', { count: heading.research })}
						</span>
						{isLoading && (
							<Loader2 className="w-4 h-4 animate-spin text-mid-gray" />
						)}
					</div>
					<div className="flex items-center gap-2">
						{!isMasterRunning && masterButton}
						<button
							onClick={() => refreshSessions(false)}
							disabled={isLoading}
							className="flex items-center gap-1.5 px-3 py-1.5 text-sm rounded hover:bg-mid-gray/20 transition-colors disabled:opacity-50">
							<RefreshCcw
								className={`w-4 h-4 ${isLoading ? 'animate-spin' : ''}`}
							/>
							{t('devops.refresh')}
						</button>
					</div>
				</div>

				{/* Bento grid */}
				<div className="grid grid-cols-1 md:grid-cols-2 gap-4">
					{orderedSessions.map((session) => (
						<SessionCard
							key={session.name}
							session={session}
							onKill={killSession}
							isKilling={killingSession === session.name}
							onExpand={() =>
								setExpandedSessionName(session.name)
							}
							onRestart={handleRestartAgent}
							isRestarting={restartingSession === session.name}
						/>
					))}
				</div>
			</div>

		</>
	);
};
