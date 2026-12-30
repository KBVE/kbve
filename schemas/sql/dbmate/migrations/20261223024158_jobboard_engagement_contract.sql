-- migrate:up

-- The wallet contract an accepted application proposed, one per engagement, and
-- the terms it was asked for, so a retry cannot ask for others.
-- Depends on: 20261215221234_wallet_contracts.
-- Mirror: schemas/sql/schema/jobboard/jobboard_engagement_contract.sql.

ALTER TABLE jobboard.engagements
    ADD COLUMN contract_id UUID REFERENCES wallet.contract(id) ON DELETE SET NULL,
    ADD COLUMN arbiter_id UUID,
    ADD COLUMN agreed_rate BIGINT CONSTRAINT engagements_agreed_rate_ck CHECK (agreed_rate > 0),
    ADD COLUMN proposal_sent_at TIMESTAMPTZ;

CREATE UNIQUE INDEX jobboard_engagements_contract_uq ON jobboard.engagements (contract_id);

COMMENT ON COLUMN jobboard.engagements.contract_id IS
    'The wallet contract proposed for this engagement; null until the wallet has answered.';
COMMENT ON COLUMN jobboard.engagements.arbiter_id IS
    'Who the poster asked to arbitrate; the wallet checks that they may.';
COMMENT ON COLUMN jobboard.engagements.agreed_rate IS
    'The whole price in the gig currency''s minor unit, e.g. cents for USD.';
COMMENT ON COLUMN jobboard.engagements.proposal_sent_at IS
    'When the wallet was last asked for the contract; null if it never was.';

-- migrate:down

ALTER TABLE jobboard.engagements
    DROP COLUMN IF EXISTS proposal_sent_at,
    DROP COLUMN IF EXISTS agreed_rate,
    DROP COLUMN IF EXISTS arbiter_id,
    DROP COLUMN IF EXISTS contract_id;
