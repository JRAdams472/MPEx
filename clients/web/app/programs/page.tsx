"use client";

import Typography from "@mui/material/Typography";
import Paper from "@mui/material/Paper";
import Table from "@mui/material/Table";
import TableBody from "@mui/material/TableBody";
import TableCell from "@mui/material/TableCell";
import TableContainer from "@mui/material/TableContainer";
import TableHead from "@mui/material/TableHead";
import TableRow from "@mui/material/TableRow";
import Chip from "@mui/material/Chip";
import Alert from "@mui/material/Alert";
import Button from "@mui/material/Button";
import Dialog from "@mui/material/Dialog";
import DialogTitle from "@mui/material/DialogTitle";
import DialogContent from "@mui/material/DialogContent";
import DialogActions from "@mui/material/DialogActions";
import TextField from "@mui/material/TextField";
import Link from "next/link";
import { useRouter } from "next/navigation";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";

import { endpoints } from "@/lib/api";
import { starterProgramSpec } from "@/lib/specs";
import StatusChip from "@/components/StatusChip";
import PageHeader from "@/components/PageHeader";
import { TableEmptyRow, TableLoadingRows } from "@/components/TableState";
import { useMe } from "@/lib/me";

export default function ProgramsPage() {
  const router = useRouter();
  const queryClient = useQueryClient();
  const { canEdit } = useMe();
  const { data, isLoading, error } = useQuery({
    queryKey: ["programs"],
    queryFn: () => endpoints.programs(),
  });

  const [open, setOpen] = useState(false);
  const [key, setKey] = useState("");
  const [formError, setFormError] = useState<string | null>(null);

  const create = useMutation({
    mutationFn: () =>
      endpoints.saveProgram(key.trim(), { spec: starterProgramSpec(key.trim()) }),
    onSuccess: async ({ status, data: saved }) => {
      if (status >= 400) {
        setFormError((saved as { error?: string }).error ?? `HTTP ${status}`);
        return;
      }
      await queryClient.invalidateQueries({ queryKey: ["programs"] });
      setOpen(false);
      router.push(`/programs/${encodeURIComponent(key.trim())}`);
    },
    onError: (e) => setFormError(`${e}`),
  });

  const validKey = /^[A-Za-z0-9][A-Za-z0-9._-]{0,127}$/.test(key.trim());

  return (
    <>
      <PageHeader
        title="Programs"
        description="Manage loan programs, feature overlays, and investor execution overlays that can relax or tighten eligibility, waive pricing groups, or activate overlay-specific adjustments."
        actions={
          canEdit ? (
            <Button variant="contained" size="small" onClick={() => setOpen(true)}>
              New program
            </Button>
          ) : undefined
        }
      />
      {error && <Alert severity="error">{`${error}`}</Alert>}
      <TableContainer component={Paper} variant="outlined">
        <Table size="small">
          <TableHead>
            <TableRow>
              <TableCell>Program</TableCell>
              <TableCell>Kind</TableCell>
              <TableCell>Attachment</TableCell>
              <TableCell>State</TableCell>
              <TableCell>Updated</TableCell>
            </TableRow>
          </TableHead>
          <TableBody>
            {isLoading && <TableLoadingRows columns={5} />}
            {data?.programs.map((p) => (
              <TableRow key={p.key} hover>
                <TableCell>
                  <Link
                    href={`/programs/${encodeURIComponent(p.key)}`}
                    style={{ color: "inherit", fontWeight: 600 }}
                  >
                    {p.key}
                  </Link>
                  {p.name && p.name !== p.key && (
                    <Typography variant="caption" color="text.secondary" sx={{ display: "block" }}>
                      {p.name}
                    </Typography>
                  )}
                </TableCell>
                <TableCell>
                  <Chip label={p.kind ?? "program"} size="small" variant="outlined" />
                </TableCell>
                <TableCell>{p.attachmentMode ?? "—"}</TableCell>
                <TableCell>
                  <StatusChip status={p.status} hasPublished={p.hasPublished} />
                </TableCell>
                <TableCell>
                  {p.updatedAt
                    ? new Date(p.updatedAt).toLocaleString()
                    : p.publishedAt
                      ? new Date(p.publishedAt).toLocaleString()
                      : "—"}
                </TableCell>
              </TableRow>
            ))}
            {data && data.programs.length === 0 && (
              <TableEmptyRow
                columns={5}
                title="No programs yet"
                description="Create a program when a loan offering needs its own eligibility or pricing treatment."
              />
            )}
          </TableBody>
        </Table>
      </TableContainer>

      <Dialog open={open} onClose={() => setOpen(false)} maxWidth="xs" fullWidth>
        <DialogTitle>New program or overlay</DialogTitle>
        <DialogContent sx={{ display: "flex", flexDirection: "column", gap: 2, pt: 1 }}>
          <Typography variant="body2" color="text.secondary">
            The artifact key is also the overlay code used in waterfall provenance. Shopper programs
            may be requested in scenario.programs; investor overlays resolve automatically from product
            execution metadata.
          </Typography>
          <TextField
            label="Program key"
            size="small"
            value={key}
            onChange={(e) => {
              setKey(e.target.value);
              setFormError(null);
            }}
            placeholder="e.g. homePossible"
            autoFocus
            fullWidth
            error={key.trim() !== "" && !validKey}
            helperText={
              key.trim() !== "" && !validKey
                ? "Letters, digits, dot, underscore, hyphen; must start alphanumeric"
                : " "
            }
          />
          {formError && <Alert severity="error">{formError}</Alert>}
        </DialogContent>
        <DialogActions>
          <Button onClick={() => setOpen(false)}>Cancel</Button>
          <Button
            variant="contained"
            disabled={!validKey || create.isPending}
            onClick={() => create.mutate()}
          >
            Create program
          </Button>
        </DialogActions>
      </Dialog>
    </>
  );
}
