import type {
  MatrixCap,
  MatrixComponent,
  MatrixRounding,
  MatrixSpec,
  ProgramSpec,
  RateSheetSpec,
} from "./api";

export const MATRIX_OPS = ["sum", "list", "min", "max"] as const;

export interface AxisDraft {
  /** Stable React key — stripped on save (spec ids are editable). */
  uid: string;
  id: string;
  label: string;
  expr: string;
}

let uidCounter = 0;
export function nextUid(): string {
  uidCounter += 1;
  return `ax-${uidCounter}`;
}

/** Sparse cell values as typed in the editor (raw text). */
export type CellDrafts = Record<string, string>;

/** Economics metadata preserved through the matrix editor. Authoring UI for
 *  these fields is intentionally narrow in MPE-416, but saving must never
 *  silently downgrade a component-based artifact to legacy price semantics. */
export interface MatrixEconomicsDraft {
  component?: MatrixComponent;
  cap?: MatrixCap;
  rounding?: MatrixRounding;
  /** Source/provenance metadata is not authored in the narrow grid editor,
   *  but it must round-trip rather than being silently stripped on save. */
  metadata?: Record<string, unknown>;
}

export function cellKey(rowId: string, colId: string) {
  return `${rowId}:${colId}`;
}

/** Spec -> editor state. Cell values serialize back to their JSON text. */
export function specToMatrixDraft(spec: MatrixSpec): {
  rows: AxisDraft[];
  cols: AxisDraft[];
  cells: CellDrafts;
  op: string;
  priority: string;
  exclusionGroup: string;
  economics: MatrixEconomicsDraft;
} {
  const cells: CellDrafts = {};
  for (const [k, v] of Object.entries(spec.cells ?? {})) {
    cells[k] = JSON.stringify(v);
  }
  return {
    rows: spec.rows.map((r) => ({
      uid: nextUid(),
      id: r.id,
      label: r.label ?? "",
      expr: r.expr,
    })),
    cols: spec.cols.map((c) => ({
      uid: nextUid(),
      id: c.id,
      label: c.label ?? "",
      expr: c.expr,
    })),
    cells,
    op: spec.op ?? "sum",
    priority: String(spec.priority ?? 100),
    exclusionGroup: spec.exclusionGroup ?? "",
    economics: {
      ...(spec.component ? { component: spec.component } : {}),
      ...(spec.cap ? { cap: spec.cap } : {}),
      ...(spec.rounding ? { rounding: spec.rounding } : {}),
      ...(spec.metadata ? { metadata: spec.metadata } : {}),
    },
  };
}

function coerceScalar(raw: string): unknown {
  const t = raw.trim();
  if (t === "") return undefined;
  try {
    const v: unknown = JSON.parse(t);
    if (
      typeof v === "number" ||
      typeof v === "boolean" ||
      typeof v === "string"
    ) {
      return v;
    }
    return undefined;
  } catch {
    // Not JSON — treat as a bare string (e.g. "discount").
    return t;
  }
}

/** Editor state -> spec. Blank cells are dropped; values coerce to scalars. */
export function matrixDraftToSpec(
  rows: AxisDraft[],
  cols: AxisDraft[],
  cells: CellDrafts,
  op: string,
  priority?: string,
  exclusionGroup?: string,
  economics?: MatrixEconomicsDraft,
): MatrixSpec {
  const out: Record<string, unknown> = {};
  for (const [k, raw] of Object.entries(cells)) {
    const v = coerceScalar(raw);
    if (v !== undefined) out[k] = v;
  }
  return {
    rows: rows.map((r) => ({
      id: r.id.trim(),
      ...(r.label.trim() ? { label: r.label.trim() } : {}),
      expr: r.expr.trim(),
    })),
    cols: cols.map((c) => ({
      id: c.id.trim(),
      ...(c.label.trim() ? { label: c.label.trim() } : {}),
      expr: c.expr.trim(),
    })),
    cells: out,
    op,
    ...(priority && Number(priority) !== 100
      ? { priority: Number(priority) }
      : {}),
    ...(exclusionGroup?.trim() ? { exclusionGroup: exclusionGroup.trim() } : {}),
    ...(economics?.component ? { component: economics.component } : {}),
    ...(economics?.cap ? { cap: economics.cap } : {}),
    ...(economics?.rounding ? { rounding: economics.rounding } : {}),
    ...(economics?.metadata ? { metadata: economics.metadata } : {}),
  };
}

