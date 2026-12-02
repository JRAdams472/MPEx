"use client";

import Typography from "@mui/material/Typography";

import Paper from "@mui/material/Paper";

import Table from "@mui/material/Table";

import TableBody from "@mui/material/TableBody";

import TableCell from "@mui/material/TableCell";

import TableContainer from "@mui/material/TableContainer";

import TableHead from "@mui/material/TableHead";

import TableRow from "@mui/material/TableRow";

import Alert from "@mui/material/Alert";

import Button from "@mui/material/Button";

import Dialog from "@mui/material/Dialog";

import DialogTitle from "@mui/material/DialogTitle";

import DialogContent from "@mui/material/DialogContent";

import DialogActions from "@mui/material/DialogActions";

import TextField from "@mui/material/TextField";

import MenuItem from "@mui/material/MenuItem";

import Box from "@mui/material/Box";

import Chip from "@mui/material/Chip";

import Tooltip from "@mui/material/Tooltip";

import Link from "next/link";

import { useRouter } from "next/navigation";

import { useQuery, useMutation, useQueryClient } from "@tanstack/react-query";

import { useState } from "react";


import { endpoints, type RateIndexImport, type RateIndexImportRow } from "@/lib/api";

import StatusChip from "@/components/StatusChip";
import { useMe } from "@/lib/me";


// Market-anchored starter ladder (par 6.500, margin 1.000, MPE-397 default
// curve) — mirrors the seed sheets; the grid editor reshapes it freely.
const STARTER_SPEC = {"rates":[5.0,5.125,5.25,5.375,5.5,5.625,5.75,5.875,6.0,6.125,6.25,6.375,6.5,6.625,6.75,6.875,7.0,7.125,7.25,7.375,7.5,7.625,7.75,7.875,8.0],"lockTerms":[15,30,45,60],"prices":{"5:15":93.075,"5:30":92.95,"5:45":92.825,"5:60":92.7,"5.125:15":93.625,"5.125:30":93.5,"5.125:45":93.375,"5.125:60":93.25,"5.25:15":94.175,"5.25:30":94.05,"5.25:45":93.925,"5.25:60":93.8,"5.375:15":94.725,"5.375:30":94.6,"5.375:45":94.475,"5.375:60":94.35,"5.5:15":95.275,"5.5:30":95.15,"5.5:45":95.025,"5.5:60":94.9,"5.625:15":95.825,"5.625:30":95.7,"5.625:45":95.575,"5.625:60":95.45,"5.75:15":96.325,"5.75:30":96.2,"5.75:45":96.075,"5.75:60":95.95,"5.875:15":96.825,"5.875:30":96.7,"5.875:45":96.575,"5.875:60":96.45,"6:15":97.325,"6:30":97.2,"6:45":97.075,"6:60":96.95,"6.125:15":97.825,"6.125:30":97.7,"6.125:45":97.575,"6.125:60":97.45,"6.25:15":98.275,"6.25:30":98.15,"6.25:45":98.025,"6.25:60":97.9,"6.375:15":98.725,"6.375:30":98.6,"6.375:45":98.475,"6.375:60":98.35,"6.5:15":99.125,"6.5:30":99.0,"6.5:45":98.875,"6.5:60":98.75,"6.625:15":99.45,"6.625:30":99.325,"6.625:45":99.2,"6.625:60":99.075,"6.75:15":99.725,"6.75:30":99.6,"6.75:45":99.475,"6.75:60":99.35,"6.875:15":99.975,"6.875:30":99.85,"6.875:45":99.725,"6.875:60":99.6,"7:15":100.2,"7:30":100.075,"7:45":99.95,"7:60":99.825,"7.125:15":100.4,"7.125:30":100.275,"7.125:45":100.15,"7.125:60":100.025,"7.25:15":100.575,"7.25:30":100.45,"7.25:45":100.325,"7.25:60":100.2,"7.375:15":100.725,"7.375:30":100.6,"7.375:45":100.475,"7.375:60":100.35,"7.5:15":100.85,"7.5:30":100.725,"7.5:45":100.6,"7.5:60":100.475,"7.625:15":100.95,"7.625:30":100.825,"7.625:45":100.7,"7.625:60":100.575,"7.75:15":101.05,"7.75:30":100.925,"7.75:45":100.8,"7.75:60":100.675,"7.875:15":101.15,"7.875:30":101.025,"7.875:45":100.9,"7.875:60":100.775,"8:15":101.25,"8:30":101.125,"8:45":101.0,"8:60":100.875}};

