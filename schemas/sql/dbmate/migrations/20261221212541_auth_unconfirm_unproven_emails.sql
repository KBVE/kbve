-- migrate:up

-- An address auto-confirmed at sign-up, with no confirmation mail, invite,
-- completed recovery or email change, or verified provider login that the
-- account began with or that has no password beside it, goes back to
-- unconfirmed: GoTrue then drops its password and other identities on the
-- owner's next provider sign-in (RemoveUnconfirmedIdentities), and refuses its
-- password until the address is confirmed. Sessions already issued keep
-- refreshing.
-- Issue: kbve/workspace#330

UPDATE auth.users u
   SET email_confirmed_at = NULL
 WHERE u.email_confirmed_at IS NOT NULL
   AND u.email IS NOT NULL
   AND u.confirmation_sent_at IS NULL
   AND u.invited_at IS NULL
   AND NOT u.is_sso_user
   AND NOT u.is_anonymous
   -- A used recovery link empties the token and keeps recovery_sent_at.
   AND NOT (u.recovery_sent_at IS NOT NULL AND coalesce(u.recovery_token, '') = '')
   -- A new password then nulls recovery_sent_at; the link's login is the only one logged without traits.
   AND NOT EXISTS (
       SELECT 1 FROM auth.audit_log_entries a
        WHERE a.payload->>'actor_id' = u.id::text
          AND a.payload->>'action' = 'login'
          AND a.payload->'traits' IS NULL
          AND lower(a.payload->>'actor_username') = lower(u.email)
   )
   -- The email identity is verified by a mailed link or a completed email change, never by auto-confirm.
   -- A provider linked into an older account proves the mailbox, not the password already on it.
   AND NOT EXISTS (
       SELECT 1 FROM auth.identities i
        WHERE i.user_id = u.id
          AND lower(i.identity_data->>'email') = lower(u.email)
          AND (i.identity_data->>'email_verified')::boolean IS TRUE
          AND (i.provider = 'email'
               OR coalesce(u.encrypted_password, '') = ''
               OR i.created_at < u.created_at + interval '5 seconds')
   );

-- migrate:down

-- The cleared stamps recorded no proof, so there is nothing to put back.
SELECT 1;
