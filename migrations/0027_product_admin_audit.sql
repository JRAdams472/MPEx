-- MPE-449 phase 7: governed product catalog create/edit writes audit rows
-- for create/update/deactivate. Products are mutable catalog state rather
-- than immutable artifacts, so the hash-chained audit trail is their
-- governance record.
ALTER TABLE audit_events DROP CONSTRAINT audit_events_action_check;
ALTER TABLE audit_events ADD CONSTRAINT audit_events_action_check
    CHECK (action IN (
        'artifact.put', 'artifact.delete', 'publication.create',
        'auth.denied', 'grant.put', 'grant.delete',
        'rate_index.import', 'product.rate_config.put', 'promotion.create',
        'override.put', 'override.delete',
        'pricing_settings.put', 'product.margin.put',
        'rate_sheet.legacy_backfill',
        'product.create', 'product.update', 'product.deactivate'
    ));
