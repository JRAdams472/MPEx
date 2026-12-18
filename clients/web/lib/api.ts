import type { LoanScenario } from "./loan-model";

// Same-origin BFF — the access token lives in an httpOnly cookie and the
// /bff route attaches it server-side. A 401 means the session is gone:
// bounce through the login flow rather than surfacing a raw error.
const BFF = "/bff";

function bounceOn401(res: Response) {
  if (res.status === 401 && typeof window !== "undefined") {
    // eslint-disable-next-line @next/next/no-location-assign-relative-destination -- plain lib code (no useRouter); /auth/login is a route handler, needs a document navigation
    window.location.assign(`/auth/login?next=${encodeURIComponent(window.location.pathname)}`);
  }
}

export async function apiGet<T>(path: string): Promise<T> {
  const res = await fetch(`${BFF}${path}`);
  bounceOn401(res);
  if (!res.ok) {
    throw new Error(`API ${path} failed: ${res.status}`);
  }
  return res.json() as Promise<T>;
}

async function apiWrite<T>(
  method: string,
  path: string,
  body?: unknown,
): Promise<{ status: number; data: T }> {
  const res = await fetch(`${BFF}${path}`, {
    method,
    headers: { "content-type": "application/json" },
    body: body === undefined ? undefined : JSON.stringify(body),
  });
  bounceOn401(res);
  const data = (await res.json().catch(() => ({}))) as T;
  return { status: res.status, data };
}

export const apiPost = <T>(path: string, body?: unknown) =>
  apiWrite<T>("POST", path, body);
export const apiPut = <T>(path: string, body: unknown) =>
  apiWrite<T>("PUT", path, body);
export const apiPatch = <T>(path: string, body: unknown) =>
  apiWrite<T>("PATCH", path, body);
export const apiDelete = (path: string) => apiWrite("DELETE", path);

/** Environment lanes (MPE-153): dev is the working lane; qa/uat/prod hold
 *  promoted published rows only. */
export type Env = "dev" | "qa" | "uat" | "prod";
export const ENVS: Env[] = ["dev", "qa", "uat", "prod"];
export const NEXT_ENV: Partial<Record<Env, Env>> = {
  dev: "qa",
  qa: "uat",
  uat: "prod",
};

const listQuery = (asOf?: string, env?: Env) => {
  const params = new URLSearchParams();
  if (asOf) params.set("asOf", asOf);
  if (env) params.set("env", env);
  const q = params.toString();
  return q ? `?${q}` : "";
};

/** Error message from an apiWrite-backed mutation result, or null when clean. */
export function mutationError(m: {
  data?: { status: number; data: unknown };
  isError: boolean;
  error: unknown;
}): string | null {
  if (m.data && m.data.status >= 400) {
    const data = m.data.data as { error?: string };
    return data.error ?? `HTTP ${m.data.status}`;
  }
  return m.isError ? `${m.error}` : null;
}

export interface Product {
  code: string;
  name: string;
  loanType: string;
  amortization: string;
  termMonths: number;
  agency?: string;
  description: string;
  active: boolean;
  /** MND index label when this is a base product; null otherwise. */
  mndLabel: string | null;
  /** Base product code when this is a derived product; null otherwise. */
  baseProductCode: string | null;
  /** Points added to the base index rate for derived products. */
  rateAdjustment: number;
  /** Raw per-product lender-margin override; null inherits the global default. */
  margin: number | null;
  /** Shared base eligibility decision key composed at eval time (MPE-343);
   *  null = product decision alone decides. */
  eligibilityBase: string | null;
  /** Exact candidate term; null inherits the legacy term-bucket anchor. */
  exactTermMonths: number | null;
  /** ARM initial fixed period when the product is an ARM. */
  armInitialFixedMonths: number | null;
  /** Catalog-supported underwriting execution lanes (MPE-413). */
  executionPaths: string[];
  /** Coarse product family used for grouping/filtering catalog inventory. */
  productFamily: string;
  /** Investor/agency execution owner when one is configured. */
  investor: string | null;
  /** ARM index name (for example SOFR); null until source catalog content supplies it. */
  armIndex: string | null;
  /** ARM margin in percentage points when source catalog content supplies it. */
  armMargin: number | null;
  /** ARM cap-family label when source catalog content supplies it. */
  armCapFamily: string | null;
  /** Interest-only behavior: none, optional, or required. */
  interestOnly: "none" | "optional" | "required" | string;
  /** Source-catalog lane: live realistic products or explicit test fixtures. */
  catalogLane: "live" | "test" | string;
  /** Conservative structured catalog prevalidation metadata, when configured. */
  prevalidation?: unknown | null;
  /** Shared rate-sheet key override; null = the product's own code keys the sheet. */
  rateSheetKey?: string | null;
  /** Resolved sheet key after the fallback to the product code. */
  effectiveRateSheetKey?: string;
  /** Lifecycle disposition of the resolved row (MPE-450): the dev working
   *  copy is a draft overlaying its published row; published-only views are
   *  always "published". */
  status?: "draft" | "published";
  /** Whether any published version exists (drafts without one are brand-new). */
  hasPublished?: boolean;
  /** Stamp of the latest published version, when one exists. */
  publishedAt?: string | null;
  investorKind?: string | null;
  investorContentClass?: string | null;
  investorOwner?: string | null;
}

