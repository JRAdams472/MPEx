# Agency golden-scenario catalog

This catalog identifies the executable regression surfaces for the agency
baseline. Rule data is versioned content; these tests protect platform
composition, artifact resolution, provenance, pricing behavior, and seeded
catalog integration. They do not replace agency source review.

## Seed-level integration coverage

| Surface | File/test | Coverage |
|---|---|---|
| Agency catalog shape | `tests/agency_catalog.rs::seeded_catalog_has_agency_dimension_and_overlay_catalog` | representative agency products and overlay keys exist in the seeded draft catalog |
| FNMA/FHLMC same-loan separation | `tests/agency_catalog.rs::homeready_and_homepossible_price_through_respective_agency_curves` | HomeReady and HomePossible attach only to their agency curves and price through intended catalog behavior |
| FHA streamline composition | `tests/agency_catalog.rs::fha_streamline_suppresses_standard_fico_rule` | streamline suppression/provenance using canonical `existingLoan` facts |
| USDA product-shape boundary | `tests/agency_catalog.rs::usda_arm_request_is_ineligible_because_no_arm_curve_exists` | no fabricated USDA ARM curve exists; ARM requests fail structurally |
| USDA purchase/GUS/fee economics | `tests/agency_catalog.rs::usda_gus_purchase_and_fee_components_are_source_aligned` | GUS accept handling, financed/cash upfront-fee branches, base-amount dollars, recurring annual-fee metadata, and financed-fee LTV boundary |
| USDA manual ratio waivers | `tests/agency_catalog.rs::usda_manual_ratio_waiver_boundaries_are_executable` | 29/41 standard, 32/44 waiver ceiling, credit-score/approved-waiver branch behavior |
| USDA refinance variants | `tests/agency_catalog.rs::usda_refinance_types_and_streamlined_assist_benefit_are_explicit` | non-streamlined/streamlined/streamlined-assist distinctions, LTV suppression, existing-USDA requirement, and $50 benefit boundary |
| USDA search conditionals | `tests/product_search.rs::usda_wide_open_search_surfaces_conditional_inputs_and_refi_variants` | rural/income/fee/ratio/GUS/refinance missing-input classification and mutually exclusive refinance variant enumeration |
| Composition regressions | `tests/eligibility_composition.rs` | shared-base/product composition, provenance, trace shape, first-failure behavior, and `includeIneligible` shaping |
| Pricing composition | `tests/pricing.rs`, `tests/programs.rs` | matrix/rate-sheet lifecycle, overlay suppression/scoped matrices, and waterfall behavior |
| Tenant harness | `tests/tenant_customization_harness.rs` | validates and executes the tenant fixture against the seeded draft catalog |

## Tenant golden scenarios

Source fixture: `tests/fixtures/tenant_golden_scenarios.json` (version 1, nine scenarios).

| Scenario id | Purpose |
|---|---|
| `tenant.strict_credit.boundary_pass` | tenant credit overlay passes exactly at its synthetic 700 floor |
| `tenant.strict_credit.one_point_below_floor` | 699 passes the baseline but fails the tenant overlay with program provenance |
| `tenant.strict_credit.wrong_agency_not_applied` | FNMA-scoped tenant overlay does not apply to an FHA product even when requested |
| `tenant.state_property_exclusions` | one tenant overlay emits state and property-type exclusions with tenant provenance |
| `tenant.homeready.baseline_without_tenant_overlay` | contrast case showing seeded HomeReady behavior before tenant tightening |
| `tenant.homeready.tightened_to_95` | tenant overlay retightens a representative 96% LTV HomeReady scenario to 95% |
| `tenant.pricing_overlay.applied` | tenant pricing matrix activates only while attached |
| `tenant.pricing_overlay.inactive_when_unattached` | tenant matrix does not leak into ordinary pricing |
| `tenant.pricing_overlay.wrong_agency_not_applied` | FNMA-scoped tenant pricing overlay does not activate on FHLMC30 |

## Canonical-input fixture

`tests/fixtures/canonical_agency_loan.json` is maximal schema coverage, not a
realistic loan. It proves that agency-input fields parse, validate, and remain
visible to ZEN expressions. Use it when adding additive canonical facts; do not
treat it as an approval scenario.

## Authoring guidance

1. Add scenarios for platform behavior: composition, provenance, response
   shaping, pricing waterfalls, artifact resolution, or tenant layering.
2. Do not add tests solely to restate agency data values. Agency fidelity is
   reviewed against source documents and encoded in seed metadata.
3. Keep inputs PII-free and use canonical paths from
   `docs/agency-input-field-catalog.md`.
4. Prefer data-driven fixtures when several scenarios share a contract, as in
   `tests/support/golden.rs`.
5. Document intentional gaps in rule metadata and source notes rather than
   encoding false precision.
