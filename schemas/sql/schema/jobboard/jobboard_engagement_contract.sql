-- Apart from jobboard.sql: wallet.contract references jobboard.gigs, so it is created between the two.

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
