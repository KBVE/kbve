import { useEffect, useState } from 'react';
import { Loader2, Send } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { commands, type SessionChoice } from '@/bindings';
import { messageOf, useSessionMessages } from '@/stores/sessionMessages';

const CHOICE_POLL_MS = 2000;

function useSessionChoice(sessionName: string, busy: boolean) {
	const [choice, setChoice] = useState<SessionChoice | null>(null);
	useEffect(() => {
		if (busy) return;
		let live = true;
		let timer: ReturnType<typeof setTimeout>;
		const look = async () => {
			const result = await commands
				.getSessionChoice(sessionName)
				.catch(() => null);
			if (!live) return;
			setChoice(result?.status === 'ok' ? result.data : null);
			timer = setTimeout(look, CHOICE_POLL_MS);
		};
		void look();
		return () => {
			live = false;
			clearTimeout(timer);
		};
	}, [sessionName, busy]);
	return choice;
}

/** Messages to a session's agent, and apart from them the options of a prompt it waits on. */
export const SessionMessageBox: React.FC<{ sessionName: string }> = ({
	sessionName,
}) => {
	const { t } = useTranslation();
	const { text, busy, outcome, unsure } = useSessionMessages((s) =>
		messageOf(s, sessionName),
	);
	const write = useSessionMessages((s) => s.write);
	const send = useSessionMessages((s) => s.send);
	const answer = useSessionMessages((s) => s.answer);
	const dismiss = useSessionMessages((s) => s.dismiss);
	const choice = useSessionChoice(sessionName, busy);

	return (
		<>
			{choice && (
				<div
					role="group"
					aria-label={t('devops.sessions.choice.title')}
					className="flex flex-col gap-2 p-3 rounded-lg border border-yellow-500/30 bg-yellow-500/10">
					<span className="text-xs font-medium text-yellow-400">
						{t('devops.sessions.choice.title')}
					</span>
					<pre className="max-h-32 overflow-auto text-xs font-mono whitespace-pre-wrap break-words">
						{choice.question.join('\n')}
					</pre>
					{choice.options.length === 0 && (
						<span className="text-xs text-mid-gray">
							{t('devops.sessions.choice.noNumbers')}
						</span>
					)}
					<div className="flex flex-col items-start gap-1">
						{choice.options.map((o) => (
							<button
								key={o.number}
								type="button"
								disabled={busy}
								onClick={() =>
									void answer(sessionName, choice, o.number)
								}
								className="px-2 py-1 text-xs text-left rounded bg-mid-gray/20 hover:bg-mid-gray/30 transition-colors disabled:opacity-50">
								{o.number}. {o.label}
							</button>
						))}
					</div>
				</div>
			)}
			<div className="flex items-center gap-2">
				<input
					type="text"
					value={text}
					onChange={(e) => write(sessionName, e.target.value)}
					onKeyDown={(e) => {
						if (
							e.key === 'Enter' &&
							!e.shiftKey &&
							!e.nativeEvent.isComposing
						) {
							e.preventDefault();
							void send(sessionName);
						}
					}}
					placeholder={t('devops.sessions.sendPlaceholder')}
					className="flex-1 px-3 py-2 text-sm bg-background border border-mid-gray/30 rounded-lg focus:outline-none focus:border-logo-primary/50 placeholder:text-mid-gray/50 text-ink"
					disabled={busy}
				/>
				<button
					onClick={() => void send(sessionName)}
					disabled={busy || !text.trim()}
					className="flex items-center justify-center p-2.5 rounded-lg bg-logo-primary hover:bg-logo-primary/80 text-white transition-colors disabled:opacity-50 disabled:cursor-not-allowed"
					type="button"
					title={t('devops.sessions.send')}>
					{busy ? (
						<Loader2 className="w-5 h-5 animate-spin" />
					) : (
						<Send className="w-5 h-5" />
					)}
				</button>
			</div>
			<div role="status" className="text-xs break-words">
				{outcome?.state === 'sent' && (
					<span className="text-green-400">
						{t('devops.sessions.delivery.sent')}
					</span>
				)}
				{outcome?.state === 'not_sent' && (
					<span className="text-red-400">
						{t('devops.sessions.delivery.notSent', {
							reason: outcome.reason,
						})}
					</span>
				)}
				{outcome?.state === 'unknown' && (
					<span className="text-yellow-400">
						{t('devops.sessions.delivery.unknown', {
							reason: outcome.reason,
						})}
					</span>
				)}
				{unsure.map((m) => (
					<div key={m.id} className="mt-1 flex items-start gap-2">
						<div className="flex-1 min-w-0">
							<span className="text-yellow-400">
								{t('devops.sessions.delivery.unknown', {
									reason: m.reason,
								})}
							</span>
							<p className="max-h-24 overflow-auto font-mono text-mid-gray select-text">
								{m.text}
							</p>
						</div>
						<button
							type="button"
							onClick={() => dismiss(sessionName, m.id)}
							className="px-2 py-1 rounded bg-mid-gray/20 hover:bg-mid-gray/30 transition-colors">
							{t('devops.sessions.delivery.dismiss')}
						</button>
					</div>
				))}
			</div>
		</>
	);
};