/** One row of a product's versioned lifecycle history (MPE-450). */
export interface ProductVersionRow {
  status: "draft" | "published";
  env: string;
  publishedAt: string | null;
  publicationId: string | null;
  publicationLabel: string | null;
  updatedAt: string;
}

export interface Investor {
  code: string;
  name: string;
  kind: "agency" | "investor" | "tenant" | string;
  owner: string;
  contentClass: string;
  active: boolean;
  notes: string;
  metadata: unknown;
}

/** Governed catalog write payload (MPE-449). `code` is create-only; on
 *  update the path parameter owns identity. Rate source and margin stay on
 *  their dedicated endpoints and are not part of this shape. */
export interface ProductWritePayload {
  name: string;
  description: string;
  loanType: string;
  amortization: string;
  termMonths: number;
  exactTermMonths: number | null;
  armInitialFixedMonths: number | null;
  interestOnly: string;
  agency: string;
  investor: string | null;
  executionPaths: string[];
  productFamily: string;
  eligibilityBase: string | null;
  rateSheetKey: string | null;
  catalogLane: string;
  active: boolean;
  prevalidation: unknown | null;
  armIndex: string | null;
  armMargin: number | null;
  armCapFamily: string | null;
}

/** Field-level validation failure shape returned by catalog writes. */
export interface ProductWriteError {
  error?: string;
  fields?: Record<string, string>;
}

export interface IndexRate {
  label: string;
  rate: number;
}

export interface ResolvedSheet {
  productCode: string;
  /** Par rate anchoring the generated ladder. */
  rate: number;
  /** "index:<label>" or "base:<code>". */
  source: string;
  adjustment: number;
  /** Effective lender margin subtracted from every cell. */
  margin: number;
  /** Present in preview responses: shape of the ladder this would write. */
  ladder?: {
    rateCount: number;
    minRate: number;
    maxRate: number;
    lockTerms: number[];
    cellCount: number;
  };
}

export interface RateIndexPreview {
  fetchedAt: string;
  sourceUrl: string;
  contentHash: string;
  indexRates: IndexRate[];
  sheets: ResolvedSheet[];
  skipped: string[];
  unmapped: string[];
}

export interface RateIndexImport {
  importId: string;
  fetchedAt: string;
  contentHash: string;
  sheets: ResolvedSheet[];
  skipped: string[];
  unmapped: string[];
  publication: { id: string; label: string; publishedAt: string } | null;
}

export interface RateIndexImportRow {
  id: string;
  fetchedAt: string;
  sourceUrl: string;
  contentHash: string;
  /** Resolved index rates keyed by index label (e.g. "30 Yr. Fixed"). */
  rates: Record<string, number>;
  importedBy: string;
  publicationId: string | null;
  createdAt: string;
}

/** Global pricing configuration exposed to admins (MPE-398). */
export interface PricingSettings {
  lenderMargin: number;
  settings: Record<string, unknown>;
}

export interface ProductMarginResponse {
  code: string;
  /** Raw override after the write; null means inherit the global default. */
  margin: number | null;
  effectiveMargin: number;
}

/** Sparse cell update for `PATCH …/{key}/cells` (MPE-128): cell id ->
 *  numeric value, or null to depopulate/unoffer the cell. */
export type CellPatch = Record<string, number | null>;

export interface ArtifactListItem {
  key: string;
  kind?: string;
  productCode?: string | null;
  description?: string;
  name?: string;
  attachmentMode?: string;
  status: "draft" | "published";
  updatedAt?: string;
  publishedAt?: string | null;
  publicationId?: string | null;
  hasPublished?: boolean;
}

/** Generation-time provenance for an index-built rate sheet (MPE-401). */
export interface RateSheetGeneratedMeta {
  parRate: number;
  margin: number;
  /** "index:<label>" or "base:<code>". */
  source: string;
  adjustment: number;
  baselineLockTermDays: number;
  /** MPE-408 reconstruction markers; absent on normal import-generated rows. */
  backfilled?: boolean;
  importLinked?: boolean;
  provenance?: string;
  backfill?: string;
}

export interface ArtifactRow extends ArtifactListItem {
  id: string;
  createdAt: string;
  jdm?: DecisionGraphDoc;
  spec?: unknown;
  expression?: string;
  /** Present on rate-sheet rows generated by the rate-index importer. */
  generatedMeta?: RateSheetGeneratedMeta | null;
}

export interface DecisionGraphDoc {
  nodes: unknown[];
  edges: unknown[];
  [k: string]: unknown;
}

export interface HistoryEntry {
  publishedAt: string;
  publicationId: string;
  publicationLabel: string | null;
  /** Lane this published row lives in (MPE-153). */
  env: Env;
}