export default function RateSheetsPage() {
  const router = useRouter();
  const queryClient = useQueryClient();
  const { canEdit, canPublish } = useMe();
  const { data, isLoading, error } = useQuery({
    queryKey: ["rateSheets"],
    queryFn: () => endpoints.rateSheets(),
  });
  const products = useQuery({ queryKey: ["products"], queryFn: endpoints.products });
  const rateIndex = useQuery({
    queryKey: ["rateIndex"],
    queryFn: endpoints.rateIndex,
  });

  const [open, setOpen] = useState(false);
  const [loadOpen, setLoadOpen] = useState(false);
  const [productCode, setProductCode] = useState("");
  const [formError, setFormError] = useState<string | null>(null);

  const existing = new Set(data?.rateSheets.map((s) => s.key) ?? []);
  const available = (products.data?.products ?? []).filter(
    (p) => !existing.has(p.code),
  );

  const create = useMutation({
    mutationFn: () =>
      endpoints.saveRateSheet(productCode, { spec: STARTER_SPEC }),
    onSuccess: async ({ status, data: saved }) => {
      if (status >= 400) {
        setFormError((saved as { error?: string }).error ?? `HTTP ${status}`);
        return;
      }
      await queryClient.invalidateQueries({ queryKey: ["rateSheets"] });
      setOpen(false);
      router.push(`/rate-sheets/${encodeURIComponent(productCode)}`);
    },
    onError: (e) => setFormError(`${e}`),
  });

  return (
    <>
      <Box sx={{ display: "flex", alignItems: "center", mb: 2 }}>
        <Typography variant="h4" component="h1" sx={{ flexGrow: 1 }}>
          Rate sheets
        </Typography>
        {canPublish && (
          <Button
            variant="outlined"
            size="small"
            onClick={() => setLoadOpen(true)}
            sx={{ mr: 1 }}
          >
            Load today&rsquo;s rates
          </Button>
        )}
        {canEdit && (
          <Button variant="contained" size="small" onClick={() => setOpen(true)}>
            New rate sheet
          </Button>
        )}
      </Box>
      <Typography variant="body2" color="text.secondary" sx={{ mb: 2 }}>
        Per-product rate × lock-term price grids — the base price the LLPA
        waterfall adjusts. One sheet per product.
      </Typography>
      {error && <Alert severity="error">{`${error}`}</Alert>}
      {rateIndex.data && (
        <LastImportPanel row={rateIndex.data.imports[0] ?? null} />
      )}
      <TableContainer component={Paper} variant="outlined">
        <Table size="small">
          <TableHead>
            <TableRow>
              <TableCell>Product</TableCell>
              <TableCell>State</TableCell>
              <TableCell>Updated</TableCell>
            </TableRow>
          </TableHead>
          <TableBody>
            {isLoading && (
              <TableRow>
                <TableCell colSpan={3}>Loading…</TableCell>
              </TableRow>
            )}
            {data?.rateSheets.map((s) => (
              <TableRow key={s.key} hover>
                <TableCell>
                  <Link
                    href={`/rate-sheets/${encodeURIComponent(s.key)}`}
                    style={{ color: "inherit", fontWeight: 600 }}
                  >
                    {s.key}
                  </Link>
                </TableCell>
                <TableCell>
                  <StatusChip status="draft" hasPublished={s.hasPublished} />
                </TableCell>
                <TableCell>
                  {s.updatedAt ? new Date(s.updatedAt).toLocaleString() : "—"}
                </TableCell>
              </TableRow>
            ))}
            {data && data.rateSheets.length === 0 && (
              <TableRow>
                <TableCell colSpan={3}>
                  No rate sheets yet — create one for a product.
                </TableCell>
              </TableRow>
            )}
          </TableBody>
        </Table>
      </TableContainer>

      <Dialog open={open} onClose={() => setOpen(false)} maxWidth="sm" fullWidth>
        <DialogTitle>New rate sheet</DialogTitle>
        <DialogContent
          sx={{ display: "flex", flexDirection: "column", gap: 2, pt: 1 }}
        >
          <TextField
            select
            label="Product"
            size="small"
            value={productCode}
            onChange={(e) => setProductCode(e.target.value)}
          >
            {available.map((p) => (
              <MenuItem key={p.code} value={p.code}>
                {p.code} — {p.name}
              </MenuItem>
            ))}
          </TextField>
          {available.length === 0 && (
            <Alert severity="info">
              Every product already has a rate sheet draft.
            </Alert>
          )}
          {formError && <Alert severity="error">{formError}</Alert>}
        </DialogContent>
        <DialogActions>
          <Button onClick={() => setOpen(false)}>Cancel</Button>
          <Button
            variant="contained"
            onClick={() => create.mutate()}
            disabled={productCode === "" || create.isPending}
          >
            Create draft
          </Button>
        </DialogActions>
      </Dialog>

      <LoadRatesDialog
        open={loadOpen}
        onClose={() => setLoadOpen(false)}
        onApplied={async () => {
          await queryClient.invalidateQueries({ queryKey: ["rateSheets"] });
          await queryClient.invalidateQueries({ queryKey: ["publications"] });
          await queryClient.invalidateQueries({ queryKey: ["rateIndex"] });
        }}
      />
    </>
  );
}

