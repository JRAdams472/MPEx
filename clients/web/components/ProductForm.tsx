"use client";

import Alert from "@mui/material/Alert";
import Box from "@mui/material/Box";
import Button from "@mui/material/Button";
import Divider from "@mui/material/Divider";
import FormControlLabel from "@mui/material/FormControlLabel";
import MenuItem from "@mui/material/MenuItem";
import Paper from "@mui/material/Paper";
import Switch from "@mui/material/Switch";
import TextField from "@mui/material/TextField";
import Typography from "@mui/material/Typography";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useRouter } from "next/navigation";
import { useMemo, useState } from "react";

import {
  endpoints,
  type Product,
  type ProductWriteError,
  type ProductWritePayload,
} from "@/lib/api";

const LOAN_TYPES = ["conventional", "fha", "va", "usda", "jumbo"];
const AMORTIZATIONS = ["fixed", "arm"];
const AGENCIES = ["fnma", "fhlmc", "gnma-fha", "gnma-va", "gnma-usda", "non-agency"];
const INTEREST_ONLY = ["none", "optional", "required"];
const CATALOG_LANES = ["live", "test"];

interface FormState {
  code: string;
  name: string;
  description: string;
  loanType: string;
  amortization: string;
  termMonths: string;
  exactTermMonths: string;
  armInitialFixedMonths: string;
  interestOnly: string;
  agency: string;
  investor: string;
  executionPaths: string;
  productFamily: string;
  eligibilityBase: string;
  rateSheetKey: string;
  catalogLane: string;
  active: boolean;
  prevalidation: string;
  armIndex: string;
  armMargin: string;
  armCapFamily: string;
}

function fromProduct(p?: Product): FormState {
  return {
    code: p?.code ?? "",
    name: p?.name ?? "",
    description: p?.description ?? "",
    loanType: p?.loanType ?? "conventional",
    amortization: p?.amortization ?? "fixed",
    termMonths: String(p?.termMonths ?? 360),
    exactTermMonths: p?.exactTermMonths != null ? String(p.exactTermMonths) : "",
    armInitialFixedMonths:
      p?.armInitialFixedMonths != null ? String(p.armInitialFixedMonths) : "",
    interestOnly: p?.interestOnly ?? "none",
    agency: p?.agency ?? "non-agency",
    investor: p?.investor ?? "",
    executionPaths: (p?.executionPaths ?? ["manual"]).join(", "),
    productFamily: p?.productFamily ?? "",
    eligibilityBase: p?.eligibilityBase ?? "",
    rateSheetKey: p?.rateSheetKey ?? "",
    catalogLane: p?.catalogLane ?? "live",
    active: p?.active ?? true,
    prevalidation:
      p?.prevalidation != null ? JSON.stringify(p.prevalidation, null, 2) : "",
    armIndex: p?.armIndex ?? "",
    armMargin: p?.armMargin != null ? String(p.armMargin) : "",
    armCapFamily: p?.armCapFamily ?? "",
  };
}

const num = (v: string): number | null => {
  const t = v.trim();
  if (t === "") return null;
  const n = Number(t);
  return Number.isFinite(n) ? n : null;
};

/**
 * Client-side mirror of the server validations that do not need database
 * references. Returns camelCase-keyed errors matching the server's `fields`
 * shape so both render through the same path.
 */
export function validateForm(f: FormState): Record<string, string> {
  const errors: Record<string, string> = {};
  if (f.code.trim() !== "" && !/^[A-Za-z0-9][A-Za-z0-9._-]{0,127}$/.test(f.code.trim())) {
    errors.code = "Letters, digits, dot/underscore/dash; must start alphanumeric.";
  }
  if (f.name.trim() === "") errors.name = "Name is required.";
  if (f.productFamily.trim() === "") errors.productFamily = "Product family is required.";
  const term = num(f.termMonths);
  if (term === null || term < 1 || term > 600 || !Number.isInteger(term)) {
    errors.termMonths = "Integer months, 1-600.";
  }
  if (f.exactTermMonths.trim() !== "") {
    const exact = num(f.exactTermMonths);
    if (exact === null || exact < 1 || exact > 600 || !Number.isInteger(exact)) {
      errors.exactTermMonths = "Blank or integer months, 1-600.";
    }
  }
  if (f.amortization === "arm" && f.armInitialFixedMonths.trim() === "") {
    errors.armInitialFixedMonths = "Required for ARM products.";
  }
  if (f.armInitialFixedMonths.trim() !== "") {
    const fixed = num(f.armInitialFixedMonths);
    if (fixed === null || fixed <= 0 || !Number.isInteger(fixed)) {
      errors.armInitialFixedMonths = "Blank or a positive integer.";
    }
  }
  const paths = f.executionPaths
    .split(",")
    .map((p) => p.trim())
    .filter((p) => p !== "");
  if (paths.some((p) => !/^[a-z0-9-]{1,64}$/.test(p))) {
    errors.executionPaths = "Comma-separated lowercase slugs (a-z, 0-9, dash).";
  } else if (new Set(paths).size !== paths.length) {
    errors.executionPaths = "Duplicate execution paths.";
  }
  if (f.armMargin.trim() !== "") {
    const margin = num(f.armMargin);
    if (margin === null || margin < 0 || margin >= 20) {
      errors.armMargin = "Blank or a finite number within [0, 20).";
    }
  }
  if (f.prevalidation.trim() !== "") {
    try {
      const parsed = JSON.parse(f.prevalidation);
      if (typeof parsed !== "object" || parsed === null || Array.isArray(parsed)) {
        errors.prevalidation = "Must be a JSON object (schema v1 spec).";
      }
    } catch {
      errors.prevalidation = "Invalid JSON — fix before saving.";
    }
  }
  return errors;
}

