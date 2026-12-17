"use client";

import { Fragment, useMemo, useState } from "react";
import Alert from "@mui/material/Alert";
import Box from "@mui/material/Box";
import Button from "@mui/material/Button";
import Checkbox from "@mui/material/Checkbox";
import Chip from "@mui/material/Chip";
import Collapse from "@mui/material/Collapse";
import Divider from "@mui/material/Divider";
import FormControlLabel from "@mui/material/FormControlLabel";
import MenuItem from "@mui/material/MenuItem";
import Paper from "@mui/material/Paper";
import Stack from "@mui/material/Stack";
import Table from "@mui/material/Table";
import TableBody from "@mui/material/TableBody";
import TableCell from "@mui/material/TableCell";
import TableHead from "@mui/material/TableHead";
import TableRow from "@mui/material/TableRow";
import TextField from "@mui/material/TextField";
import Typography from "@mui/material/Typography";
import PlayArrowIcon from "@mui/icons-material/PlayArrow";
import { useMutation, useQuery } from "@tanstack/react-query";

import {
  endpoints,
  Env,
  ProductSearchMode,
  ProductSearchOutcome,
  ProductSearchReport,
  ProductSearchRequest,
  reasonText,
} from "../lib/api";
import type { LoanScenario } from "../lib/loan-model";

type FilterKey =
  | "status"
  | "agency"
  | "loanType"
  | "productFamily"
  | "amortization"
  | "term"
  | "program"
  | "executionPath";

type GroupKey = "none" | FilterKey;

const FILTER_LABELS: Record<FilterKey, string> = {
  status: "Eligibility state",
  agency: "Agency",
  loanType: "Loan type",
  productFamily: "Product family",
  amortization: "Amortization",
  term: "Term",
  program: "Program",
  executionPath: "Execution path",
};

const ALL = "__all";

function jsonClone<T>(value: T): T {
  return JSON.parse(JSON.stringify(value)) as T;
}

function asRecord(value: unknown): Record<string, unknown> {
  return (value ?? {}) as Record<string, unknown>;
}

/** Product search is catalog-wide. Scalar product dimensions from the legacy
 *  sandbox become candidate metadata there, so remove them instead of letting
 *  the API lift them into implicit narrowing constraints. */
function wideOpenFacts(input: LoanScenario): {
  facts: LoanScenario;
  duRecommendation: string;
} {
  const facts = jsonClone(input);
  const loan = asRecord(facts.loan);
  delete loan.type;
  delete loan.amortization;
  delete loan.termMonths;
  delete loan.arm;

  const underwriting = asRecord(facts.underwriting);
  const duRecommendation =
    typeof underwriting.ausRecommendation === "string"
      ? underwriting.ausRecommendation
      : "approveEligible";
  delete underwriting.path;
  delete underwriting.ausRecommendation;
  facts.underwriting = underwriting as LoanScenario["underwriting"];
  return { facts, duRecommendation };
}

function programCodes(row: ProductSearchOutcome): string[] {
  const attached = (row.programs ?? []).map((program) => program.code);
  return attached.length > 0 ? attached : (row.variant?.programSet ?? []);
}

function filterValue(row: ProductSearchOutcome, key: FilterKey): string {
  switch (key) {
    case "status":
      return row.status;
    case "agency":
      return row.dimensions.agency;
    case "loanType":
      return row.dimensions.loanType;
    case "productFamily":
      return row.dimensions.productFamily;
    case "amortization":
      return row.dimensions.amortization;
    case "term":
      return String(row.dimensions.termMonths);
    case "program":
      return programCodes(row).join("+") || "<none>";
    case "executionPath":
      return row.dimensions.executionPath ?? "unspecified";
  }
}

function rowMatches(
  row: ProductSearchOutcome,
  key: FilterKey,
  selected: string,
): boolean {
  if (selected === ALL) return true;
  if (key === "program") {
    const programs = programCodes(row);
    return selected === "<none>" ? programs.length === 0 : programs.includes(selected);
  }
  return filterValue(row, key) === selected;
}

function firstPricingLine(row: ProductSearchOutcome) {
  return row.pricing?.lines?.[0];
}

