-- Companion test fixtures for 20261221212541_auth_unconfirm_unproven_emails.
-- Run via: ./test-migration.sh 20261221212541_auth_unconfirm_unproven_emails

-- SEED

DELETE FROM auth.audit_log_entries WHERE payload->>'actor_id' LIKE 'a3300000-%';
DELETE FROM auth.identities WHERE user_id::text LIKE 'a3300000-%';
DELETE FROM auth.users WHERE id::text LIKE 'a3300000-%';

INSERT INTO auth.users (id, instance_id, aud, role, email, encrypted_password,
                        email_confirmed_at, confirmation_sent_at, invited_at, created_at, updated_at)
VALUES
    -- auto-confirmed, password only
    ('a3300000-0000-0000-0000-000000000001', '00000000-0000-0000-0000-000000000000', 'authenticated', 'authenticated',
     't330-auto@example.com', 'x', now(), NULL, NULL, now(), now()),
    -- confirmed by mail
    ('a3300000-0000-0000-0000-000000000002', '00000000-0000-0000-0000-000000000000', 'authenticated', 'authenticated',
     't330-mailed@example.com', 'x', now(), now() - interval '1 hour', NULL, now(), now()),
    -- invited
    ('a3300000-0000-0000-0000-000000000003', '00000000-0000-0000-0000-000000000000', 'authenticated', 'authenticated',
     't330-invited@example.com', 'x', now(), NULL, now() - interval '1 hour', now(), now()),
    -- auto-confirmed with a password, later linked to a provider that verified the same address
    ('a3300000-0000-0000-0000-000000000004', '00000000-0000-0000-0000-000000000000', 'authenticated', 'authenticated',
     't330-linked@example.com', 'x', now(), NULL, NULL, now() - interval '1 day', now()),
    -- auto-confirmed, linked to a provider on another address
    ('a3300000-0000-0000-0000-000000000005', '00000000-0000-0000-0000-000000000000', 'authenticated', 'authenticated',
     't330-other@example.com', 'x', now(), NULL, NULL, now(), now()),
    -- began with a provider login, password set later
    ('a3300000-0000-0000-0000-000000000013', '00000000-0000-0000-0000-000000000000', 'authenticated', 'authenticated',
     't330-provider-first@example.com', 'x', now(), NULL, NULL, now() - interval '1 day', now()),
    -- a provider linked later, no password on the account
    ('a3300000-0000-0000-0000-000000000014', '00000000-0000-0000-0000-000000000000', 'authenticated', 'authenticated',
     't330-no-password@example.com', NULL, now(), NULL, NULL, now() - interval '1 day', now());

INSERT INTO auth.identities (id, user_id, provider, provider_id, identity_data, created_at, updated_at)
VALUES
    (gen_random_uuid(), 'a3300000-0000-0000-0000-000000000004', 'google', 't330-g4',
     '{"email": "T330-Linked@example.com", "email_verified": true}', now(), now()),
    (gen_random_uuid(), 'a3300000-0000-0000-0000-000000000005', 'discord', 't330-d5',
     '{"email": "t330-elsewhere@example.com", "email_verified": true}', now(), now()),
    (gen_random_uuid(), 'a3300000-0000-0000-0000-000000000013', 'google', 't330-g13',
     '{"email": "t330-provider-first@example.com", "email_verified": true}', now() - interval '1 day', now()),
    (gen_random_uuid(), 'a3300000-0000-0000-0000-000000000014', 'google', 't330-g14',
     '{"email": "t330-no-password@example.com", "email_verified": true}', now(), now());

INSERT INTO auth.users (id, instance_id, aud, role, email, encrypted_password, email_confirmed_at,
                        recovery_token, recovery_sent_at, email_change, email_change_token_new, email_change_sent_at,
                        created_at, updated_at)
SELECT ('a3300000-0000-0000-0000-0000000000' || n)::uuid, '00000000-0000-0000-0000-000000000000', 'authenticated',
       'authenticated', 't330-' || name || '@example.com', 'x', now(),
       rec_token, rec_sent, new_email, chg_token, chg_sent, now(), now()
  FROM (VALUES
    -- recovery link used, password left alone
    ('06', 'recovered', '', now(), '', '', NULL::timestamptz),
    -- recovery only requested
    ('07', 'recovery-asked', 'tok330', now(), '', '', NULL),
    -- recovery link used, then a new password, which nulls recovery_sent_at
    ('08', 'reset', '', NULL, '', '', NULL),
    -- password sign-ins only
    ('09', 'signed-in', '', NULL, '', '', NULL),
    -- a recovery used while the account was on another address
    ('10', 'moved', '', NULL, '', '', NULL),
    -- email change completed
    ('11', 'changed', '', NULL, '', '', now()),
    -- email change only requested
    ('12', 'change-asked', '', NULL, 't330-next@example.com', 'tok330', now())
  ) v(n, name, rec_token, rec_sent, new_email, chg_token, chg_sent);

INSERT INTO auth.identities (id, user_id, provider, provider_id, identity_data, created_at, updated_at)
SELECT gen_random_uuid(), id, 'email', id::text,
       jsonb_build_object('email', email, 'email_verified', email = 't330-changed@example.com'), now(), now()
  FROM auth.users WHERE id::text LIKE 'a3300000-%' AND email <> 't330-provider-first@example.com';

INSERT INTO auth.audit_log_entries (id, instance_id, payload, created_at, ip_address)
SELECT gen_random_uuid(), '00000000-0000-0000-0000-000000000000', payload::json, now(), ''
  FROM (VALUES
    ('{"action": "login", "actor_id": "a3300000-0000-0000-0000-000000000008", "actor_username": "t330-reset@example.com"}'),
    ('{"action": "user_recovery_requested", "actor_id": "a3300000-0000-0000-0000-000000000007", "actor_username": "t330-recovery-asked@example.com"}'),
    ('{"action": "login", "actor_id": "a3300000-0000-0000-0000-000000000009", "actor_username": "t330-signed-in@example.com", "traits": {"provider": "email"}}'),
    ('{"action": "login", "actor_id": "a3300000-0000-0000-0000-000000000010", "actor_username": "t330-before@example.com"}')
  ) v(payload);

-- ASSERT_AFTER_UP

DO $$
DECLARE
    v_cleared TEXT;
BEGIN
    SELECT string_agg(email, ', ' ORDER BY email) INTO v_cleared
      FROM auth.users
     WHERE id::text LIKE 'a3300000-%' AND email_confirmed_at IS NULL;
    IF v_cleared IS DISTINCT FROM
        't330-auto@example.com, t330-change-asked@example.com, t330-linked@example.com, t330-moved@example.com, t330-other@example.com, '
        't330-recovery-asked@example.com, t330-signed-in@example.com' THEN
        RAISE EXCEPTION 'fail: cleared %', v_cleared;
    END IF;
    IF EXISTS (SELECT 1 FROM auth.users WHERE id::text LIKE 'a3300000-%' AND encrypted_password IS DISTINCT FROM 'x'
                  AND email <> 't330-no-password@example.com') THEN
        RAISE EXCEPTION 'fail: a password changed';
    END IF;
END;
$$;

-- ASSERT_AFTER_DOWN

DO $$
BEGIN
    IF (SELECT count(*) FROM auth.users WHERE id::text LIKE 'a3300000-%' AND email_confirmed_at IS NOT NULL) <> 7 THEN
        RAISE EXCEPTION 'fail: down touched the stamps';
    END IF;
END;
$$;