export interface RateSheetOverride {
  rate: number;
  lockTermDays: number;
  delta: number;
}

export interface ArtifactDetail {
  key: string;
  draft: ArtifactRow | null;
  published: ArtifactRow | null;
  history: HistoryEntry[];
  /** Hand-set cell deltas off the generated curve (rate sheets only, MPE-400). */
  overrides?: RateSheetOverride[];
}

/** Override target kinds (MPE-126) — the artifact whose resolved document
 *  the `valuePath` JSON Pointer patches at snapshot build. */
export type OverrideTargetKind =
  | "decision"
  | "expression"
  | "matrix"
  | "rate_sheet"
  | "program";

export interface OverrideListItem extends ArtifactListItem {
  targetKind: OverrideTargetKind;
  targetKey: string;
  valuePath: string;
}

export interface OverrideRow extends OverrideListItem {
  id: string;
  /** Scalar leaf written at `valuePath` (string may carry ZEN text). */
  value: unknown;
  env: Env;
  createdAt: string;
}

export interface OverrideDetail {
  key: string;
  draft: OverrideRow | null;
  published: OverrideRow | null;
  history: HistoryEntry[];
}

export interface OverrideUpsert {
  targetKind: OverrideTargetKind;
  targetKey: string;
  valuePath: string;
  value: unknown;
  description?: string;
}

/** One `audit_events` row as returned by `GET /api/audit` (MPE-121). */
export interface AuditEvent {
  id: number;
  occurredAt: string;
  actorSub: string;
  action: string;
  artifactTable: string | null;
  artifactKey: string | null;
  detail: Record<string, unknown>;
  prevHash: string;
  hash: string;
}

/** `GET /api/audit/verify` result — `firstBadId`/`reason` only on a break;
 * `watermarkId` present when the pass resumed from a checkpoint. */
export interface AuditVerify {
  checked: number;
  ok: boolean;
  scope: "full" | "incremental";
  watermarkId?: number;
  firstBadId?: number;
  reason?: string;
}

/** Filters for `GET /api/audit` — mirrors the server's AuditQuery. */
export interface AuditQuery {
  actor?: string;
  action?: string;
  table?: string;
  key?: string;
  /** RFC3339 bounds on occurred_at. */
  from?: string;
  to?: string;
  limit?: number;
  offset?: number;
}

/** Actions the audit chain records (audit::action constants). */
export const AUDIT_ACTIONS = [
  "artifact.put",
  "artifact.delete",
  "publication.create",
  "auth.denied",
  "grant.put",
  "grant.delete",
  "rate_index.import",
  "product.rate_config.put",
  "pricing_settings.put",
  "product.margin.put",
  "promotion.create",
  "override.put",
  "override.delete",
] as const;

/** artifact_table values seen in audit detail (promotions audit under
 *  `publications`). */
export const AUDIT_TABLES = [
  "decisions",
  "expressions",
  "matrices",
  "rate_sheets",
  "programs",
  "publications",
  "role_grants",
  "products",
  "pricing_settings",
  "rate_index_imports",
] as const;

export type SubjectType = "sub" | "email" | "aud";
export type Role = "viewer" | "pricer" | "admin" | "auditor" | "service";

/** A role_grants row (admin surface). `envs` is null = unrestricted,
 *  [] = no lanes permitted, or a lane list (MPE-153/MPE-159). */
export interface Grant {
  id: number;
  subjectType: SubjectType;
  subject: string;
  role: Role;
  grantedAt: string;
  grantedBy: string;
  envs: Env[] | null;
}

export interface GrantUpsert {
  subjectType: SubjectType;
  subject: string;
  role: Role;
  /** Omit for unrestricted (NULL); [] permits no lanes. */
  envs?: Env[];
}

export interface Publication {
  id: string;
  label: string;
  status: string;
  publishedAt: string;
  /** Lane this publication stamped (MPE-153). */
  env: Env;
  decisionCount?: number;
  expressionCount?: number;
  matrixCount?: number;
  rateSheetCount?: number;
  programCount?: number;
  decisions?: string[];
  expressions?: string[];
  matrices?: string[];
  rateSheets?: string[];
  programs?: string[];
  overrideCount?: number;
  overrides?: string[];
}

export interface MatrixAxis {
  id: string;
  label?: string;
  expr: string;
}

export interface MatrixComponent {
  /** priceAdjustment | fee | credit | mortgageInsurance | fundingFee |
   *  guaranteeFee | buydownSubsidy | otherCost. */
  type: string;
  /** pricePoints | fixedDollar | percentOfLoanAmount |
   *  annualPercentOfLoanAmount | monthlyPercentOfLoanAmount. */
  unit: string;
  /** price | upfront | financed | recurring. */
  timing: string;
  payer?: string;
  recurrence?: string;
  /** loanAmount | baseLoanAmount for loan-percent units. */
  basis?: string;
  paymentEffect?: string;
}

export interface MatrixCap {
  min?: number;
  max?: number;
}

export interface MatrixRounding {
  increment: number;
  /** nearest | up | down. */
  mode: string;
}

