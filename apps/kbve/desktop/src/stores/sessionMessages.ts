import { create } from 'zustand';
import { createJSONStorage, persist } from 'zustand/middleware';
import { commands, type Delivery, type SessionChoice } from '@/bindings';

/** A message that may have arrived; out of the box, so Enter cannot repeat it. */
export interface UnsureMessage {
	id: string;
	text: string;
	reason: string;
}

export interface SessionMessage {
	text: string;
	busy: boolean;
	/** The message on its way. */
	sending: string | null;
	outcome: Delivery | null;
	/** Only `dismiss` takes one out. */
	unsure: UnsureMessage[];
}

const EMPTY: SessionMessage = {
	text: '',
	busy: false,
	sending: null,
	outcome: null,
	unsure: [],
};

const unsureOf = (text: string, reason: string): UnsureMessage => ({
	id: crypto.randomUUID(),
	text,
	reason,
});

interface SessionMessagesState {
	bySession: Record<string, SessionMessage>;
	write: (session: string, text: string) => void;
	send: (session: string) => Promise<void>;
	answer: (
		session: string,
		asked: SessionChoice,
		number: number,
	) => Promise<void>;
	dismiss: (session: string, id: string) => void;
}

type Kept = Record<string, Pick<SessionMessage, 'text' | 'sending' | 'unsure'>>;

/** After a reload nobody waits for a send that was on its way, so its outcome is unknown. */
function restored(kept: Kept): Record<string, SessionMessage> {
	return Object.fromEntries(
		Object.entries(kept).map(([session, { text, sending, unsure }]) => [
			session,
			sending === null
				? { ...EMPTY, text, unsure }
				: {
						...EMPTY,
						unsure: [
							...unsure,
							unsureOf(sending, 'the app was reloaded meanwhile'),
						],
					},
		]),
	);
}

async function delivered(
	call: ReturnType<typeof commands.sendSessionMessage>,
): Promise<Delivery> {
	try {
		const result = await call;
		if (result.status === 'ok') return result.data;
		return { state: 'unknown', reason: result.error };
	} catch (err) {
		return {
			state: 'unknown',
			reason: err instanceof Error ? err.message : String(err),
		};
	}
}

/** Kept outside the session view: a send can outlast it, and its text and outcome must not be lost. */
export const useSessionMessages = create<SessionMessagesState>()(
	persist(
		(set, get) => {
			const patch = (session: string, part: Partial<SessionMessage>) =>
				set((s) => ({
					bySession: {
						...s.bySession,
						[session]: { ...messageOf(s, session), ...part },
					},
				}));
			return {
				bySession: {},
				write: (session, text) => patch(session, { text }),
				send: async (session) => {
					const { text, busy } = messageOf(get(), session);
					const message = text.trim();
					if (!message || busy) return;
					patch(session, {
						busy: true,
						sending: message,
						outcome: null,
					});
					const outcome = await delivered(
						commands.sendSessionMessage(session, message),
					);
					const { unsure } = messageOf(get(), session);
					const isUnsure = outcome.state === 'unknown';
					patch(session, {
						busy: false,
						sending: null,
						outcome: isUnsure ? null : outcome,
						text: outcome.state === 'not_sent' ? text : '',
						unsure: isUnsure
							? [...unsure, unsureOf(message, outcome.reason)]
							: unsure,
					});
				},
				answer: async (session, asked, number) => {
					if (messageOf(get(), session).busy) return;
					patch(session, { busy: true, outcome: null });
					const outcome = await delivered(
						commands.answerSessionChoice(session, asked, number),
					);
					patch(session, { busy: false, outcome });
				},
				dismiss: (session, id) => {
					const { unsure } = messageOf(get(), session);
					patch(session, {
						unsure: unsure.filter((m) => m.id !== id),
					});
				},
			};
		},
		{
			name: 'kbve-session-messages',
			storage: createJSONStorage(() => sessionStorage),
			partialize: (s) => ({
				bySession: Object.fromEntries(
					Object.entries(s.bySession).map(
						([session, { text, sending, unsure }]) => [
							session,
							{ text, sending, unsure },
						],
					),
				),
			}),
			merge: (kept, now) => ({
				...now,
				bySession: restored(
					(kept as { bySession?: Kept } | undefined)?.bySession ?? {},
				),
			}),
		},
	),
);

export function messageOf(
	state: Pick<SessionMessagesState, 'bySession'>,
	session: string,
): SessionMessage {
	return state.bySession[session] ?? EMPTY;
}
