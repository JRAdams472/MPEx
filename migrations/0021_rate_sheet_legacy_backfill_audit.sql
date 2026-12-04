-- MPE-408: audit the one-shot sample-project expansion of legacy importer
-- sheets from single-rate-at-par rows into full rate x lock-term ladders.

ALTER TABLE audit_events DROP CONSTRAINT audit_events_action_check;
ALTER TABLE audit_events ADD CONSTRAINT audit_events_action_check
    CHECK (action IN (
        'artifact.put', 'artifact.delete', 'publication.create',
        'auth.denied', 'grant.put', 'grant.delete',
        'rate_index.import', 'product.rate_config.put', 'promotion.create',
        'override.put', 'override.delete',
        'pricing_settings.put', 'product.margin.put',
        'rate_sheet.legacy_backfill'
    ));