export interface MatrixSpec {
  rows: MatrixAxis[];
  cols: MatrixAxis[];
  cells: Record<string, unknown>;
  op?: string;
  /** Waterfall application order (1–1000, default 100) — pipeline-level,
   *  never compiled into the JDM. */
  priority?: number;
  /** camelCase group handle a program overlay can suppress by (MPE-342). */
  exclusionGroup?: string;
  /** Economic semantics; omitted means legacy signed price points. */
  component?: MatrixComponent;
  /** Post-aggregation clamp in the component unit. */
  cap?: MatrixCap;
  /** Post-cap rounding in the component unit. */
  rounding?: MatrixRounding;
  /** Non-evaluated source/provenance metadata preserved with the artifact. */
  metadata?: Record<string, unknown>;
}

export interface ProgramSpec {
  code: string;
  name: string;
  kind?: "program" | "feature" | "investor";
  appliesTo?: {
    loanTypes?: string[];
    amortization?: string[];
    agencies?: string[];
    investors?: string[];
  };
  attachment: {
    mode: "manual" | "auto" | "both";
    autoWhen?: string;
  };
  /** Product-search v2 variant semantics; omitted means optional/alwaysApplied. */
  variant?: {
    attachment?: "optional" | "mandatory";
    behavior?: "alwaysApplied" | "producesVariants";
  };
  compatibility?: {
    /** Program keys that may not appear in the same expanded variant. */
    conflictsWith?: string[];
  };
  eligibility?: {
    suppressReasons?: string[];
    relax?: Array<{ reasonId: string; when: string; message: string }>;
    additionalRules?: Array<{ when: string; reasonId: string; message: string }>;
  };
  pricing?: {
    suppressGroups?: string[];
    matrices?: string[];
  };
  /** Conservative overlay-owned catalog prevalidation facts (MPE-444). */
  prevalidation?: unknown;
  metadata?: unknown;
}

export interface RateSheetSpec {
  rates: number[];
  lockTerms: number[];
  prices: Record<string, number>;
}

export interface CellMatch {
  row: string;
  col: string;
  rowMatched: boolean;
  colMatched: boolean;
  matched: boolean;
  value: unknown;
}

export interface SimulateResult {
  result: unknown;
  cells: CellMatch[];
  performance?: string;
}

/** Structured ineligibility reason (MPE-341). `source` is normally
 *  `base | product | program:<code> | investor:<code>`; catalog prevalidation
 *  uses `catalogPrevalidation`, and pipeline errors use `system`. */
export interface Reason {
  id: string;
  message: string;
  source: string;
}

/** Renders a reason readably; tolerates pre-MPE-341 bare-string reasons
 *  still present in historic publications. */
export function reasonText(r: Reason | unknown): string {
  if (typeof r === "object" && r !== null && "message" in r) {
    return String((r as Reason).message);
  }
  return String(r);
}

/** Reason rule id when structured, else null. */
export function reasonId(r: Reason | unknown): string | null {
  if (typeof r === "object" && r !== null && "id" in r) {
    return String((r as Reason).id);
  }
  return null;
}

export interface ProgramAttachment {
  code: string;
  name: string;
  /** manual/auto = legacy attachment; variant/mandatory = v2 expansion layer. */
  source: string;
  /** program = shopper/feature composition; investor = execution overlay composition. */
  layer?: "program" | "investor";
}

export interface ProgramAttachmentPreview extends ProgramAttachment {
  reason: string;
}

export interface EligibilityOutcome {
  product: { code: string; name: string };
  eligible: boolean;
  reasons: Reason[];
  /** Shopper program overlays attached for this product (MPE-345). */
  programs?: ProgramAttachment[];
  /** Investor execution overlays resolved from product investor metadata (MPE-448). */
  investorOverlays?: ProgramAttachment[];
  result?: unknown;
  performance?: string;
  trace?: unknown;
}

export interface EligibilityReport {
  revision: string;
  eligible: EligibilityOutcome[];
  ineligible: EligibilityOutcome[];
  programAttachments?: ProgramAttachmentPreview[];
  elapsedMs: number;
}

export interface MatrixTransformation {
  /** cap | rounding. */
  type: string;
  before: number;
  after: number;
  min?: number;
  max?: number;
  increment?: number;
  mode?: string;
}

export interface AdjustmentLine {
  matrix: string;
  /** 1 = legacy scalar price points; 2 = component/mechanics artifact shape. */
  economicsVersion: 1 | 2;
  /** Waterfall application order metadata (MPE-342). */
  priority: number;
  /** applied | inactive | error | suppressed. */
  status: string;
  /** Post-cap/rounding aggregate in the component unit. */
  value?: number;
  /** Aggregate before cap/rounding mechanics. */
  rawValue?: number;
  /** Raw matched cells in audit pricing; omitted from compact shopping rows. */
  adjustments?: unknown[];
  exclusionGroup?: string;
  suppressedBy?: string;
  component?: MatrixComponent;
  /** Legacy program:<code> or investor:<code> provenance for overlay-scoped matrices. */
  program?: string;
  /** Structured activating-overlay provenance for overlay-scoped matrices. */
  activatedBy?: { layer: "program" | "investor" | string; code: string; provenance: string };
  transformations?: MatrixTransformation[];
  performance?: string;
  trace?: unknown;
  error?: string;
}

