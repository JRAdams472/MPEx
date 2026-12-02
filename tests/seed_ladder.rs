//! Seed ladder regression guard (MPE-399): the static ladder embedded in
//! `seed/003_agency_catalog.sql` must stay byte-identical to what the
//! curve engine generates at par 6.500, margin 1.000 — regenerate the
//! literal when the default curve or the seed anchor intentionally moves.

use mpex::pricing::curve::{generate_ladder, CurveConfig};

#[test]
fn seed_ladder_matches_rust_generation() {
    let seed = include_str!("../seed/003_agency_catalog.sql");
    let start = seed.find("{\"rates\":[").expect("ladder literal in seed");
    let end = seed[start..]
        .find("}'::jsonb")
        .map(|i| start + i + 1)
        .expect("ladder literal end");
    let embedded: serde_json::Value =
        serde_json::from_str(&seed[start..end]).expect("embedded ladder parses");
    let generated = generate_ladder(6.5, 1.0, &CurveConfig::default()).unwrap();
    assert_eq!(
        embedded, generated,
        "seed ladder drifted from rust curve generation"
    );
}
