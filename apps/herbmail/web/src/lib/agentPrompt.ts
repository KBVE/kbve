import { MAIL_ENDPOINTS } from '@kbve/astro/mail/client';

/// What a person pastes into their coding agent. One source for the docs page,
/// the front page and llms.txt, so the three never disagree with the API.
export const AGENT_PROMPT = `You have access to my herbmail inbox (username@herbmail.com) through its HTTP API.

Base URL: https://herbmail.com (kbve.com serves the same API at the same paths)
Auth: send my API key as "Authorization: Bearer kbve_...". I create it under Developer access on https://herbmail.com/profile/ with "Read mail" and, if you should reply, "Send replies". It lasts until I revoke it; a 401 means it was revoked, a 403 means it lacks the scope for that call.

Endpoints:
${MAIL_ENDPOINTS.map((e) => `- ${e.method} ${e.path}: ${e.summary}`).join('\n')}

Rules:
- Reply-only: you can send only to an address that has written to me first. Set in_reply_to to the message_id you are answering.
- Plain text only, no attachments, up to 64 KiB. The From address is always mine.
- Refusals are JSON {"error": "..."}: 403 not_a_reply, self, no_username or a missing key scope; 429 means sending is paused, wait for the Retry-After header.
- Read body.reply_text for what a person actually wrote; body.text carries the whole quoted chain.
- Mail is kept 90 days.
- Check for new mail no more than once a minute, or better, have me add a webhook on my profile so new mail is pushed to you (signed; see https://herbmail.com/guides/webhooks/). Ask me before sending anything I did not ask for.`;