export interface CostComponentLine {
  matrix: string;
  priority: number;
  economicsVersion: 1 | 2;
  /** priceAdjustment | fee | credit | mortgageInsurance | fundingFee |
   *  guaranteeFee | buydownSubsidy | otherCost. */
  type: string;
  /** price | cost | credit. */
  effect: string;
  unit: string;
  timing: string;
  payer?: string;
  recurrence?: string;
  paymentEffect?: string;
  /** loanAmount | baseLoanAmount. */
  basis?: string;
  amount: number;
  amountUsd?: number;
  program?: string;
  activatedBy?: { layer: "program" | "investor" | string; code: string; provenance: string };
}

export interface PricingLine {
  rate: number;
  lockTermDays: number;
  basePrice: number;
  adjustmentTotal: number;
  price: number;
  adjustments: AdjustmentLine[];
  /** Normalized applied economics; only price adjustments contribute to price. */
  costComponents?: CostComponentLine[];
}

export interface PricedProduct {
  product: { code: string; name: string };
  rateSheet: string;
  /** Shopper program overlays attached for this product's pricing (MPE-345). */
  programs?: ProgramAttachment[];
  /** Investor execution overlays resolved for this exact pricing execution (MPE-448). */
  investorOverlays?: ProgramAttachment[];
  lines: PricingLine[];
}

export interface UnpricedProduct {
  product: { code: string; name: string };
  reason: string;
}

export interface PricingReport {
  revision: string;
  priced: PricedProduct[];
  unpriced: UnpricedProduct[];
  elapsedMs: number;
}

export interface PricingOptions {
  rate?: number;
  lockTermDays?: number;
  asOf?: string;
  env?: Env;
  trace?: boolean;
}

export interface EvalOptions {
  asOf?: string;
  env?: Env;
  trace?: boolean;
  /** false suppresses the ineligible bucket; omitted/true preserves the legacy full bucket. */
  includeIneligible?: boolean;
}

export type ProductSearchMode = "strict" | "conditional";
export type ProductSearchResponseProfile = "audit" | "shopping";
export type ProductSearchExecutionReduction = "none" | "bestExecution";

export interface ProductSearchConstraints {
  products?: string[];
  agencies?: string[];
  loanTypes?: string[];
  amortizations?: string[];
  /** Exact candidate terms in months (not term-bucket anchors). */
  termMonths?: number[];
  minTermMonths?: number;
  maxTermMonths?: number;
  armInitialFixedMonths?: number[];
  executionPaths?: string[];
  /** omitted/live scans the realistic catalog; test additively opts in fixtures. */
  catalogLane?: "live" | "test";
}

export interface ProductSearchRequest {
  /** v1 = single outcome per product/path; v2 = explicit program-set variants. */
  version: 1 | 2;
  commonFacts: LoanScenario;
  constraints?: ProductSearchConstraints;
  underwriting?: {
    /** Per-path normalized outcomes/assumptions merged into underwriting. */
    byPath?: Record<string, Record<string, unknown>>;
  };
  factOverrides?: {
    byProduct?: Record<string, Record<string, unknown>>;
    byProgram?: Record<string, Record<string, unknown>>;
  };
  /** Presence prices eligible/conditional rows inline using their exact
   *  product/program/path execution context. */
  pricing?: {
    rate?: number;
    lockTermDays?: number;
    includeConditional?: boolean;
  };
  mode?: ProductSearchMode;
  asOf?: string;
  env?: Env;
  trace?: boolean;
  includeIneligible?: boolean;
  /** omitted/audit preserves full row evidence; shopping returns compact rows. */
  responseProfile?: ProductSearchResponseProfile;
  /** shopping-only optional reduction; requires pinned inline pricing.rate. */
  executionReduction?: ProductSearchExecutionReduction;
}

export interface ProductSearchDimensions {
  agency: string;
  loanType: string;
  amortization: string;
  termMonths: number;
  termBucketMonths: number;
  armInitialFixedMonths?: number;
  executionPath?: string;
  productFamily: string;
  investor?: string;
  armIndex?: string;
  armMargin?: number;
  armCapFamily?: string;
  interestOnly: string;
  rateSheetKey?: string;
  investorKind?: string;
  investorContentClass?: string;
  investorOwner?: string;
}

export interface RequiredInput {
  path: string;
  reasonId: string;
  message: string;
  source: string;
}

export interface SearchAssumption {
  path: string;
  value: unknown;
  source: string;
}

export interface AppliedProductSearchConstraints extends ProductSearchConstraints {
  /** Legacy scalar loan dimensions lifted out of commonFacts as filters. */
  selectedLoan?: {
    loanType?: string;
    amortization?: string;
    termMonths?: number;
    armInitialFixedMonths?: number;
    executionPath?: string;
  };
}

