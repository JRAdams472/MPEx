# FHA baseline source notes

Reference copy: `docs/fha-single-family-housing-policy-handbook-4000-1-2026-08-12.pdf`, FHA Single Family Housing Policy Handbook 4000.1 transmittal issued 2026-08-12.

## Exact sections used in `seed/006_fha_baseline.sql`

| Area | Source |
| --- | --- |
| Minimum Decision Credit Score | II.A.1.b.ii(A)(3), Handbook pp. 151-152: MDCS definition/selection; a borrower below 500 is ineligible except where a streamline transaction does not require that analysis. |
| Occupancy | II.A.1.b.iii(A), pp. 159-160: principal-residence occupancy for standard FHA loans. |
| Mortgage limits | II.A.2.a.ii, pp. 177-178: Nationwide Mortgage Limits are MSA/county reference data. MPEx intentionally does not hardcode a universal county limit. |
| Maximum financing / LTV | II.A.2.a.iii-iv, p. 178 and II.A.2.b.i-ii, pp. 179-181: at least 3.5% minimum required investment, MDCS >=580 maximum financing, MDCS 500-579 maximum 90% LTV, purchase maximum 96.5%, and program-specific refinance LTVs. |
| Term and amortization | II.A.2.d-e, p. 182: maximum 30-year term and UFMIP/annual MIP framework. |
| Refinance distinctions | II.A.8.d.v-vi, pp. 435-454: cash-out, rate-and-term/simple, and streamline refinance distinctions. |
| ARM structure | II.A.8.f, pp. 456-458: Section 251 ARM initial periods, index, buydown, amortization, and term constraints. |

## Program overlays

| Program | Source and disposition |
| --- | --- |
| `fha203b` | Standard 203(b) purchase/no-cash-out overlay. Executable scope is in the program; appraisal, documentation, and endorsement work remains process-only. |
| `fhaStreamline` | II.A.8.d.vi streamline refinance overlay. Executable purpose/seasoning/payment-history/net-tangible-benefit checks are represented; documentation and appraisal waivers are process-only rather than eligibility relaxations beyond the modeled suppressions. |
| `fha203k` | Renovation overlay retained as a manual variant. Consultant, draw, escrow, completion, and as-completed-value requirements are process-only because the canonical input contract does not carry those facts. |
| `fha203h` | Disaster-victim overlay retained as a manual variant. Disaster declaration, prior-home destruction, and occupancy facts are input gaps/process-only. |
| `fha247248` | Section 247/248 overlay retained as a manual variant. Reservation/trust land and tribal facts are input gaps/process-only. |

## Intentional gaps

- FHA county/MSA mortgage limits are external reference data and are not hardcoded.
- Identity-of-interest, tenant-landlord, non-occupying borrower, and exception facts are not canonical inputs.
- Annual MIP is a recurring monthly fee whose amount depends on term, LTV, amount, and amortization period. MPE-416 can classify recurring components, but the exact FHA amount/cancellation basis is not yet canonical, so recurring MIP remains an input/data-gap rather than being approximated as a misleading scalar.
- UFMIP is represented in `llpa.fha.ufmip` as a financed borrower-paid mortgage-insurance cost component. Canonical `loan.amount` is the caller-supplied conversion basis; exact base-versus-financed loan splitting remains an input-contract gap.