export function toPayload(f: FormState): ProductWritePayload {
  const paths = f.executionPaths
    .split(",")
    .map((p) => p.trim())
    .filter((p) => p !== "");
  return {
    name: f.name.trim(),
    description: f.description,
    loanType: f.loanType,
    amortization: f.amortization,
    termMonths: Number(f.termMonths),
    exactTermMonths: num(f.exactTermMonths),
    armInitialFixedMonths: num(f.armInitialFixedMonths),
    interestOnly: f.interestOnly,
    agency: f.agency,
    investor: f.investor.trim() === "" ? null : f.investor.trim(),
    executionPaths: paths,
    productFamily: f.productFamily.trim(),
    eligibilityBase: f.eligibilityBase.trim() === "" ? null : f.eligibilityBase.trim(),
    rateSheetKey: f.rateSheetKey.trim() === "" ? null : f.rateSheetKey.trim(),
    catalogLane: f.catalogLane,
    active: f.active,
    prevalidation: f.prevalidation.trim() === "" ? null : JSON.parse(f.prevalidation),
    armIndex: f.armIndex.trim() === "" ? null : f.armIndex.trim(),
    armMargin: num(f.armMargin),
    armCapFamily: f.armCapFamily.trim() === "" ? null : f.armCapFamily.trim(),
  };
}

/**
 * Sectioned product create/edit form (MPE-449). Admin-gated by the caller —
 * the API independently rejects non-admin writes. Server field errors are
 * merged over client validation errors so reference failures (unknown
 * investor, missing decision key) highlight the same inputs.
 */