export interface ProductExecutionContext {
  /** Compact candidate-specific loan-dimension projection in canonical shape. */
  loan: {
    type: string;
    amortization: string;
    termMonths: number;
    arm?: { initialFixedMonths?: number };
  };
  /** Actual merged per-path underwriting object used by this candidate. */
  underwriting: Record<string, unknown>;
  /** Catalog metadata injected as `product` in the rule context. */
  product: {
    code: string;
    loanType: string;
    amortization: string;
    termMonths: number;
    exactTermMonths: number;
    agency: string;
    armInitialFixedMonths: number | null;
    executionPath: string | null;
    productFamily: string;
    investor: string | null;
    armIndex: string | null;
    armMargin: number | null;
    armCapFamily: string | null;
    interestOnly: string;
  };
  variant?: {
    key: string;
    programSet: string[];
    optionalPrograms: string[];
    mandatoryPrograms: string[];
    alwaysAppliedPrograms: string[];
  };
}

export interface ProductSearchVariant {
  /** Canonical sorted program-set identity encoded after `@` in the outcome key. */
  programSet: string[];
  optionalPrograms: string[];
  mandatoryPrograms: string[];
  alwaysAppliedPrograms: string[];
  optionalProgramCount: number;
  expansionTruncated: boolean;
}

export interface ProductSearchCompactEvidenceItem {
  path: string;
  source: string;
}

export interface ProductSearchCompactEvidence {
  assumptions: ProductSearchCompactEvidenceItem[];
  derivedFacts: ProductSearchCompactEvidenceItem[];
  factOverrides: Array<{ scope: string; key: string; source: string }>;
  /** base/product plus program:<code>/investor:<code> composition provenance. */
  overlaySources: string[];
}

export interface ProductSearchDrilldownRef {
  key: string;
  product: string;
  executionPath?: string;
  programSet: string[];
}

export interface ProductSearchOutcome {
  key: string;
  product: { code: string; name: string };
  dimensions: ProductSearchDimensions;
  status: "eligible" | "conditional" | "ineligible";
  reasons: Reason[];
  requiredInputs?: RequiredInput[];
  assumptions?: SearchAssumption[];
  derivedFacts?: Array<{ path: string; value: unknown; source: string }>;
  factOverrides?: Array<{ scope: string; key: string; source: string }>;
  /** Compact provenance present only on shopping rows. */
  evidence?: ProductSearchCompactEvidence;
  /** Stable exact-row audit drill-down selector present only on shopping rows. */
  drilldown?: ProductSearchDrilldownRef;
  programs?: ProgramAttachment[];
  /** Investor execution overlays applied after shopper-program composition. */
  investorOverlays?: ProgramAttachment[];
  /** Present on v2 rows, including the empty baseline program set. */
  variant?: ProductSearchVariant;
  executionContext: ProductExecutionContext;
  /** Inline exact-context pricing outcome when requested. */
  pricing?: (Partial<PricedProduct> & {
    status: "priced" | "unpriced";
    variantKey?: string;
    reason?: string;
  }) | null;
  trace?: unknown;
}

export interface ProductSearchReport {
  version: 1 | 2;
  revision: string;
  mode: ProductSearchMode;
  responseProfile: ProductSearchResponseProfile;
  executionReduction: ProductSearchExecutionReduction;
  appliedConstraints: AppliedProductSearchConstraints;
  summary: {
    productsScanned: number;
    productsExcluded: number;
    candidatesEvaluated: number;
    /** Composed eligibility evaluations actually executed after pre-overlay sharing. */
    mainEvalInvocations: number;
    /** Expanded rows served by an already-evaluated shareable input. */
    sharingHits: number;
    /** First evaluations of distinct shareable inputs. */
    sharingMisses: number;
    /** Rows not eligible for reuse (trace mode or unproven dependencies). */
    unsharedRows: number;
    /** Rows conclusively rejected by catalog metadata before decision evaluation. */
    catalogPrevalidatedRows: number;
    /** Expanded rows that reached the decision-evaluation spine. */
    engineCandidates: number;
    /** Individual base/product artifact evaluations performed. */
    decisionEvalInvocations: number;
    /** Product artifact evaluations skipped by strict eligible-only fast-fail. */
    fastFailProductSkips: number;
    /** Blocking decision-eval workers; bounded by host parallelism, not row count. */
    evalWorkers: number;
    /** Current-thread runtimes created for evaluation — exactly one per worker. */
    evalRuntimes: number;
    eligible: number;
    conditional: number;
    ineligible: number;
    /** Useful rows before optional best-execution response reduction. */
    rowsBeforeExecutionReduction: number;
    /** Rows omitted by deterministic best-execution reduction. */
    executionReductionDrops: number;
    returned: number;
  };
  results: ProductSearchOutcome[];
  variantExpansion?: {
    maxOptionalProgramsPerVariant: number;
    maxVariantsPerProductPath: number;
    truncatedProductPaths: string[];
  };
  /** Audit responses include server-computed key indexes; shopping omits them. */
  groups?: Record<
    | "byProduct"
    | "byAgency"
    | "byInvestor"
    | "byLoanType"
    | "byProductFamily"
    | "byAmortization"
    | "byTerm"
    | "byProgram"
    | "byExecutionPath"
    | "byStrictness"
    | "byStatus",
    Record<string, string[]>
  >;
  pricingSummary?: {
    candidates: number;
    priced: number;
    unpriced: number;
    elapsedMs: number;
  };
}

