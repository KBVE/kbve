-- migrate:up

-- The echo guard keyed on the comment id alone. GitLab note ids and GitHub
-- comment ids are separate sequences that will overlap, so the guard also
-- matches the repo the comment belongs to.
CREATE OR REPLACE FUNCTION gh.is_comment_mirrored(
    p_owner TEXT,
    p_repo TEXT,
    p_comment_id BIGINT
)
RETURNS BOOLEAN
LANGUAGE sql
STABLE
SECURITY DEFINER
SET search_path = ''
AS $$
    SELECT EXISTS (
        SELECT 1
        FROM gh.comment_mirror
        WHERE github_comment_id = p_comment_id
          AND owner = p_owner
          AND repo = p_repo
    );
$$;

ALTER FUNCTION gh.is_comment_mirrored(TEXT, TEXT, BIGINT) OWNER TO service_role;
REVOKE ALL ON FUNCTION gh.is_comment_mirrored(TEXT, TEXT, BIGINT) FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION gh.is_comment_mirrored(TEXT, TEXT, BIGINT) TO service_role;

COMMENT ON FUNCTION gh.is_comment_mirrored(TEXT, TEXT, BIGINT) IS
'Echo guard for the forward worker, per repo: TRUE when the comment on owner/repo came from the reverse-sync path.';

-- migrate:down

DROP FUNCTION IF EXISTS gh.is_comment_mirrored(TEXT, TEXT, BIGINT);