function money(value?: number) {
  return value === undefined ? "—" : `$${value.toLocaleString(undefined, { maximumFractionDigits: 0 })}`;
}

function JsonBlock({ value }: { value: unknown }) {
  return (
    <Box
      component="pre"
      sx={{
        m: 0,
        p: 1,
        fontSize: 11,
        overflow: "auto",
        maxHeight: 260,
        bgcolor: "background.default",
        borderRadius: 1,
      }}
    >
      {JSON.stringify(value, null, 2)}
    </Box>
  );
}

function DetailSection({
  title,
  children,
}: {
  title: string;
  children: React.ReactNode;
}) {
  return (
    <Paper variant="outlined" sx={{ p: 1.5, minWidth: 240, flex: "1 1 280px" }}>
      <Typography variant="subtitle2" gutterBottom>
        {title}
      </Typography>
      {children}
    </Paper>
  );
}

function OutcomeDetail({ row, trace }: { row: ProductSearchOutcome; trace: boolean }) {
  const line = firstPricingLine(row);
  const components = line?.costComponents ?? [];
  return (
    <Box sx={{ p: 2, bgcolor: "background.default" }}>
      <Box sx={{ display: "flex", gap: 2, flexWrap: "wrap" }}>
        <DetailSection title="Variant and execution evidence">
          <Stack spacing={0.75}>
            <Typography variant="body2">
              <strong>Key:</strong> {row.key}
            </Typography>
            <Typography variant="body2">
              <strong>Path:</strong> {row.dimensions.executionPath ?? "unspecified"} ·{" "}
              {row.dimensions.loanType} · {row.dimensions.amortization} ·{" "}
              {row.dimensions.termMonths}mo
            </Typography>
            <Typography variant="body2">
              <strong>Investor:</strong> {row.dimensions.investor ?? "unowned"}
              {row.dimensions.investorContentClass
                ? ` (${row.dimensions.investorContentClass})`
                : ""}
            </Typography>
            <Box>
              {(row.variant?.programSet.length ?? 0) === 0 ? (
                <Chip size="small" variant="outlined" label="baseline program set" />
              ) : (
                row.variant?.programSet.map((program) => (
                  <Chip
                    key={program}
                    size="small"
                    color="info"
                    variant="outlined"
                    label={program}
                    sx={{ mr: 0.5, mb: 0.5 }}
                  />
                ))
              )}
            </Box>
            {(row.investorOverlays ?? []).length > 0 && (
              <Box>
                {(row.investorOverlays ?? []).map((overlay) => (
                  <Chip
                    key={overlay.code}
                    size="small"
                    color="secondary"
                    variant="outlined"
                    label={`investor overlay ${overlay.code}`}
                    sx={{ mr: 0.5, mb: 0.5 }}
                  />
                ))}
              </Box>
            )}
            {row.variant && (
              <Typography variant="caption" color="text.secondary">
                optional {row.variant.optionalPrograms.join(", ") || "none"} · mandatory{" "}
                {row.variant.mandatoryPrograms.join(", ") || "none"} · always-applied{" "}
                {row.variant.alwaysAppliedPrograms.join(", ") || "none"}
              </Typography>
            )}
          </Stack>
        </DetailSection>

        <DetailSection title="Eligibility status, assumptions, and required inputs">
          <Stack spacing={1}>
            <Box>
              <Chip
                size="small"
                label={row.status}
                color={
                  row.status === "eligible"
                    ? "success"
                    : row.status === "conditional"
                      ? "warning"
                      : "error"
                }
              />
            </Box>
            {(row.reasons ?? []).length > 0 && (
              <Typography variant="body2">
                <strong>Reasons:</strong>{" "}
                {(row.reasons ?? []).map((reason) => reasonText(reason)).join("; ")}
              </Typography>
            )}
            {(row.requiredInputs ?? []).length > 0 && (
              <Box>
                <Typography variant="body2" sx={{ fontWeight: 600 }}>
                  Required inputs
                </Typography>
                {(row.requiredInputs ?? []).map((input) => (
                  <Typography key={input.path} variant="caption" sx={{ display: "block" }}>
                    {input.path} — {input.message}
                  </Typography>
                ))}
              </Box>
            )}
            {(row.assumptions ?? []).length > 0 && (
              <Box>
                <Typography variant="body2" sx={{ fontWeight: 600 }}>
                  Assumptions
                </Typography>
                {(row.assumptions ?? []).slice(0, 8).map((assumption) => (
                  <Typography key={assumption.path} variant="caption" sx={{ display: "block" }}>
                    {assumption.path} = {JSON.stringify(assumption.value)} ({assumption.source})
                  </Typography>
                ))}
              </Box>
            )}
            {(row.derivedFacts ?? []).length > 0 && (
              <Typography variant="caption" color="text.secondary">
                Derived facts: {(row.derivedFacts ?? []).map((fact) => fact.path).join(", ")}
              </Typography>
            )}
            {(row.factOverrides ?? []).length > 0 && (
              <Typography variant="caption" color="text.secondary">
                Overrides:{" "}
                {(row.factOverrides ?? [])
                  .map((override) => `${override.scope}:${override.key}`)
                  .join(", ")}
              </Typography>
            )}
          </Stack>
        </DetailSection>

        <DetailSection title="Pricing and cost components">
          {row.pricing?.status === "priced" && line ? (
            <Stack spacing={1}>
              <Typography variant="body2">
                {line.rate}% × {line.lockTermDays}d · base {line.basePrice.toFixed(3)} ·
                adjustments {line.adjustmentTotal.toFixed(3)} ·{" "}
                <strong>price {line.price.toFixed(3)}</strong>
              </Typography>
              <Typography variant="caption" color="text.secondary">
                Sheet {row.pricing.rateSheet ?? "—"} · programs{" "}
                {(row.pricing.programs ?? []).map((program) => program.code).join(", ") || "none"}
                {" "}· investor overlays{" "}
                {(row.pricing.investorOverlays ?? []).map((overlay) => overlay.code).join(", ") ||
                  "none"}
              </Typography>
              {components.length > 0 ? (
                <Table size="small">
                  <TableHead>
                    <TableRow>
                      <TableCell>Component</TableCell>
                      <TableCell>Type</TableCell>
                      <TableCell align="right">Amount</TableCell>
                      <TableCell align="right">USD</TableCell>
                    </TableRow>
                  </TableHead>
                  <TableBody>
                    {components.map((component) => (
                      <TableRow key={`${component.matrix}:${component.type}`}>
                        <TableCell>
                          {component.matrix}
                          {component.program ? ` · ${component.program}` : ""}
                        </TableCell>
                        <TableCell>{component.type}</TableCell>
                        <TableCell align="right">
                          {component.amount.toFixed(3)} {component.unit}
                        </TableCell>
                        <TableCell align="right">{money(component.amountUsd)}</TableCell>
                      </TableRow>
                    ))}
                  </TableBody>
                </Table>
              ) : (
                <Typography variant="caption" color="text.secondary">
                  No typed non-price cost components applied; inspect the waterfall for
                  legacy price-point adjustments.
                </Typography>
              )}
              <Typography variant="caption" sx={{ fontWeight: 600 }}>
                Waterfall
              </Typography>
              {(line.adjustments ?? []).map((adjustment) => (
                <Typography key={adjustment.matrix} variant="caption" sx={{ display: "block" }}>
                  {adjustment.matrix}: {adjustment.status}
                  {adjustment.value !== undefined ? ` ${adjustment.value.toFixed(3)}` : ""}
                  {adjustment.suppressedBy ? ` · waived by ${adjustment.suppressedBy}` : ""}
                </Typography>
              ))}
            </Stack>
          ) : row.pricing?.status === "unpriced" ? (
            <Alert severity="warning" variant="outlined">
              {row.pricing.reason ?? "This variant could not be priced."}
            </Alert>
          ) : (
            <Typography variant="body2" color="text.secondary">
              Pricing was not requested or this row is not priceable in the selected mode.
            </Typography>
          )}
        </DetailSection>
      </Box>
      {trace && row.trace !== undefined && (
        <Box sx={{ mt: 2 }}>
          <Typography variant="subtitle2" gutterBottom>
            Decision trace
          </Typography>
          <JsonBlock value={row.trace} />
        </Box>
      )}
    </Box>
  );
}

