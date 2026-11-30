-- MPE-345: program/feature overlays — append-only spec artifacts riding the
-- standard pipeline (draft→publish→promote lanes, asOf, fingerprint UNION,
-- MPE-126 overrides patching). `spec` is the authoring document validated at
-- write time; programs are pure data (never JDM) — composition happens in
-- the Rust eval pipeline, not in graphs.
CREATE TABLE programs (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    key TEXT NOT NULL, -- the program code, e.g. 'homeReady'
    status TEXT NOT NULL DEFAULT 'draft', -- draft | published
    env TEXT NOT NULL DEFAULT 'dev'
        CHECK (env IN ('dev', 'qa', 'uat', 'prod')),
    published_at TIMESTAMPTZ,
    publication_id UUID REFERENCES publications (id),
    spec JSONB NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT programs_published_at
        CHECK (status <> 'published' OR published_at IS NOT NULL)
);

CREATE INDEX idx_programs_env_key_status
    ON programs (env, key, status, published_at DESC);

CREATE UNIQUE INDEX uniq_programs_draft
    ON programs (key) WHERE status = 'draft';
CREATE UNIQUE INDEX uniq_programs_pub
    ON programs (key, publication_id) WHERE status = 'published';

-- Programs are overridable targets like every other artifact kind: the
-- patchable document is the program spec.
ALTER TABLE overrides DROP CONSTRAINT overrides_target_kind_check;
ALTER TABLE overrides ADD CONSTRAINT overrides_target_kind_check
    CHECK (target_kind IN ('decision', 'expression', 'matrix', 'rate_sheet', 'program'));
