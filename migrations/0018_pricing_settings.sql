-- MPE-398 phase 2: lender margin configuration. The margin is the uniform
-- points spread between market-anchored par pricing and what the lender
-- offers; it is subtracted from every generated rate sheet cell at sheet
-- generation time (MPE-399). Resolution: products.margin when set, else
-- the pricing_settings lenderMargin key, else the compiled-in default
-- (1.000). Tenancy is not a platform primitive, so margins are global +
-- per-product only.

CREATE TABLE pricing_settings (
    key TEXT PRIMARY KEY,
    value JSONB NOT NULL,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

-- Every environment starts at the spec default; admin writes go through
-- PUT /api/admin/pricing-settings.
INSERT INTO pricing_settings (key, value) VALUES ('lenderMargin', '1.0');

ALTER TABLE products ADD COLUMN margin DOUBLE PRECISION;

-- New audited actions for the settings and per-product margin endpoints.
ALTER TABLE audit_events DROP CONSTRAINT audit_events_action_check;
ALTER TABLE audit_events ADD CONSTRAINT audit_events_action_check
    CHECK (action IN (
        'artifact.put', 'artifact.delete', 'publication.create',
        'auth.denied', 'grant.put', 'grant.delete',
        'rate_index.import', 'product.rate_config.put', 'promotion.create',
        'override.put', 'override.delete',
        'pricing_settings.put', 'product.margin.put'
    ));