function ShoppingAuditDetail({
  row,
  request,
  trace,
}: {
  row: ProductSearchOutcome;
  request: ProductSearchRequest;
  trace: boolean;
}) {
  const [includeTrace, setIncludeTrace] = useState(trace);
  const detail = useQuery({
    queryKey: ["product-search-row", row.key, request, includeTrace],
    staleTime: Infinity,
    queryFn: async () => {
      const res = await endpoints.evaluateProductSearchRow(
        row.drilldown?.key ?? row.key,
        request,
        { trace: includeTrace },
      );
      if (res.status >= 400) {
        throw new Error(
          (res.data as { error?: string }).error ?? `row drill-down: HTTP ${res.status}`,
        );
      }
      return res.data;
    },
  });

  if (detail.isPending) {
    return (
      <Box sx={{ p: 2, bgcolor: "background.default" }}>
        <Alert severity="info" variant="outlined">
          Loading exact audit row…
        </Alert>
      </Box>
    );
  }
  if (detail.error) {
    return (
      <Box sx={{ p: 2, bgcolor: "background.default" }}>
        <Alert severity="error" variant="outlined">
          {detail.error.message}
        </Alert>
      </Box>
    );
  }
  return (
    <Box sx={{ bgcolor: "background.default" }}>
      <FormControlLabel
        sx={{ ml: 2, mt: 1 }}
        control={
          <Checkbox
            size="small"
            checked={includeTrace}
            onChange={(event) => setIncludeTrace(event.target.checked)}
          />
        }
        label="Decision trace"
      />
      <OutcomeDetail row={detail.data.row} trace={includeTrace} />
    </Box>
  );
}