export default function ProductForm({
  mode,
  initial,
}: {
  mode: "create" | "edit";
  initial?: Product;
}) {
  const router = useRouter();
  const queryClient = useQueryClient();
  const [form, setForm] = useState<FormState>(() => fromProduct(initial));
  const [serverFields, setServerFields] = useState<Record<string, string>>({});
  const [topError, setTopError] = useState<string | null>(null);

  const investors = useQuery({ queryKey: ["investors"], queryFn: endpoints.investors });
  const decisions = useQuery({
    queryKey: ["decisions"],
    queryFn: () => endpoints.decisions(),
  });
  const rateSheets = useQuery({
    queryKey: ["rateSheets"],
    queryFn: () => endpoints.rateSheets(),
  });

  const clientErrors = useMemo(() => validateForm(form), [form]);
  // Client errors only render once the user tries to save — an untouched
  // blank create form should not light up red on first paint.
  const [touchedClientValidation, setTouchedClientValidation] = useState(false);
  const fieldError = (name: string): string | null =>
    serverFields[name] ?? (touchedClientValidation ? clientErrors[name] ?? null : null);

  const set = <K extends keyof FormState>(key: K, value: FormState[K]) => {
    setForm((f) => ({ ...f, [key]: value }));
    setServerFields((prev) => {
      if (!(key in prev)) return prev;
      const next = { ...prev };
      delete next[key as string];
      return next;
    });
  };

  const save = useMutation({
    mutationFn: async () => {
      const payload = toPayload(form);
      const result =
        mode === "create"
          ? await endpoints.createProduct({ ...payload, code: form.code.trim() })
          : await endpoints.updateProduct(initial!.code, payload);
      if (result.status >= 400) {
        const data = result.data as ProductWriteError;
        if (data.fields) setServerFields(data.fields);
        throw new Error(
          data.fields
            ? "Fix the highlighted fields and save again."
            : data.error ?? `HTTP ${result.status}`,
        );
      }
      return result.data as { product: Product };
    },
    onSuccess: async ({ product }) => {
      setServerFields({});
      setTopError(null);
      await queryClient.invalidateQueries({ queryKey: ["products"] });
      router.push(`/products/${encodeURIComponent(product.code)}`);
    },
    onError: (err) => setTopError(`${err}`),
  });

  const canSave =
    Object.keys(clientErrors).length === 0 &&
    (mode === "edit" || form.code.trim() !== "") &&
    !save.isPending;

  const decisionKeys = useMemo(() => {
    const keys = new Set((decisions.data?.decisions ?? []).map((d) => d.key));
    if (form.eligibilityBase) keys.add(form.eligibilityBase);
    return [...keys].sort();
  }, [decisions.data, form.eligibilityBase]);
  const sheetKeys = useMemo(() => {
    const keys = new Set((rateSheets.data?.rateSheets ?? []).map((r) => r.key));
    if (form.rateSheetKey) keys.add(form.rateSheetKey);
    return [...keys].sort();
  }, [rateSheets.data, form.rateSheetKey]);

  const field = (
    name: string,
    label: string,
    value: string,
    onChange: (v: string) => void,
    opts: {
      select?: string[];
      width?: number;
      helper?: string;
      multiline?: boolean;
      mono?: boolean;
      disabled?: boolean;
      placeholder?: string;
    } = {},
  ) => (
    <TextField
      key={name}
      label={label}
      size="small"
      value={value}
      select={opts.select !== undefined}
      multiline={opts.multiline}
      minRows={opts.multiline ? 6 : undefined}
      disabled={opts.disabled}
      placeholder={opts.placeholder}
      error={fieldError(name) !== null}
      helperText={fieldError(name) ?? opts.helper}
      onChange={(e) => onChange(e.target.value)}
      slotProps={
        opts.mono
          ? { input: { sx: { fontFamily: "monospace", fontSize: 13 } } }
          : undefined
      }
      sx={{ minWidth: opts.width ?? 200, flexGrow: opts.multiline ? 1 : 0 }}
    >
      {opts.select?.map((v) => (
        <MenuItem key={v} value={v}>
          {v === "" ? "— none —" : v}
        </MenuItem>
      ))}
    </TextField>
  );

  return (
    <Paper variant="outlined" sx={{ p: 2, mb: 3 }}>
      <Typography variant="h6" gutterBottom>
        {mode === "create" ? "New product" : "Edit catalog fields"}
      </Typography>
      <Typography variant="body2" color="text.secondary" sx={{ mb: 2, maxWidth: "72ch" }}>
        Products are versioned artifacts promoted exactly like decisions and
        matrices. Saving writes the dev working copy (a draft): dev evaluation
        sees it immediately, and publishing stamps an immutable version that
        promotion carries to downstream lanes. Structural validation runs at
        save time; referential integrity is enforced at publish — a draft may
        be incomplete while you iterate. Deactivation is itself versioned:
        historic evaluation still reproduces the product as it was. Rate
        source and lender margin keep their dedicated editors below.
      </Typography>

      <Typography variant="subtitle2" gutterBottom>
        Identity
      </Typography>
      <Box sx={{ display: "flex", gap: 2, flexWrap: "wrap", mb: 2 }}>
        {mode === "create" &&
          field("code", "Code", form.code, (v) => set("code", v.toUpperCase()), {
            width: 160,
            mono: true,
            helper: "Immutable after creation",
          })}
        {field("name", "Name", form.name, (v) => set("name", v), { width: 320 })}
        {field("description", "Description", form.description, (v) => set("description", v), {
          width: 420,
        })}
      </Box>

      <Divider sx={{ my: 2 }} />
      <Typography variant="subtitle2" gutterBottom>
        Product shape
      </Typography>
      <Box sx={{ display: "flex", gap: 2, flexWrap: "wrap", mb: 2 }}>
        {field("loanType", "Loan type", form.loanType, (v) => set("loanType", v), {
          select: LOAN_TYPES,
          width: 150,
        })}
        {field("amortization", "Amortization", form.amortization, (v) => set("amortization", v), {
          select: AMORTIZATIONS,
          width: 130,
        })}
        {field("termMonths", "Term bucket (mo)", form.termMonths, (v) => set("termMonths", v), {
          width: 130,
          mono: true,
        })}
        {field(
          "exactTermMonths",
          "Exact term (mo)",
          form.exactTermMonths,
          (v) => set("exactTermMonths", v),
          { width: 130, mono: true, helper: "Blank inherits the bucket anchor" },
        )}
        {field(
          "armInitialFixedMonths",
          "ARM fixed (mo)",
          form.armInitialFixedMonths,
          (v) => set("armInitialFixedMonths", v),
          { width: 130, mono: true, helper: "Required for ARMs" },
        )}
        {field("interestOnly", "Interest only", form.interestOnly, (v) => set("interestOnly", v), {
          select: INTEREST_ONLY,
          width: 130,
        })}
        {field("armIndex", "ARM index", form.armIndex, (v) => set("armIndex", v), {
          width: 110,
          placeholder: "SOFR",
        })}
        {field("armMargin", "ARM margin", form.armMargin, (v) => set("armMargin", v), {
          width: 110,
          mono: true,
        })}
        {field("armCapFamily", "ARM caps", form.armCapFamily, (v) => set("armCapFamily", v), {
          width: 110,
        })}
      </Box>

      <Divider sx={{ my: 2 }} />
      <Typography variant="subtitle2" gutterBottom>
        Execution binding
      </Typography>
      <Box sx={{ display: "flex", gap: 2, flexWrap: "wrap", mb: 2 }}>
        {field("agency", "Agency", form.agency, (v) => set("agency", v), {
          select: AGENCIES,
          width: 150,
        })}
        {field("investor", "Investor", form.investor, (v) => set("investor", v), {
          select: ["", ...(investors.data?.investors ?? []).map((i) => i.code)],
          width: 200,
          helper: "Execution owner — must exist in the investor catalog",
        })}
        {field(
          "executionPaths",
          "Execution paths",
          form.executionPaths,
          (v) => set("executionPaths", v),
          { width: 240, mono: true, helper: "Comma-separated, e.g. du, manual" },
        )}
        {field("productFamily", "Product family", form.productFamily, (v) => set("productFamily", v), {
          width: 160,
        })}
        {field(
          "eligibilityBase",
          "Eligibility base",
          form.eligibilityBase,
          (v) => set("eligibilityBase", v),
          {
            select: ["", ...decisionKeys],
            width: 320,
            helper: "Shared base decision key composed at eval time",
          },
        )}
        {field("rateSheetKey", "Rate sheet key", form.rateSheetKey, (v) => set("rateSheetKey", v), {
          select: ["", ...sheetKeys],
          width: 220,
          helper: "Blank prices from the product's own sheet key",
        })}
      </Box>

      <Divider sx={{ my: 2 }} />
      <Typography variant="subtitle2" gutterBottom>
        Release disposition
      </Typography>
      <Box sx={{ display: "flex", gap: 3, flexWrap: "wrap", alignItems: "center", mb: 2 }}>
        {field("catalogLane", "Catalog lane", form.catalogLane, (v) => set("catalogLane", v), {
          select: CATALOG_LANES,
          width: 140,
          helper: "test lanes never scan in default live search",
        })}
        <FormControlLabel
          control={
            <Switch
              checked={form.active}
              onChange={(e) => set("active", e.target.checked)}
            />
          }
          label={
            form.active
              ? "Active — visible to search"
              : "Inactive — hidden from search, history preserved"
          }
        />
      </Box>

      <Divider sx={{ my: 2 }} />
      <Typography variant="subtitle2" gutterBottom>
        Catalog prevalidation
      </Typography>
      <Typography variant="body2" color="text.secondary" sx={{ mb: 1, maxWidth: "72ch" }}>
        Optional schema-v1 JSON. Rules may only reject a candidate when a
        present fact conclusively violates a catalog-owned constraint — the
        server validates the spec through the same parser evaluation uses.
      </Typography>
      <Box sx={{ display: "flex", mb: 2 }}>
        {field(
          "prevalidation",
          "Prevalidation spec (JSON)",
          form.prevalidation,
          (v) => set("prevalidation", v),
          { multiline: true, mono: true, width: 640, helper: "Blank = no catalog prevalidation" },
        )}
      </Box>

      {topError && (
        <Alert severity="error" sx={{ mb: 2 }}>
          {topError}
        </Alert>
      )}
      <Box sx={{ display: "flex", gap: 2 }}>
        <Button
          variant="contained"
          disabled={!canSave}
          onClick={() => {
            setTouchedClientValidation(true);
            if (Object.keys(validateForm(form)).length === 0) save.mutate();
          }}
        >
          {save.isPending ? "Saving…" : mode === "create" ? "Create product" : "Save changes"}
        </Button>
        <Button variant="text" onClick={() => router.back()}>
          Cancel
        </Button>
      </Box>
    </Paper>
  );
}