/**
 * Overlap warnings: axis expressions that literally duplicate another axis on
 * the same side are guaranteed to co-fire, so every cell on them overlaps.
 */
export function matrixOverlapWarnings(
  rows: AxisDraft[],
  cols: AxisDraft[],
): string[] {
  const warnings: string[] = [];
  for (const [axes, name] of [
    [rows, "row"],
    [cols, "column"],
  ] as const) {
    const byExpr = new Map<string, string[]>();
    for (const a of axes) {
      const e = a.expr.trim();
      if (!e) continue;
      byExpr.set(e, [...(byExpr.get(e) ?? []), a.id]);
    }
    for (const [expr, ids] of byExpr) {
      if (ids.length > 1) {
        warnings.push(
          `${name}s ${ids.join(", ")} share the same expression (${expr}) — every cell they touch overlaps`,
        );
      }
    }
  }
  return warnings;
}

export interface GridValue {
  /** Stable React key — the text itself is user-editable. */
  uid: string;
  text: string;
}

export interface RateSheetDraft {
  /** Editor text; parsed to numbers on save. */
  rates: GridValue[];
  lockTerms: GridValue[];
  prices: Record<string, string>;
}

export function specToRateSheetDraft(spec: RateSheetSpec): RateSheetDraft {
  const rates = spec.rates.map((r) => ({ uid: nextUid(), text: String(r) }));
  const lockTerms = spec.lockTerms.map((t) => ({
    uid: nextUid(),
    text: String(t),
  }));
  const prices: Record<string, string> = {};
  for (const [k, v] of Object.entries(spec.prices ?? {})) {
    prices[k] = String(v);
  }
  return { rates, lockTerms, prices };
}

/** Editor state -> spec. Returns a spec or throws a user-facing error list. */
export function rateSheetDraftToSpec(draft: RateSheetDraft): {
  spec?: RateSheetSpec;
  errors: string[];
} {
  const errors: string[] = [];
  const rates: number[] = [];
  draft.rates.forEach((r, i) => {
    const n = Number(r.text);
    if (!Number.isFinite(n) || n <= 0)
      errors.push(`rate ${i + 1} ("${r.text}") is not a positive number`);
    else rates.push(n);
  });
  const lockTerms: number[] = [];
  draft.lockTerms.forEach((t, i) => {
    const n = Number(t.text);
    if (!Number.isInteger(n) || n <= 0)
      errors.push(`lock term ${i + 1} ("${t.text}") is not a positive integer`);
    else lockTerms.push(n);
  });
  const prices: Record<string, number> = {};
  for (const [k, raw] of Object.entries(draft.prices)) {
    if (raw.trim() === "") continue;
    const n = Number(raw);
    if (!Number.isFinite(n)) {
      errors.push(`price ${k} ("${raw}") is not a number`);
      continue;
    }
    prices[k] = n;
  }
  if (errors.length > 0) return { errors };
  return { spec: { rates, lockTerms, prices }, errors: [] };
}

export interface ProgramRuleDraft {
  uid: string;
  reasonId: string;
  when: string;
  message: string;
}

export interface ProgramDraft {
  code: string;
  name: string;
  kind: "program" | "feature" | "investor";
  loanTypes: string[];
  amortization: string[];
  agencies: string[];
  investors: string[];
  attachmentMode: "manual" | "auto" | "both";
  autoWhen: string;
  variantAttachment: "optional" | "mandatory";
  variantBehavior: "alwaysApplied" | "producesVariants";
  conflictsWith: string;
  suppressReasons: string;
  relax: ProgramRuleDraft[];
  additionalRules: ProgramRuleDraft[];
  suppressGroups: string;
  matrices: string;
  /** Overlay-owned prevalidation is not edited in the narrow form yet, but it
   *  must round-trip so saving cannot silently strip catalog metadata. */
  prevalidation?: unknown;
  metadata?: unknown;
}

