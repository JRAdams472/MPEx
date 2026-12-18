"use client";

import Typography from "@mui/material/Typography";
import Paper from "@mui/material/Paper";
import Alert from "@mui/material/Alert";
import Chip from "@mui/material/Chip";
import Divider from "@mui/material/Divider";
import Box from "@mui/material/Box";
import Button from "@mui/material/Button";
import TextField from "@mui/material/TextField";
import MenuItem from "@mui/material/MenuItem";
import Link from "next/link";
import { useParams } from "next/navigation";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";

import { endpoints, mutationError, type Product } from "@/lib/api";
import { parseMarginInput } from "@/lib/margin";
import ProductForm from "@/components/ProductForm";
import StatusChip from "@/components/StatusChip";
import { useMe } from "@/lib/me";

export default function ProductDetailPage() {
  const { code } = useParams<{ code: string }>();

  const products = useQuery({ queryKey: ["products"], queryFn: endpoints.products });
  const decisions = useQuery({
    queryKey: ["decisions"],
    queryFn: () => endpoints.decisions(),
  });

  const product = products.data?.products.find((p) => p.code === code);
  const productDecisions =
    decisions.data?.decisions.filter((d) => d.productCode === code) ?? [];

  if (products.error) return <Alert severity="error">{`${products.error}`}</Alert>;
  if (products.data && !product)
    return <Alert severity="warning">Unknown product {code}</Alert>;

  return (
    <>
      <Typography variant="h4" component="h1" gutterBottom>
        {product?.name ?? code}
      </Typography>
      {product && (
        <Paper variant="outlined" sx={{ p: 2, mb: 3 }}>
          <Box sx={{ display: "flex", gap: 3, flexWrap: "wrap" }}>
            <Field label="Code" value={product.code} />
            <Field label="Loan type" value={product.loanType} />
            <Field label="Agency" value={product.agency ?? "—"} />
            <Field label="Amortization" value={product.amortization} />
            <Field label="Term bucket anchor" value={`${product.termMonths} mo`} />
            <Field
              label="Eligibility base"
              value={product.eligibilityBase ?? "—"}
            />
            <Field
              label="Status"
              value={
                <Chip
                  label={product.active ? "active" : "inactive"}
                  size="small"
                  color={product.active ? "success" : "default"}
                  variant="outlined"
                />
              }
            />
            <Field
              label="Lifecycle"
              value={
                <StatusChip
                  status={product.status ?? "published"}
                  hasPublished={product.hasPublished}
                />
              }
            />
          </Box>
          {product.description && (
            <Typography variant="body2" color="text.secondary" sx={{ mt: 2 }}>
              {product.description}
            </Typography>
          )}
          <Typography variant="body2" color="text.secondary" sx={{ mt: 2 }}>
            Bucket semantics: this product anchors a term range rather than one
            exact term. In-bucket scenarios share its base curve; exact-term
            differences price through term-adjustment matrices.
          </Typography>
        </Paper>
      )}
      {product && <AdminEditGate product={product} />}
      {product && (
        <RateSourceCard
          key={`${product.mndLabel}-${product.baseProductCode}-${product.rateAdjustment}`}
          product={product}
          products={products.data?.products ?? []}
        />
      )}

      <Typography variant="h6" gutterBottom>
        Rules for this product
      </Typography>
      {productDecisions.length === 0 && (
        <Typography variant="body2" color="text.secondary">
          No decisions linked to {code}.
        </Typography>
      )}
      {productDecisions.map((d) => (
        <Paper key={d.key} variant="outlined" sx={{ p: 2, mb: 1 }}>
          <Box sx={{ display: "flex", alignItems: "center", gap: 2 }}>
            <Typography
              component={Link}
              href={`/decisions/${encodeURIComponent(d.key)}`}
              sx={{ color: "primary.main", fontWeight: 600 }}
            >
              {d.key}
            </Typography>
            <Chip label={d.kind} size="small" variant="outlined" />
            <StatusChip status="draft" hasPublished={d.hasPublished} />
          </Box>
        </Paper>
      ))}

      <VersionHistoryCard code={code} />
    </>
  );
}

/** Versioned lifecycle history (MPE-450): every published stamp per lane
 *  plus the draft working copy, newest first. Products promote exactly like
 *  decisions/matrices, so the publication trail is the governance record. */