export interface ProductSearchRowDetail {
  key: string;
  responseProfile: "audit";
  revision: string;
  mode: ProductSearchMode;
  trace: boolean;
  row: ProductSearchOutcome;
  /** Summary of the narrowed audit re-evaluation before exact row extraction. */
  searchSummary: ProductSearchReport["summary"];
  selection: {
    product: string;
    executionPath?: string | null;
  };
}

export const endpoints = {
  products: () => apiGet<{ products: Product[] }>("/api/products"),
  productVersions: (code: string) =>
    apiGet<{ code: string; versions: ProductVersionRow[] }>(
      `/api/products/${encodeURIComponent(code)}/versions`,
    ),
  programs: (asOf?: string, env?: Env) =>
    apiGet<{ programs: ArtifactListItem[] }>(
      `/api/programs${listQuery(asOf, env)}`,
    ),
  program: (key: string) =>
    apiGet<ArtifactDetail>(`/api/programs/${encodeURIComponent(key)}`),
  saveProgram: (key: string, body: unknown) =>
    apiPut<ArtifactRow>(`/api/programs/${encodeURIComponent(key)}`, body),
  deleteProgram: (key: string) =>
    apiDelete(`/api/programs/${encodeURIComponent(key)}`),
  decisions: (asOf?: string, env?: Env) =>
    apiGet<{ decisions: ArtifactListItem[] }>(
      `/api/decisions${listQuery(asOf, env)}`,
    ),
  decision: (key: string) =>
    apiGet<ArtifactDetail>(`/api/decisions/${encodeURIComponent(key)}`),
  saveDecision: (key: string, body: unknown) =>
    apiPut<ArtifactRow>(`/api/decisions/${encodeURIComponent(key)}`, body),
  deleteDecision: (key: string) =>
    apiDelete(`/api/decisions/${encodeURIComponent(key)}`),
  expressions: (asOf?: string, env?: Env) =>
    apiGet<{ expressions: ArtifactListItem[] }>(
      `/api/expressions${listQuery(asOf, env)}`,
    ),
  expression: (key: string) =>
    apiGet<ArtifactDetail>(`/api/expressions/${encodeURIComponent(key)}`),
  saveExpression: (key: string, body: unknown) =>
    apiPut<ArtifactRow>(`/api/expressions/${encodeURIComponent(key)}`, body),
  deleteExpression: (key: string) =>
    apiDelete(`/api/expressions/${encodeURIComponent(key)}`),
  validateExpression: (expression: string, kind?: string) =>
    apiPost<{ ok: boolean; error?: string }>("/api/validate/expression", {
      expression,
      kind,
    }),
  matrices: (asOf?: string, env?: Env) =>
    apiGet<{ matrices: ArtifactListItem[] }>(
      `/api/matrices${listQuery(asOf, env)}`,
    ),
  matrix: (key: string) =>
    apiGet<ArtifactDetail>(`/api/matrices/${encodeURIComponent(key)}`),
  saveMatrix: (key: string, body: unknown) =>
    apiPut<ArtifactRow>(`/api/matrices/${encodeURIComponent(key)}`, body),
  deleteMatrix: (key: string) =>
    apiDelete(`/api/matrices/${encodeURIComponent(key)}`),
  /** Sparse draft cell updates — `"rowId:colId"` -> number | null (MPE-128). */
  patchMatrixCells: (key: string, cells: CellPatch) =>
    apiPatch<ArtifactRow>(`/api/matrices/${encodeURIComponent(key)}/cells`, {
      cells,
    }),
  simulateMatrix: (spec: unknown, context: unknown) =>
    apiPost<SimulateResult>("/api/simulate/matrix", { spec, context }),
  rateSheets: (asOf?: string, env?: Env) =>
    apiGet<{ rateSheets: ArtifactListItem[] }>(
      `/api/rate-sheets${listQuery(asOf, env)}`,
    ),
  rateSheet: (key: string) =>
    apiGet<ArtifactDetail>(`/api/rate-sheets/${encodeURIComponent(key)}`),
  saveRateSheet: (key: string, body: unknown) =>
    apiPut<ArtifactRow>(`/api/rate-sheets/${encodeURIComponent(key)}`, body),
  deleteRateSheet: (key: string) =>
    apiDelete(`/api/rate-sheets/${encodeURIComponent(key)}`),
  /** Sparse draft price updates — `"rate:term"` -> number | null (MPE-128). */
  patchRateSheetCells: (key: string, cells: CellPatch) =>
    apiPatch<ArtifactRow>(`/api/rate-sheets/${encodeURIComponent(key)}/cells`, {
      cells,
    }),
  overrides: (asOf?: string, env?: Env) =>
    apiGet<{ overrides: OverrideListItem[] }>(
      `/api/overrides${listQuery(asOf, env)}`,
    ),
  override: (key: string) =>
    apiGet<OverrideDetail>(`/api/overrides/${encodeURIComponent(key)}`),
  saveOverride: (key: string, body: OverrideUpsert) =>
    apiPut<OverrideRow>(`/api/overrides/${encodeURIComponent(key)}`, body),
  deleteOverride: (key: string) =>
    apiDelete(`/api/overrides/${encodeURIComponent(key)}`),
  publications: () => apiGet<{ publications: Publication[] }>("/api/publications"),
  publication: (id: string) =>
    apiGet<Publication>(`/api/publications/${encodeURIComponent(id)}`),
  publish: (label: string) => apiPost<Publication>("/api/publications", { label }),
  /** Adjacent-lane promotion (MPE-153): stamps changed artifacts from `from`
   *  into `to` under a new publication. 400 non-adjacent, 409 empty delta. */
  promote: (from: Env, to: Env, label: string) =>
    apiPost<Publication>("/api/admin/promotions", { from, to, label }),
  grants: () => apiGet<{ grants: Grant[] }>("/api/admin/grants"),
  upsertGrant: (body: GrantUpsert) =>
    apiPut<{ grant: Grant; created: boolean }>("/api/admin/grants", body),
  revokeGrant: (id: number) => apiDelete(`/api/admin/grants/${id}`),
  /** Filtered, paginated audit trail (admin; MPE-121). */
  auditEvents: (q: AuditQuery = {}) => {
    const params = new URLSearchParams();
    for (const [k, v] of Object.entries(q)) {
      if (v !== undefined && v !== "") params.set(k, String(v));
    }
    const qs = params.toString();
    return apiGet<{ events: AuditEvent[] }>(
      `/api/audit${qs ? `?${qs}` : ""}`,
    );
  },
  /** Recompute the whole hash chain — `{checked, ok, firstBadId?, reason?}`. */
  auditVerify: () => apiGet<AuditVerify>("/api/audit/verify"),
  rateIndex: () =>
    apiGet<{ indexLabels: string[]; imports: RateIndexImportRow[] }>(
      "/api/rate-index",
    ),
  previewRateIndex: () =>
    apiPost<RateIndexPreview>("/api/admin/rate-index/preview"),
  importRateIndex: () =>
    apiPost<RateIndexImport>("/api/admin/rate-index/import"),
  pricingSettings: () => apiGet<PricingSettings>("/api/admin/pricing-settings"),
  savePricingSettings: (lenderMargin: number) =>
    apiPut<{ lenderMargin: number }>("/api/admin/pricing-settings", {
      lenderMargin,
    }),
  saveProductMargin: (code: string, margin: number | null) =>
    apiPut<ProductMarginResponse>(
      `/api/admin/products/${encodeURIComponent(code)}/margin`,
      { margin },
    ),
  saveProductRateConfig: (
    code: string,
    body: {
      mndLabel?: string | null;
      baseProductCode?: string | null;
      rateAdjustment?: number;
    },
  ) =>
    apiPut<{ code: string }>(
      `/api/admin/products/${encodeURIComponent(code)}/rate-config`,
      body,
    ),
  createProduct: (body: ProductWritePayload & { code: string }) =>
    apiPost<{ product: Product } | ProductWriteError>("/api/admin/products", body),
  updateProduct: (code: string, body: ProductWritePayload) =>
    apiPut<{ product: Product } | ProductWriteError>(
      `/api/admin/products/${encodeURIComponent(code)}`,
      body,
    ),
  investors: () => apiGet<{ investors: Investor[] }>("/api/investors"),
  evaluateEligibility: (loan: LoanScenario, opts?: EvalOptions) =>
    apiPost<EligibilityReport>("/api/evaluate/eligibility", {
      loan,
      asOf: opts?.asOf,
      env: opts?.env,
      trace: opts?.trace,
      includeIneligible: opts?.includeIneligible,
    }),
  evaluatePricing: (loan: LoanScenario, products: string[], opts?: PricingOptions) =>
    apiPost<PricingReport>("/api/evaluate/pricing", {
      loan,
      products,
      rate: opts?.rate,
      lockTermDays: opts?.lockTermDays,
      asOf: opts?.asOf,
      env: opts?.env,
      trace: opts?.trace,
    }),
  evaluateProductSearch: (request: ProductSearchRequest) =>
    apiPost<ProductSearchReport>("/api/evaluate/product-search", request),
  evaluateProductSearchRow: (
    key: string,
    search: ProductSearchRequest,
    opts?: { trace?: boolean },
  ) =>
    apiPost<ProductSearchRowDetail>("/api/evaluate/product-search/row", {
      key,
      search,
      trace: opts?.trace ?? false,
    }),
};