function csvList(raw: string): string[] {
  return [...new Set(raw.split(",").map((v) => v.trim()).filter(Boolean))];
}

export function specToProgramDraft(spec: ProgramSpec): ProgramDraft {
  return {
    code: spec.code,
    name: spec.name,
    kind: spec.kind ?? "program",
    loanTypes: spec.appliesTo?.loanTypes ?? [],
    amortization: spec.appliesTo?.amortization ?? [],
    agencies: spec.appliesTo?.agencies ?? [],
    investors: spec.appliesTo?.investors ?? [],
    attachmentMode: spec.attachment.mode,
    autoWhen: spec.attachment.autoWhen ?? "",
    variantAttachment: spec.variant?.attachment ?? "optional",
    variantBehavior: spec.variant?.behavior ?? "alwaysApplied",
    conflictsWith: (spec.compatibility?.conflictsWith ?? []).join(", "),
    suppressReasons: (spec.eligibility?.suppressReasons ?? []).join(", "),
    relax: (spec.eligibility?.relax ?? []).map((r) => ({
      uid: nextUid(),
      reasonId: r.reasonId,
      when: r.when,
      message: r.message,
    })),
    additionalRules: (spec.eligibility?.additionalRules ?? []).map((r) => ({
      uid: nextUid(),
      reasonId: r.reasonId,
      when: r.when,
      message: r.message,
    })),
    suppressGroups: (spec.pricing?.suppressGroups ?? []).join(", "),
    matrices: (spec.pricing?.matrices ?? []).join(", "),
    prevalidation: spec.prevalidation,
    metadata: spec.metadata,
  };
}

export function starterProgramSpec(key: string): ProgramSpec {
  return {
    code: key,
    name: key,
    kind: "program",
    attachment: { mode: "manual" },
  };
}

function ruleRows(
  rows: ProgramRuleDraft[],
  label: string,
): { rows: Array<{ reasonId: string; when: string; message: string }>; errors: string[] } {
  const out: Array<{ reasonId: string; when: string; message: string }> = [];
  const errors: string[] = [];
  rows.forEach((r, i) => {
    const reasonId = r.reasonId.trim();
    const when = r.when.trim();
    const message = r.message.trim();
    if (!reasonId && !when && !message) return;
    if (!reasonId || !when || !message) {
      errors.push(`${label} row ${i + 1} needs reason id, when expression, and message`);
      return;
    }
    if (!/^[a-z0-9.]+$/.test(reasonId)) {
      errors.push(`${label} row ${i + 1} reason id must be lowercase dot-namespaced`);
    }
    out.push({ reasonId, when, message });
  });
  return { rows: out, errors };
}