function VersionHistoryCard({ code }: { code: string }) {
  const versions = useQuery({
    queryKey: ["productVersions", code],
    queryFn: () => endpoints.productVersions(code),
  });

  return (
    <>
      <Typography variant="h6" gutterBottom sx={{ mt: 3 }}>
        Version history
      </Typography>
      {versions.error && (
        <Alert severity="error">{`${versions.error}`}</Alert>
      )}
      {versions.data && versions.data.versions.length === 0 && (
        <Typography variant="body2" color="text.secondary">
          No versioned rows for {code} yet.
        </Typography>
      )}
      {versions.data?.versions.map((v) => (
        <Paper
          key={`${v.status}-${v.env}-${v.publishedAt ?? v.updatedAt}`}
          variant="outlined"
          sx={{ p: 2, mb: 1 }}
        >
          <Box sx={{ display: "flex", alignItems: "center", gap: 2, flexWrap: "wrap" }}>
            <StatusChip status={v.status} hasPublished />
            <Chip label={v.env} size="small" variant="outlined" color="info" />
            <Typography variant="body2" color="text.secondary">
              {v.status === "draft"
                ? `working copy — updated ${new Date(v.updatedAt).toLocaleString()}`
                : `published ${v.publishedAt ? new Date(v.publishedAt).toLocaleString() : ""}`}
            </Typography>
            {v.publicationLabel && (
              <Typography variant="body2" color="text.secondary">
                — {v.publicationLabel}
              </Typography>
            )}
          </Box>
        </Paper>
      ))}
    </>
  );
}

/** Edit surface is admin-only; viewers and pricers keep the read-only
 *  summary. Keyed by updatedAt-ish inputs so a save resets local state. */
function AdminEditGate({ product }: { product: Product }) {
  const { isAdmin } = useMe();
  if (!isAdmin) return null;
  return <ProductForm mode="edit" initial={product} />;
}

type SourceMode = "manual" | "index" | "derived";

