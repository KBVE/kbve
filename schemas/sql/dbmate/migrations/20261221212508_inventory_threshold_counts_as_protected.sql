-- migrate:up

-- A high-value threshold on its own is a protection: only an aal2 session sets
-- or clears it (#136 item 6).
CREATE OR REPLACE FUNCTION public.proxy_inventory_set_security_policy(
    p_require_2fa_for_withdraw   BOOLEAN,
    p_require_2fa_for_listing    BOOLEAN,
    p_high_value_threshold       BIGINT
) RETURNS VOID
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
    v_account     UUID := inventory.caller_account();
    v_aal         TEXT := inventory.caller_jwt_aal();
    v_currently_protected BOOLEAN := false;
    v_req_withdraw BOOLEAN := COALESCE(p_require_2fa_for_withdraw, false);
    v_req_listing  BOOLEAN := COALESCE(p_require_2fa_for_listing, false);
    v_threshold    BIGINT  := COALESCE(p_high_value_threshold, 0);
BEGIN
    SELECT COALESCE(require_2fa_for_withdraw, false)
        OR COALESCE(require_2fa_for_listing, false)
        OR COALESCE(high_value_khash_threshold, 0) > 0
      INTO v_currently_protected
      FROM inventory.account_security
     WHERE account = v_account;
    v_currently_protected := COALESCE(v_currently_protected, false);

    IF (v_currently_protected OR v_req_withdraw OR v_req_listing OR v_threshold > 0)
       AND v_aal IS DISTINCT FROM 'aal2' THEN
        RAISE EXCEPTION 'mfa_required to change inventory security policy'
            USING ERRCODE = 'INV30';
    END IF;

    PERFORM inventory.service_set_security_policy(
        v_account, v_req_withdraw, v_req_listing, v_threshold
    );
END;
$$;

COMMENT ON FUNCTION public.proxy_inventory_set_security_policy(BOOLEAN, BOOLEAN, BIGINT) IS
    'Authenticated RPC. Upserts the caller''s 2FA policy. Raises INV30 mfa_required (aal=aal2 needed) when a 2FA flag or a high-value threshold is currently set OR being set, so an aal1-only session cannot take the protection off.';

-- migrate:down

CREATE OR REPLACE FUNCTION public.proxy_inventory_set_security_policy(
    p_require_2fa_for_withdraw   BOOLEAN,
    p_require_2fa_for_listing    BOOLEAN,
    p_high_value_threshold       BIGINT
) RETURNS VOID
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = ''
AS $$
DECLARE
    v_account     UUID := inventory.caller_account();
    v_aal         TEXT := inventory.caller_jwt_aal();
    v_currently_protected BOOLEAN := false;
    v_req_withdraw BOOLEAN := COALESCE(p_require_2fa_for_withdraw, false);
    v_req_listing  BOOLEAN := COALESCE(p_require_2fa_for_listing, false);
    v_threshold    BIGINT  := COALESCE(p_high_value_threshold, 0);
BEGIN
    SELECT COALESCE(require_2fa_for_withdraw, false)
        OR COALESCE(require_2fa_for_listing, false)
      INTO v_currently_protected
      FROM inventory.account_security
     WHERE account = v_account;
    v_currently_protected := COALESCE(v_currently_protected, false);

    IF (v_currently_protected OR v_req_withdraw OR v_req_listing)
       AND v_aal IS DISTINCT FROM 'aal2' THEN
        RAISE EXCEPTION 'mfa_required to change inventory security policy'
            USING ERRCODE = 'INV30';
    END IF;

    PERFORM inventory.service_set_security_policy(
        v_account, v_req_withdraw, v_req_listing, v_threshold
    );
END;
$$;

COMMENT ON FUNCTION public.proxy_inventory_set_security_policy(BOOLEAN, BOOLEAN, BIGINT) IS
    'Authenticated RPC. Upserts the caller''s 2FA policy. Raises INV30 mfa_required (aal=aal2 needed) when any 2FA flag is currently true OR being set to true, so an aal1-only session cannot disable 2FA on a protected account.';