export function programDraftToSpec(draft: ProgramDraft): {
  spec?: ProgramSpec;
  errors: string[];
} {
  const errors: string[] = [];
  const code = draft.code.trim();
  const name = draft.name.trim();
  const autoWhen = draft.autoWhen.trim();
  if (!code) errors.push("program code is required");
  if (!name) errors.push("program name is required");
  if (draft.kind === "investor") {
    if (draft.investors.length === 0) {
      errors.push("investor overlays must declare at least one appliesTo investor code");
    }
    if (draft.attachmentMode !== "auto") {
      errors.push("investor overlays must use attachment mode auto");
    }
    if (draft.variantAttachment !== "mandatory" || draft.variantBehavior !== "alwaysApplied") {
      errors.push("investor overlays must be mandatory/alwaysApplied execution layers");
    }
  }
  if ((draft.attachmentMode === "auto" || draft.attachmentMode === "both") && !autoWhen) {
    errors.push(`autoWhen is required when attachment mode is ${draft.attachmentMode}`);
  }
  if (draft.attachmentMode === "manual" && autoWhen) {
    errors.push("autoWhen is meaningless when attachment mode is manual");
  }
  if (draft.variantAttachment === "mandatory") {
    if (draft.attachmentMode !== "auto") {
      errors.push("mandatory variant programs must use attachment mode auto");
    }
    if (draft.variantBehavior === "producesVariants") {
      errors.push("mandatory programs apply to every affected variant and cannot be variant-producing");
    }
  }
  const conflictsWith = csvList(draft.conflictsWith);
  if (draft.kind === "investor" && conflictsWith.length > 0) {
    errors.push("investor execution overlays cannot declare optional-variant conflicts; model mutual exclusion in autoWhen or scope");
  }
  if (conflictsWith.includes(code)) {
    errors.push("conflictsWith may not contain the program itself");
  }

  const suppressReasons = csvList(draft.suppressReasons);
  for (const id of suppressReasons) {
    if (!/^[a-z0-9.]+$/.test(id)) {
      errors.push(`suppressed reason id ${id} must be lowercase dot-namespaced`);
    }
  }
  const relax = ruleRows(draft.relax, "relax");
  const additional = ruleRows(draft.additionalRules, "additional rule");
  errors.push(...relax.errors, ...additional.errors);
  for (const r of relax.rows) {
    if (!suppressReasons.includes(r.reasonId)) {
      errors.push(`relax ${r.reasonId} must also appear in suppressReasons`);
    }
  }

  const suppressGroups = csvList(draft.suppressGroups);
  for (const group of suppressGroups) {
    if (!/^[a-z][A-Za-z0-9]*$/.test(group)) {
      errors.push(`suppression group ${group} must be camelCase alphanumeric`);
    }
  }
  const matrices = csvList(draft.matrices);

  const appliesTo =
    draft.loanTypes.length > 0 ||
    draft.amortization.length > 0 ||
    draft.agencies.length > 0 ||
    draft.investors.length > 0
      ? {
          ...(draft.loanTypes.length > 0 ? { loanTypes: draft.loanTypes } : {}),
          ...(draft.amortization.length > 0 ? { amortization: draft.amortization } : {}),
          ...(draft.agencies.length > 0 ? { agencies: draft.agencies } : {}),
          ...(draft.investors.length > 0 ? { investors: draft.investors } : {}),
        }
      : undefined;
  const eligibility =
    suppressReasons.length > 0 || relax.rows.length > 0 || additional.rows.length > 0
      ? {
          ...(suppressReasons.length > 0 ? { suppressReasons } : {}),
          ...(relax.rows.length > 0 ? { relax: relax.rows } : {}),
          ...(additional.rows.length > 0 ? { additionalRules: additional.rows } : {}),
        }
      : undefined;
  const pricing =
    suppressGroups.length > 0 || matrices.length > 0
      ? {
          ...(suppressGroups.length > 0 ? { suppressGroups } : {}),
          ...(matrices.length > 0 ? { matrices } : {}),
        }
      : undefined;
  const variant =
    draft.variantAttachment !== "optional" || draft.variantBehavior !== "alwaysApplied"
      ? { attachment: draft.variantAttachment, behavior: draft.variantBehavior }
      : undefined;
  const compatibility = conflictsWith.length > 0 ? { conflictsWith } : undefined;

  if (errors.length > 0) return { errors };
  return {
    spec: {
      code,
      name,
      kind: draft.kind,
      ...(appliesTo ? { appliesTo } : {}),
      attachment: {
        mode: draft.attachmentMode,
        ...(draft.attachmentMode === "manual" ? {} : { autoWhen }),
      },
      ...(variant ? { variant } : {}),
      ...(compatibility ? { compatibility } : {}),
      ...(eligibility ? { eligibility } : {}),
      ...(pricing ? { pricing } : {}),
      ...(draft.prevalidation !== undefined ? { prevalidation: draft.prevalidation } : {}),
      ...(draft.metadata !== undefined ? { metadata: draft.metadata } : {}),
    },
    errors: [],
  };
}
