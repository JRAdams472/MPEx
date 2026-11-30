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
import Box from "@mui/material/Box";
import Link from "next/link";
import { useRouter } from "next/navigation";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";

import { endpoints } from "@/lib/api";
import { starterProgramSpec } from "@/lib/specs";
import StatusChip from "@/components/StatusChip";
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
      <Box sx={{ display: "flex", alignItems: "center", mb: 2 }}>
        <Typography variant="h4" component="h1" sx={{ flexGrow: 1 }}>
          Programs
        </Typography>
        {canEdit && (
          <Button variant="contained" size="small" onClick={() => setOpen(true)}>
            New program
          </Button>
        )}
      </Box>
      <Typography variant="body2" color="text.secondary" sx={{ mb: 2 }}>
        Program and feature overlays attach manually or automatically, relax
        eligibility, waive pricing groups, and activate overlay-scoped matrices.
      </Typography>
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
            {isLoading && (
              <TableRow>
                <TableCell colSpan={5}>Loading…</TableCell>
              </TableRow>
            )}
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
              <TableRow>
                <TableCell colSpan={5}>
                  No programs yet — create one to author an overlay.
                </TableCell>
              </TableRow>
            )}
          </TableBody>
        </Table>
      </TableContainer>

      <Dialog open={open} onClose={() => setOpen(false)} maxWidth="xs" fullWidth>
        <DialogTitle>New program</DialogTitle>
        <DialogContent sx={{ display: "flex", flexDirection: "column", gap: 2, pt: 1 }}>
          <Typography variant="body2" color="text.secondary">
            The artifact key is also the program code used in scenario.programs
            and waterfall provenance.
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
