import { PROVIDERS } from '../auth';
import { DEFAULT_CHANNEL } from '../lib/store';

const SEND_ICON = 'M5 12h13m-6-6 6 6-6 6';
const DEFAULT_WS_URL = 'wss://chat.kbve.com/ws';

const attr = (s: string) =>
	s.replace(/&/g, '&amp;').replace(/"/g, '&quot;').replace(/</g, '&lt;');

/** The room's markup, which `mountChatRoom` binds to; every host renders this. */
export function chatRoomMarkup(wsUrl: string = DEFAULT_WS_URL): string {
	const channelName = DEFAULT_CHANNEL.replace(/^#/, '');
	return `<div
	class="kbve-chat"
	id="kbve-chat-root"
	data-ws-url="${attr(wsUrl)}"
	data-auth="anon">
	<header class="kbve-chat__topbar">
		<button
			type="button"
			class="kbve-chat__icon-btn kbve-chat__rail-toggle"
			data-target="rail"
			aria-controls="kbve-chat-rail"
			aria-label="Toggle channels">
			<svg viewBox="0 0 24 24" width="18" height="18" aria-hidden="true">
				<path
					d="M4 7h16M4 12h16M4 17h10"
					fill="none"
					stroke="currentColor"
					stroke-width="2"
					stroke-linecap="round"></path>
			</svg>
		</button>

		<div class="kbve-chat__channel-head">
			<span class="kbve-chat__channel-head-hash" aria-hidden="true">#</span>
			<h1 class="kbve-chat__channel-head-name" data-chat="channel-name">
				${channelName}
			</h1>
			<span class="kbve-chat__channel-head-topic" data-chat="channel-topic" hidden
			></span>
			<span class="kbve-chat__channel-head-count" data-chat="channel-count"></span>
		</div>

		<div class="kbve-chat__topbar-spacer"></div>

		<div class="kbve-chat__status" data-chat="status" data-auth-only>
			<span
				class="kbve-chat__status-dot kbve-chat__status-dot--connecting"
				data-chat="status-dot"></span>
			<span data-chat="status-label">Connecting…</span>
		</div>
		<button
			type="button"
			class="kbve-chat__btn"
			data-chat="status-btn"
			data-auth-only
			disabled>Connect</button>
		<span class="kbve-chat__me-avatar" data-chat="me-avatar" data-auth-only></span>

		<button
			type="button"
			class="kbve-chat__icon-btn kbve-chat__users-toggle"
			data-target="users"
			aria-controls="kbve-chat-users"
			aria-label="Toggle members">
			<svg viewBox="0 0 24 24" width="18" height="18" aria-hidden="true">
				<path
					d="M16 19v-1a4 4 0 0 0-4-4H6a4 4 0 0 0-4 4v1M9 10a3 3 0 1 0 0-6 3 3 0 0 0 0 6m13 9v-1a4 4 0 0 0-3-3.87M16 4.13a3 3 0 0 1 0 5.74"
					fill="none"
					stroke="currentColor"
					stroke-width="2"
					stroke-linecap="round"
					stroke-linejoin="round"></path>
			</svg>
		</button>
	</header>

	<aside class="kbve-chat__rail" id="kbve-chat-rail" data-panel="rail">
		<div class="kbve-chat__rail-head">
			<span class="kbve-chat__rail-label">Channels</span>
			<button
				type="button"
				class="kbve-chat__icon-btn"
				data-chat="join-toggle"
				title="Join channel"
				aria-label="Join channel">+</button>
		</div>
		<form data-chat="join-form" hidden>
			<input
				type="text"
				placeholder="#channel"
				class="kbve-chat__rail-input"
				data-chat="join-input"
			/>
		</form>
		<div class="kbve-chat__rail-list" data-chat="channels">
			<div
				class="kbve-chat__channel-row kbve-chat__channel-row--active"
				data-key="${DEFAULT_CHANNEL}">
				<button
					type="button"
					class="kbve-chat__channel-item kbve-chat__channel-item--active"
					data-channel="${DEFAULT_CHANNEL}">
					<span class="kbve-chat__channel-item-hash" aria-hidden="true">#</span>
					<span class="kbve-chat__channel-item-name">${channelName}</span>
				</button>
			</div>
		</div>
		<button
			type="button"
			class="kbve-chat__me"
			data-chat="me"
			data-auth-only
			title="Open your profile">
			<span class="kbve-chat__user-avatar-wrap">
				<span class="kbve-chat__me-panel-avatar" data-chat="me-panel-avatar"></span>
				<span
					class="kbve-chat__user-presence kbve-chat__user-presence--connecting"
					data-chat="me-presence"></span>
			</span>
			<span class="kbve-chat__me-text">
				<span class="kbve-chat__me-nick" data-chat="me-nick"></span>
				<span class="kbve-chat__me-status" data-chat="me-status">Connecting…</span>
			</span>
		</button>
	</aside>

	<section class="kbve-chat__main">
		<div class="kbve-chat__feed-wrap">
			<div
				class="kbve-chat__feed"
				data-chat="feed"
				role="log"
				aria-live="polite"
				aria-label="Messages in ${DEFAULT_CHANNEL}">
				<div class="kbve-chat__welcome" data-chat="welcome">
					<div class="kbve-chat__welcome-mark">#</div>
					<h2 class="kbve-chat__welcome-title" data-chat="welcome-title">
						Welcome to ${DEFAULT_CHANNEL}
					</h2>
					<p class="kbve-chat__welcome-topic" data-chat="welcome-topic">
						The start of ${DEFAULT_CHANNEL} on this device.
					</p>
				</div>
			</div>
			<button type="button" class="kbve-chat__jump" data-chat="jump" hidden>
				<span data-chat="jump-label"></span>
				<svg viewBox="0 0 24 24" width="14" height="14" aria-hidden="true">
					<path
						d="M12 5v14m-6-6 6 6 6-6"
						fill="none"
						stroke="currentColor"
						stroke-width="2"
						stroke-linecap="round"
						stroke-linejoin="round"></path>
				</svg>
			</button>
		</div>

		<div class="kbve-chat__banner" data-chat="banner" hidden>
			<span class="kbve-chat__banner-text" data-chat="banner-text"></span>
			<button type="button" class="kbve-chat__banner-btn" data-chat="banner-btn"
				>Reconnect</button>
		</div>

		<form class="kbve-chat__composer" data-chat="composer" data-auth-only>
			<div class="kbve-chat__typing" data-chat="typing" aria-live="polite"></div>
			<div class="kbve-chat__replying" data-chat="replying" hidden>
				<span class="kbve-chat__replying-label"
					>Replying to <strong data-chat="reply-nick"></strong></span>
				<span class="kbve-chat__replying-text" data-chat="reply-text"></span>
				<button
					type="button"
					class="kbve-chat__replying-close"
					data-chat="reply-close"
					aria-label="Cancel reply">×</button>
			</div>
			<div class="kbve-chat__composer-row">
				<span
					class="kbve-chat__composer-avatar kbve-chat__composer-avatar--initial"
					data-chat="composer-avatar"></span>
				<input
					type="text"
					class="kbve-chat__composer-input"
					data-chat="input"
					aria-label="Message ${DEFAULT_CHANNEL}"
					placeholder="Connecting…"
					autocomplete="off"
					disabled
				/>
				<button
					type="submit"
					class="kbve-chat__send"
					data-chat="send"
					aria-label="Send"
					disabled>
					<svg viewBox="0 0 24 24" width="18" height="18" aria-hidden="true">
						<path
							d="${SEND_ICON}"
							fill="none"
							stroke="currentColor"
							stroke-width="2.2"
							stroke-linecap="round"
							stroke-linejoin="round"></path>
					</svg>
				</button>
			</div>
		</form>

		<div class="kbve-chat__signin" data-chat="signin" data-anon-only>
			<div class="kbve-chat__overlay-card">
				<h2 class="kbve-chat__overlay-title">Sign in to chat</h2>
				<p class="kbve-chat__overlay-text" data-chat="signin-text" role="status">
					Pick a provider to join the IRC chat.
				</p>
				<div class="kbve-chat__overlay-actions">
					${PROVIDERS.map(({ id, label }) => `<button
								type="button"
								class="kbve-chat__overlay-btn kbve-chat__overlay-btn--primary"
								data-provider="${id}"
								data-label="${attr(label)}">
								<span class="kbve-chat__overlay-btn-lead">Continue with</span>
								${label}
							</button>`).join('')}
				</div>
			</div>
		</div>

		<div class="kbve-chat__overlay" data-chat="username" hidden>
			<form class="kbve-chat__overlay-card" data-chat="username-form">
				<h2 class="kbve-chat__overlay-title">Pick a username</h2>
				<p class="kbve-chat__overlay-text">
					One canonical username for every KBVE service. Letters, numbers,
					underscores. 3–24 characters.
				</p>
				<div class="kbve-chat__overlay-actions">
					<label class="kbve-chat__handle">
						<span aria-hidden="true">@</span>
						<input
							type="text"
							data-chat="username-input"
							placeholder="your_handle"
							maxlength="24"
							autocomplete="off"
							spellcheck="false"
							aria-label="Username"
						/>
					</label>
					<div class="kbve-chat__handle-hint" data-chat="username-hint">
						3–24 chars · letters, numbers, underscores
					</div>
					<div class="kbve-chat__handle-error" data-chat="username-error" hidden>
					</div>
					<button
						type="submit"
						class="kbve-chat__overlay-btn kbve-chat__overlay-btn--primary"
						data-chat="username-submit"
						disabled>Claim username</button>
				</div>
			</form>
		</div>
	</section>

	<aside class="kbve-chat__users" id="kbve-chat-users" data-panel="users">
		<div class="kbve-chat__users-head">
			<span class="kbve-chat__rail-label" data-chat="users-label">Online</span>
		</div>
		<div class="kbve-chat__users-list" data-chat="users">
			<div class="kbve-chat__empty-note" data-chat="users-empty">
				Members show once you are connected.
			</div>
		</div>
	</aside>

	<div data-chat="profile" hidden></div>
</div>
`;
}