/// Admin-editable rate source: `index` = MND index base product,
/// `derived` = base product + adjustment, `manual` = hand-built sheet.
function RateSourceCard({
  product,
  products,
}: {
  product: Product;
  products: Product[];
}) {
  const queryClient = useQueryClient();
  const { canPublish } = useMe();
  const index = useQuery({ queryKey: ["rateIndex"], queryFn: endpoints.rateIndex });
  const pricingSettings = useQuery({
    queryKey: ["pricingSettings"],
    queryFn: endpoints.pricingSettings,
    enabled: canPublish,
  });

  const initial: SourceMode = product.mndLabel
    ? "index"
    : product.baseProductCode
      ? "derived"
      : "manual";
  const [mode, setMode] = useState<SourceMode>(initial);
  const [label, setLabel] = useState(product.mndLabel ?? "");
  const [base, setBase] = useState(product.baseProductCode ?? "");
  const [adj, setAdj] = useState(String(product.rateAdjustment));
  const [dirty, setDirty] = useState(false);
  const [margin, setMargin] = useState(
    product.margin === null ? "" : product.margin.toFixed(3),
  );
  const [marginDirty, setMarginDirty] = useState(false);
  const [savedMargin, setSavedMargin] = useState<number | null | undefined>();

  const save = useMutation({
    mutationFn: () =>
      endpoints.saveProductRateConfig(product.code, {
        mndLabel: mode === "index" ? label : null,
        baseProductCode: mode === "derived" ? base : null,
        rateAdjustment: mode === "derived" ? parseFloat(adj) || 0 : 0,
      }),
    onSuccess: async ({ status }) => {
      if (status >= 400) return;
      setDirty(false);
      await queryClient.invalidateQueries({ queryKey: ["products"] });
    },
  });
  const saveMargin = useMutation({
    mutationFn: () => {
      const parsed = parseMarginInput(margin, { allowBlank: true });
      if (!parsed.ok) throw new Error("invalid margin");
      return endpoints.saveProductMargin(product.code, parsed.margin);
    },
    onSuccess: async ({ status, data }) => {
      if (status >= 400) return;
      setMarginDirty(false);
      setSavedMargin(data.margin);
      await queryClient.invalidateQueries({ queryKey: ["products"] });
    },
  });
  const saveError = mutationError(save);
  const marginError = mutationError(saveMargin);
  const parsedMargin = parseMarginInput(margin, { allowBlank: true });
  const marginValidationError = parsedMargin.ok
    ? null
    : "Blank inherits the global default; otherwise enter a finite margin within ±5 points.";
  const globalMargin = pricingSettings.data?.lenderMargin;
  const baseOptions = products.filter((p) => p.mndLabel && p.code !== product.code);
  const canSave =
    dirty &&
    (mode === "manual" ||
      (mode === "index" && label !== "") ||
      (mode === "derived" && base !== "" && adj.trim() !== "" && isFinite(parseFloat(adj))));

  return (
    <Paper variant="outlined" sx={{ p: 2, mb: 3 }}>
      <Typography variant="h6" gutterBottom>
        Rate source
      </Typography>
      <Typography variant="body2" color="text.secondary" sx={{ mb: 2 }}>
        How the daily index import prices this product&rsquo;s sheet — base
        products take the index rate directly; derived products take a base
        product&rsquo;s rate plus an adjustment.
      </Typography>
      <Box sx={{ display: "flex", gap: 2, flexWrap: "wrap", alignItems: "center" }}>
        <TextField
          select
          label="Source"
          size="small"
          value={mode}
          disabled={!canPublish}
          onChange={(e) => {
            setMode(e.target.value as SourceMode);
            setDirty(true);
          }}
          sx={{ minWidth: 140 }}
        >
          <MenuItem value="manual">manual</MenuItem>
          <MenuItem value="index">MND index</MenuItem>
          <MenuItem value="derived">derived</MenuItem>
        </TextField>
        {mode === "index" && (
          <TextField
            select
            label="Index product"
            size="small"
            value={label}
            disabled={!canPublish}
            onChange={(e) => {
              setLabel(e.target.value);
              setDirty(true);
            }}
            sx={{ minWidth: 180 }}
          >
            {(index.data?.indexLabels ?? []).map((l) => (
              <MenuItem key={l} value={l}>
                {l}
              </MenuItem>
            ))}
          </TextField>
        )}
        {mode === "derived" && (
          <>
            <TextField
              select
              label="Base product"
              size="small"
              value={base}
              disabled={!canPublish}
              onChange={(e) => {
                setBase(e.target.value);
                setDirty(true);
              }}
              sx={{ minWidth: 180 }}
            >
              {baseOptions.map((p) => (
                <MenuItem key={p.code} value={p.code}>
                  {p.code} — {p.name}
                </MenuItem>
              ))}
            </TextField>
            <TextField
              label="Adjustment"
              size="small"
              value={adj}
              disabled={!canPublish}
              onChange={(e) => {
                setAdj(e.target.value);
                setDirty(true);
              }}
              slotProps={{
                input: {
                  sx: { fontFamily: "monospace", fontSize: 13 },
                  endAdornment: (
                    <Typography variant="caption" color="text.secondary">
                      pts
                    </Typography>
                  ),
                },
              }}
              sx={{ width: 120 }}
            />
          </>
        )}
        {canPublish && (
          <Button
            variant="contained"
            size="small"
            disabled={!canSave || save.isPending}
            onClick={() => save.mutate()}
          >
            Save
          </Button>
        )}
      </Box>

      <Divider sx={{ my: 2 }} />
      <Typography variant="subtitle2" gutterBottom>
        Lender margin
      </Typography>
      <Typography variant="body2" color="text.secondary" sx={{ mb: 1.5, maxWidth: "68ch" }}>
        Override the global margin for this product&rsquo;s generated ladder.
        Leave blank to inherit{globalMargin !== undefined ? ` the global default (${globalMargin.toFixed(3)} pts)` : " the global default"}.
        Changes apply to the next rate-index import, not retroactively.
      </Typography>
      <Box sx={{ display: "flex", gap: 2, flexWrap: "wrap", alignItems: "center" }}>
        <TextField
          label="Product margin override"
          size="small"
          value={margin}
          placeholder="inherit"
          error={marginValidationError !== null}
          helperText={marginValidationError ?? "Blank = inherit the global default"}
          disabled={!canPublish}
          onChange={(e) => {
            setMargin(e.target.value);
            setMarginDirty(true);
            setSavedMargin(undefined);
          }}
          slotProps={{
            input: {
              sx: { fontFamily: "monospace", fontSize: 13 },
              endAdornment: (
                <Typography variant="caption" color="text.secondary">
                  pts
                </Typography>
              ),
            },
          }}
          sx={{ width: 220 }}
        />
        <Chip
          size="small"
          variant="outlined"
          color={product.margin === null ? "default" : "warning"}
          label={
            product.margin === null
              ? `saved: inherits global${globalMargin !== undefined ? ` (${globalMargin.toFixed(3)} pts)` : ""}`
              : `saved override: ${product.margin.toFixed(3)} pts`
          }
        />
        {canPublish && (
          <Button
            variant="outlined"
            size="small"
            disabled={!marginDirty || !parsedMargin.ok || saveMargin.isPending}
            onClick={() => saveMargin.mutate()}
          >
            Save margin
          </Button>
        )}
      </Box>
      {marginError && (
        <Alert severity="error" sx={{ mt: 2 }}>
          {marginError}
        </Alert>
      )}
      {savedMargin !== undefined && !marginError && (
        <Alert severity="success" sx={{ mt: 2 }}>
          {savedMargin === null
            ? "Product margin override cleared — this product inherits the global default."
            : `Product margin override saved at ${savedMargin.toFixed(3)} points.`}
        </Alert>
      )}
      {saveError && (
        <Alert severity="error" sx={{ mt: 2 }}>
          {saveError}
        </Alert>
      )}
    </Paper>
  );
}

function Field({ label, value }: { label: string; value: React.ReactNode }) {
  return (
    <Box>
      <Typography variant="caption" color="text.secondary">
        {label}
      </Typography>
      <Typography variant="body1" component="div">
        {value}
      </Typography>
    </Box>
  );
}