/// "Last import" provenance for the MND rate-index (MPE-149) — when the daily
/// scheduler/manual import last ran, who ran it, the publication it produced,
/// and the source content hash. Lets admins confirm the scheduler ran and
/// trace where a sheet's base rate came from.
function LastImportPanel({ row }: { row: RateIndexImportRow | null }) {
  const scheduled = row?.importedBy === "rate-index-scheduler";
  return (
    <Paper variant="outlined" sx={{ px: 1.5, py: 1, mb: 2 }}>
      <Box
        sx={{
          display: "flex",
          alignItems: "center",
          gap: 1.5,
          flexWrap: "wrap",
        }}
      >
        <Typography variant="subtitle2">Last import</Typography>
        {row === null ? (
          <Typography variant="body2" color="text.secondary">
            No rate-index imports yet — the daily scheduler has not run.
          </Typography>
        ) : (
          <>
            <Chip
              size="small"
              variant="outlined"
              color={scheduled ? "info" : "default"}
              label={scheduled ? "scheduled" : "manual"}
            />
            <Typography variant="body2">
              {new Date(row.fetchedAt).toLocaleString()}
            </Typography>
            <Typography variant="body2" color="text.secondary">
              by {row.importedBy}
            </Typography>
            {row.publicationId && (
              <Typography variant="body2" color="text.secondary">
                pub{" "}
                <Link
                  href="/publications"
                  style={{ color: "inherit", fontFamily: "monospace" }}
                >
                  {row.publicationId.slice(0, 8)}
                </Link>
              </Typography>
            )}
            <Tooltip title={row.contentHash}>
              <Typography
                variant="body2"
                color="text.secondary"
                sx={{ fontFamily: "monospace" }}
              >
                sha {row.contentHash.slice(0, 12)}…
              </Typography>
            </Tooltip>
            <Link
              href={row.sourceUrl}
              target="_blank"
              rel="noopener noreferrer"
              style={{ color: "inherit", fontSize: "0.875rem" }}
            >
              source
            </Link>
          </>
        )}
      </Box>
      {row && Object.keys(row.rates).length > 0 && (
        <Box sx={{ display: "flex", gap: 0.5, flexWrap: "wrap", mt: 0.75 }}>
          {Object.entries(row.rates).map(([label, r]) => (
            <Chip
              key={label}
              size="small"
              variant="outlined"
              label={`${label} ${r}%`}
            />
          ))}
        </Box>
      )}
    </Paper>
  );
}

