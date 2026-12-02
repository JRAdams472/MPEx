-- MPE-400 phase 4: manual override preservation (delta-shift). Index
-- imports regenerate sheets from the curve, which would clobber hand-set
-- cell prices — so user edits are captured as deltas off the generated
-- curve baseline and reapplied onto each new ladder. Cells whose rates
-- fall out of the shifted ladder are dropped and audit-logged.

-- The pure curve-generated ladder a draft's prices were built from, written
-- only by the rate-index importer. NULL for manual sheets — those have no
-- baseline to delta against, so their edits are never tracked as overrides.
ALTER TABLE rate_sheets ADD COLUMN generated_spec JSONB;

-- One row per hand-adjusted cell: delta = manual price - generated curve
-- price at write time, keyed by absolute (rate, term) so it survives par
-- shifts as long as the cell exists in the new ladder.
CREATE TABLE rate_sheet_cell_overrides (
    product_code TEXT NOT NULL REFERENCES products (code) ON DELETE CASCADE,
    rate DOUBLE PRECISION NOT NULL,
    lock_term_days INTEGER NOT NULL,
    delta DOUBLE PRECISION NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (product_code, rate, lock_term_days)
);