export default function ProductSearchSandbox({
  buildLoan,
  env,
  asOf,
  rate,
  lockTermDays,
}: {
  buildLoan: () => unknown;
  env: Env;
  asOf: string;
  rate?: number;
  lockTermDays?: number;
}) {
  const [mode, setMode] = useState<ProductSearchMode>("conditional");
  const [responseProfile, setResponseProfile] = useState<"shopping" | "audit">("shopping");
  const [bestExecution, setBestExecution] = useState(false);
  const [includeIneligible, setIncludeIneligible] = useState(false);
  const [inlinePricing, setInlinePricing] = useState(true);
  const [includeTraces, setIncludeTraces] = useState(false);
  const [groupBy, setGroupBy] = useState<GroupKey>("agency");
  const [expanded, setExpanded] = useState<string | null>(null);
  const [filters, setFilters] = useState<Record<FilterKey, string>>({
    status: ALL,
    agency: ALL,
    loanType: ALL,
    productFamily: ALL,
    amortization: ALL,
    term: ALL,
    program: ALL,
    executionPath: ALL,
  });

  const [lastRequest, setLastRequest] = useState<ProductSearchRequest | null>(null);
  const runSearch = useMutation({
    mutationFn: async (request: ProductSearchRequest) => {
      const res = await endpoints.evaluateProductSearch(request);
      if (res.status >= 400) {
        throw new Error(
          (res.data as { error?: string }).error ?? `product search: HTTP ${res.status}`,
        );
      }
      return res.data;
    },
    onSuccess: () => setExpanded(null),
  });

  const startSearch = () => {
    const { facts, duRecommendation } = wideOpenFacts(buildLoan() as LoanScenario);
    const lpaRecommendation =
      duRecommendation === "approveEligible"
        ? "accept"
        : duRecommendation === "approveIneligible"
          ? "refer"
          : "accept";
    const request: ProductSearchRequest = {
      version: 2,
      commonFacts: facts,
      mode,
      asOf: asOf || undefined,
      env,
      trace: responseProfile === "audit" && includeTraces,
      includeIneligible,
      responseProfile,
      executionReduction:
        responseProfile === "shopping" && bestExecution && inlinePricing
          ? "bestExecution"
          : "none",
      underwriting: {
        byPath: {
          du: { ausRecommendation: duRecommendation },
          lpa: { ausRecommendation: lpaRecommendation },
        },
      },
      pricing: inlinePricing
        ? {
            rate: rate ?? 6.5,
            lockTermDays,
            includeConditional: true,
          }
        : undefined,
    };
    setLastRequest(request);
    runSearch.mutate(request);
  };
  const report: ProductSearchReport | undefined = runSearch.data;

  const filteredRows = useMemo(() => {
    const rows = report?.results ?? [];
    return rows.filter((row) =>
      (Object.keys(filters) as FilterKey[]).every((key) => rowMatches(row, key, filters[key])),
    );
  }, [report, filters]);

  const filterOptions = useMemo(() => {
    const rows = report?.results ?? [];
    const out = {} as Record<FilterKey, string[]>;
    for (const key of Object.keys(FILTER_LABELS) as FilterKey[]) {
      const values = new Set<string>();
      for (const row of rows) {
        if (key === "program") {
          const programs = programCodes(row);
          if (programs.length === 0) values.add("<none>");
          programs.forEach((program) => values.add(program));
        } else {
          values.add(filterValue(row, key));
        }
      }
      out[key] = [...values].sort();
    }
    return out;
  }, [report]);

  const groupedRows = useMemo(() => {
    if (groupBy === "none") return [["All results", filteredRows] as const];
    const groups = new Map<string, ProductSearchOutcome[]>();
    for (const row of filteredRows) {
      const key = filterValue(row, groupBy);
      groups.set(key, [...(groups.get(key) ?? []), row]);
    }
    return [...groups.entries()].sort(([a], [b]) => a.localeCompare(b));
  }, [filteredRows, groupBy]);

  const setFilter = (key: FilterKey) => (event: React.ChangeEvent<HTMLInputElement>) =>
    setFilters((current) => ({ ...current, [key]: event.target.value }));

  return (
    <Paper variant="outlined" sx={{ p: 2 }}>
      <Stack direction={{ xs: "column", md: "row" }} spacing={1} sx={{ alignItems: { md: "center" } }}>
        <Box sx={{ flex: 1 }}>
          <Typography variant="subtitle1">Wide-open product search + pricing</Typography>
          <Typography variant="body2" color="text.secondary">
            Expands product, execution-path, and program variants across the live catalog;
            eligible and conditional rows are priced without reshaping the loan request.
          </Typography>
        </Box>
        <TextField
          select
          size="small"
          label="Strictness"
          value={mode}
          onChange={(event) => setMode(event.target.value as ProductSearchMode)}
          sx={{ minWidth: 140 }}
        >
          <MenuItem value="strict">strict</MenuItem>
          <MenuItem value="conditional">conditional</MenuItem>
        </TextField>
        <FormControlLabel
          control={
            <Checkbox
              checked={responseProfile === "audit"}
              onChange={(event) => setResponseProfile(event.target.checked ? "audit" : "shopping")}
            />
          }
          label="Full audit rows"
        />
        <FormControlLabel
          control={
            <Checkbox
              checked={bestExecution}
              disabled={responseProfile !== "shopping" || !inlinePricing}
              onChange={(event) => setBestExecution(event.target.checked)}
            />
          }
          label="Best execution"
        />
        <FormControlLabel
          control={
            <Checkbox
              checked={includeIneligible}
              onChange={(event) => setIncludeIneligible(event.target.checked)}
            />
          }
          label="Include ineligible"
        />
        <FormControlLabel
          control={
            <Checkbox
              checked={inlinePricing}
              onChange={(event) => setInlinePricing(event.target.checked)}
            />
          }
          label="Price variants"
        />
        <FormControlLabel
          control={
            <Checkbox
              checked={includeTraces}
              disabled={responseProfile !== "audit"}
              onChange={(event) => setIncludeTraces(event.target.checked)}
            />
          }
          label="Decision traces"
        />
        <Button
          variant="contained"
          startIcon={<PlayArrowIcon />}
          onClick={startSearch}
          disabled={runSearch.isPending}
        >
          Run wide search
        </Button>
      </Stack>
      <Typography variant="caption" color="text.secondary">
        Inline pricing uses the shared rate field, defaulting to 6.500 when blank. DU/LPA
        outcomes are sandbox assumptions and are provenance-tagged on every returned row.
        Shopping rows are compact by default; inspect a row to load its exact audit detail.
        Full audit rows and decision traces are explicit opt-ins because wide-open audit
        responses are much larger. Best execution requires pinned inline pricing.
      </Typography>
      {runSearch.error && (
        <Alert severity="error" sx={{ mt: 1 }}>
          {runSearch.error.message}
        </Alert>
      )}

      {report && (
        <Box sx={{ mt: 2 }}>
          <Stack direction="row" spacing={1} useFlexGap sx={{ flexWrap: "wrap", mb: 1.5 }}>
            <Chip label={`${report.summary.candidatesEvaluated} candidates`} />
            {report.summary.catalogPrevalidatedRows > 0 && (
              <Chip
                color="warning"
                variant="outlined"
                label={`${report.summary.catalogPrevalidatedRows} catalog prevalidated`}
              />
            )}
            {report.summary.engineCandidates !== report.summary.candidatesEvaluated && (
              <Chip variant="outlined" label={`${report.summary.engineCandidates} engine candidates`} />
            )}
            {report.summary.evalRuntimes > 0 &&
              report.summary.evalRuntimes < report.summary.engineCandidates && (
                <Chip
                  color="info"
                  variant="outlined"
                  label={`${report.summary.evalRuntimes} eval runtimes`}
                />
              )}
            <Chip color="success" variant="outlined" label={`${report.summary.eligible} eligible`} />
            <Chip color="warning" variant="outlined" label={`${report.summary.conditional} conditional`} />
            <Chip color="error" variant="outlined" label={`${report.summary.ineligible} ineligible`} />
            <Chip variant="outlined" label={`strictness: ${report.mode}`} />
            <Chip
              color={report.responseProfile === "shopping" ? "info" : "default"}
              variant="outlined"
              label={`${report.responseProfile} profile`}
            />
            {report.executionReduction !== "none" && (
              <Chip
                color="info"
                variant="outlined"
                label={`${report.summary.executionReductionDrops} mirror rows reduced`}
              />
            )}
            {report.pricingSummary && (
              <Chip
                color="info"
                variant="outlined"
                label={`${report.pricingSummary.priced}/${report.pricingSummary.candidates} priced in ${report.pricingSummary.elapsedMs.toFixed(1)}ms`}
              />
            )}
          </Stack>

          <Divider sx={{ my: 1.5 }} />
          <Box
            sx={{
              display: "grid",
              gridTemplateColumns: "repeat(auto-fit, minmax(150px, 1fr))",
              gap: 1,
              mb: 1.5,
            }}
          >
            {(Object.keys(FILTER_LABELS) as FilterKey[]).map((key) => (
              <TextField
                key={key}
                select
                size="small"
                label={FILTER_LABELS[key]}
                value={filters[key]}
                onChange={setFilter(key)}
              >
                <MenuItem value={ALL}>All</MenuItem>
                {(filterOptions[key] ?? []).map((value) => (
                  <MenuItem key={value} value={value}>
                    {value}
                  </MenuItem>
                ))}
              </TextField>
            ))}
            <TextField
              select
              size="small"
              label="Group by"
              value={groupBy}
              onChange={(event) => setGroupBy(event.target.value as GroupKey)}
            >
              <MenuItem value="none">No grouping</MenuItem>
              {(Object.keys(FILTER_LABELS) as FilterKey[]).map((key) => (
                <MenuItem key={key} value={key}>
                  {FILTER_LABELS[key]}
                </MenuItem>
              ))}
            </TextField>
          </Box>

          <Box sx={{ overflowX: "auto" }}>
            <Table size="small">
              <TableHead>
                <TableRow>
                  <TableCell>Variant</TableCell>
                  <TableCell>Status</TableCell>
                  <TableCell>Agency / investor</TableCell>
                  <TableCell>Product shape</TableCell>
                  <TableCell>Programs</TableCell>
                  <TableCell align="right">Price</TableCell>
                  <TableCell align="right">Adjustments</TableCell>
                  <TableCell>Cost components</TableCell>
                  <TableCell />
                </TableRow>
              </TableHead>
              <TableBody>
                {groupedRows.map(([group, rows]) => (
                  <Fragment key={`group-rows:${group}`}>
                    {groupBy !== "none" && (
                      <TableRow key={`group:${group}`} sx={{ bgcolor: "action.hover" }}>
                        <TableCell colSpan={9}>
                          <Typography variant="subtitle2">
                            {group} · {rows.length} row{rows.length === 1 ? "" : "s"}
                          </Typography>
                        </TableCell>
                      </TableRow>
                    )}
                    {rows.map((row) => {
                      const line = firstPricingLine(row);
                      const componentCount = line?.costComponents?.length ?? 0;
                      return (
                        <Fragment key={`outcome:${row.key}`}>
                          <TableRow key={row.key} hover selected={expanded === row.key}>
                            <TableCell>
                              <Typography variant="body2" sx={{ fontWeight: 600 }}>
                                {row.key}
                              </Typography>
                              <Typography variant="caption" color="text.secondary">
                                {row.product.name}
                              </Typography>
                            </TableCell>
                            <TableCell>
                              <Chip
                                size="small"
                                label={row.status}
                                color={
                                  row.status === "eligible"
                                    ? "success"
                                    : row.status === "conditional"
                                      ? "warning"
                                      : "error"
                                }
                                variant="outlined"
                              />
                            </TableCell>
                            <TableCell>
                              {row.dimensions.agency}
                              <Typography variant="caption" color="text.secondary" sx={{ display: "block" }}>
                                {row.dimensions.investor ?? "unowned"}
                              </Typography>
                            </TableCell>
                            <TableCell>
                              {row.dimensions.loanType} · {row.dimensions.productFamily}
                              <Typography variant="caption" color="text.secondary" sx={{ display: "block" }}>
                                {row.dimensions.amortization} · {row.dimensions.termMonths}mo ·{" "}
                                {row.dimensions.executionPath ?? "unspecified"}
                              </Typography>
                            </TableCell>
                            <TableCell>{programCodes(row).join(" + ") || "—"}</TableCell>
                            <TableCell align="right">
                              {line ? line.price.toFixed(3) : row.pricing?.status === "unpriced" ? "unpriced" : "—"}
                            </TableCell>
                            <TableCell align="right">
                              {line ? line.adjustmentTotal.toFixed(3) : "—"}
                            </TableCell>
                            <TableCell>
                              {line ? `${componentCount} typed` : "—"}
                              {line && componentCount > 0 && (
                                <Typography variant="caption" color="text.secondary" sx={{ display: "block" }}>
                                  {(line.costComponents ?? [])
                                    .slice(0, 2)
                                    .map((component) => component.type)
                                    .join(", ")}
                                  {(line.costComponents?.length ?? 0) > 2 ? "…" : ""}
                                </Typography>
                              )}
                            </TableCell>
                            <TableCell align="right">
                              <Button
                                size="small"
                                onClick={() => setExpanded(expanded === row.key ? null : row.key)}
                              >
                                {expanded === row.key ? "Hide" : "Inspect"}
                              </Button>
                            </TableCell>
                          </TableRow>
                          <TableRow key={`${row.key}:detail`}>
                            <TableCell colSpan={9} sx={{ p: 0, borderBottom: expanded === row.key ? undefined : 0 }}>
                              <Collapse in={expanded === row.key} unmountOnExit>
                                {report.responseProfile === "shopping" && lastRequest ? (
                                  <ShoppingAuditDetail row={row} request={lastRequest} trace={false} />
                                ) : (
                                  <OutcomeDetail row={row} trace={includeTraces} />
                                )}
                              </Collapse>
                            </TableCell>
                          </TableRow>
                        </Fragment>
                      );
                    })}
                  </Fragment>
                ))}
              </TableBody>
            </Table>
          </Box>
          {filteredRows.length === 0 && (
            <Alert severity="info" sx={{ mt: 1 }}>
              No variants match the selected filters.
            </Alert>
          )}
        </Box>
      )}
    </Paper>
  );
}