/// Preview → apply the daily MND rate-index import. Admin-only (the parent
/// mounts this only behind `canPublish`). Apply writes full market-anchored
/// ladder drafts and stamps a rate-sheets-only publication.
function LoadRatesDialog({
  open,
  onClose,
  onApplied,
}: {
  open: boolean;
  onClose: () => void;
  onApplied: () => Promise<void>;
}) {
  const [applied, setApplied] = useState<RateIndexImport | null>(null);
  const preview = useQuery({
    queryKey: ["rateIndexPreview"],
    enabled: open && !applied,
    retry: false,
    queryFn: () =>
      endpoints.previewRateIndex().then(({ status, data }) => {
        if (status >= 400) {
          throw new Error(
            (data as { error?: string }).error ?? `HTTP ${status}`,
          );
        }
        return data;
      }),
  });
  const apply = useMutation({
    mutationFn: endpoints.importRateIndex,
    onSuccess: async ({ status, data }) => {
      if (status >= 400) return;
      setApplied(data);
      await onApplied();
    },
  });
  const applyError =
    apply.data && apply.data.status >= 400
      ? ((apply.data.data as { error?: string }).error ??
        `HTTP ${apply.data.status}`)
      : apply.isError
        ? `${apply.error}`
        : null;

  const close = () => {
    setApplied(null);
    onClose();
  };

  return (
    <Dialog open={open} onClose={close} maxWidth="md" fullWidth>
      <DialogTitle>Load today&rsquo;s rates — MND index</DialogTitle>
      <DialogContent>
        {preview.isLoading && <Typography>Fetching the index…</Typography>}
        {preview.error && (
          <Alert severity="error">{`${preview.error}`}</Alert>
        )}
        {applied && (
          <Alert severity="success" sx={{ mb: 2 }}>
            {applied.publication
              ? `Published “${applied.publication.label}” — ${applied.sheets.length} sheet(s) live.`
              : `Rates unchanged — ${applied.sheets.length} sheet(s) already matched the index.`}
          </Alert>
        )}
        {preview.data && !applied && (
          <>
            <Typography variant="body2" color="text.secondary" sx={{ mb: 1 }}>
              Fetched {new Date(preview.data.fetchedAt).toLocaleString()} ·
              sha256 {preview.data.contentHash.slice(0, 12)}…
            </Typography>
            <Table size="small" sx={{ mb: 2 }}>
              <TableHead>
                <TableRow>
                  <TableCell>Index product</TableCell>
                  <TableCell align="right">Rate</TableCell>
                </TableRow>
              </TableHead>
              <TableBody>
                {preview.data.indexRates.map((r) => (
                  <TableRow key={r.label}>
                    <TableCell>{r.label}</TableCell>
                    <TableCell align="right" sx={{ fontFamily: "monospace" }}>
                      {r.rate.toFixed(2)}%
                    </TableCell>
                  </TableRow>
                ))}
              </TableBody>
            </Table>
            <Typography variant="subtitle2" gutterBottom>
              Sheets this will write ({preview.data.sheets.length})
            </Typography>
            <Typography variant="body2" color="text.secondary" sx={{ mb: 1 }}>
              Each import writes a full rate × lock-term ladder. Margin is
              baked into generated cells, so the par-anchor price is 100 −
              margin at the baseline lock term before LLPAs.
            </Typography>
            <Table size="small" sx={{ mb: 2 }}>
              <TableHead>
                <TableRow>
                  <TableCell>Product</TableCell>
                  <TableCell align="right">Par</TableCell>
                  <TableCell>Ladder</TableCell>
                  <TableCell align="right">Margin</TableCell>
                  <TableCell align="right">Par cell</TableCell>
                  <TableCell>Source</TableCell>
                </TableRow>
              </TableHead>
              <TableBody>
                {preview.data.sheets.map((s) => (
                  <TableRow key={s.productCode}>
                    <TableCell>{s.productCode}</TableCell>
                    <TableCell align="right" sx={{ fontFamily: "monospace" }}>
                      {s.rate.toFixed(2)}%
                    </TableCell>
                    <TableCell sx={{ fontFamily: "monospace" }}>
                      {s.ladder
                        ? `${s.ladder.minRate.toFixed(3)}–${s.ladder.maxRate.toFixed(3)} × ${s.ladder.lockTerms.length} terms (${s.ladder.cellCount} cells)`
                        : "—"}
                    </TableCell>
                    <TableCell align="right" sx={{ fontFamily: "monospace" }}>
                      {s.margin.toFixed(3)}
                    </TableCell>
                    <TableCell align="right" sx={{ fontFamily: "monospace" }}>
                      {(100 - s.margin).toFixed(3)}
                    </TableCell>
                    <TableCell>
                      {s.source.startsWith("base:")
                        ? `${s.source.slice(5)} ${s.adjustment >= 0 ? "+" : ""}${s.adjustment}`
                        : s.source.slice(6)}
                    </TableCell>
                  </TableRow>
                ))}
              </TableBody>
            </Table>
            {preview.data.skipped.length > 0 && (
              <Typography variant="body2" color="text.secondary">
                Manual sheets untouched: {preview.data.skipped.join(", ")}
              </Typography>
            )}
            {preview.data.unmapped.length > 0 && (
              <Alert severity="warning" sx={{ mt: 1 }}>
                Index labels with no product: {preview.data.unmapped.join(", ")}
              </Alert>
            )}
          </>
        )}
        {applyError && (
          <Alert severity="error" sx={{ mt: 2 }}>
            {applyError}
          </Alert>
        )}
      </DialogContent>
      <DialogActions>
        <Button onClick={close}>{applied ? "Close" : "Cancel"}</Button>
        {!applied && (
          <Button
            variant="contained"
            disabled={!preview.data || apply.isPending}
            onClick={() => apply.mutate()}
          >
            Apply &amp; publish
          </Button>
        )}
      </DialogActions>
    </Dialog>
  );
}
