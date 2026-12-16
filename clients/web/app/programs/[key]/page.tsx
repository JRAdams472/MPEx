"use client";

import Typography from "@mui/material/Typography";
import Paper from "@mui/material/Paper";
import Alert from "@mui/material/Alert";
import Box from "@mui/material/Box";
import Button from "@mui/material/Button";
import TextField from "@mui/material/TextField";
import MenuItem from "@mui/material/MenuItem";
import Divider from "@mui/material/Divider";
import Chip from "@mui/material/Chip";
import IconButton from "@mui/material/IconButton";
import Table from "@mui/material/Table";
import TableBody from "@mui/material/TableBody";
import TableCell from "@mui/material/TableCell";
import TableContainer from "@mui/material/TableContainer";
import TableHead from "@mui/material/TableHead";
import TableRow from "@mui/material/TableRow";
import Checkbox from "@mui/material/Checkbox";
import FormControlLabel from "@mui/material/FormControlLabel";
import FormGroup from "@mui/material/FormGroup";
import FormLabel from "@mui/material/FormLabel";
import Accordion from "@mui/material/Accordion";
import AccordionSummary from "@mui/material/AccordionSummary";
import AccordionDetails from "@mui/material/AccordionDetails";
import ExpandMoreIcon from "@mui/icons-material/ExpandMore";
import AddIcon from "@mui/icons-material/Add";
import DeleteIcon from "@mui/icons-material/Delete";
import { useParams } from "next/navigation";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect, useRef, useState } from "react";

import { endpoints, type ProgramSpec } from "@/lib/api";
import {
  nextUid,
  programDraftToSpec,
  specToProgramDraft,
  type ProgramDraft,
  type ProgramRuleDraft,
} from "@/lib/specs";
import StatusChip from "@/components/StatusChip";
import { useMe } from "@/lib/me";

const LOAN_TYPES = ["conventional", "fha", "va", "usda", "jumbo"];
const AMORTIZATION = ["fixed", "arm"];
const AGENCIES = ["fnma", "fhlmc", "gnma-fha", "gnma-va", "gnma-usda", "non-agency"];
const ATTACHMENT_MODES = ["manual", "auto", "both"] as const;

function emptyDraft(code: string): ProgramDraft {
  return {
    code,
    name: "",
    kind: "program",
    loanTypes: [],
    amortization: [],
    agencies: [],
    investors: [],
    attachmentMode: "manual",
    autoWhen: "",
    variantAttachment: "optional",
    variantBehavior: "alwaysApplied",
    conflictsWith: "",
    suppressReasons: "",
    relax: [],
    additionalRules: [],
    suppressGroups: "",
    matrices: "",
  };
}

export default function ProgramDetailPage() {
  const { key: rawKey } = useParams<{ key: string }>();
  const key = decodeURIComponent(rawKey);
  const queryClient = useQueryClient();
  const { canEdit } = useMe();

  const { data, error, isLoading } = useQuery({
    queryKey: ["program", key],
    queryFn: () => endpoints.program(key),
  });

  const [form, setForm] = useState<ProgramDraft>(() => emptyDraft(key));
  const [dirty, setDirty] = useState(false);
  const loadedRef = useRef(false);

  useEffect(() => {
    if (data && !loadedRef.current) {
      loadedRef.current = true;
      const row = data.draft ?? data.published;
      setForm(
        row?.spec
          ? specToProgramDraft(row.spec as ProgramSpec)
          : emptyDraft(key),
      );
    }
  }, [data, key]);

  const update = (patch: Partial<ProgramDraft>) => {
    setForm((f) => ({ ...f, ...patch }));
    setDirty(true);
  };

  const save = useMutation({
    mutationFn: async () => {
      const { spec, errors } = programDraftToSpec(form);
      if (!spec) throw new Error(errors.join("\n"));
      const res = await endpoints.saveProgram(key, { spec });
      if (res.status >= 400) {
        throw new Error((res.data as { error?: string }).error ?? `HTTP ${res.status}`);
      }
      return res.data;
    },
    onSuccess: async () => {
      setDirty(false);
      await queryClient.invalidateQueries({ queryKey: ["program", key] });
      await queryClient.invalidateQueries({ queryKey: ["programs"] });
    },
  });

  const remove = useMutation({
    mutationFn: () => endpoints.deleteProgram(key),
    onSuccess: () => queryClient.invalidateQueries(),
  });

  const toggleInList = (field: "loanTypes" | "amortization" | "agencies", value: string) => {
    const current = form[field];
    update({
      [field]: current.includes(value)
        ? current.filter((v) => v !== value)
        : [...current, value],
    } as Partial<ProgramDraft>);
  };

  const setRules = (
    field: "relax" | "additionalRules",
    rows: ProgramRuleDraft[],
  ) => {
    update({ [field]: rows } as Partial<ProgramDraft>);
  };

  const converted = programDraftToSpec(form);
  const clientErrors = dirty ? converted.errors : [];

  if (isLoading) return <Typography>Loading…</Typography>;
  if (error) return <Alert severity="error">{`${error}`}</Alert>;
  if (!data) return null;

  return (
    <>
      <Box sx={{ display: "flex", alignItems: "center", gap: 2, mb: 2 }}>
        <Typography variant="h5" component="h1" sx={{ flexGrow: 1 }}>
          {key}
        </Typography>
        <StatusChip
          status={data.draft ? "draft" : "published"}
          hasPublished={Boolean(data.published)}
        />
        {canEdit && (
          <>
            <Button
              variant="contained"
              size="small"
              disabled={!dirty || save.isPending}
              onClick={() => save.mutate()}
            >
              Save draft
            </Button>
            <Button
              size="small"
              color="error"
              disabled={!data.draft || remove.isPending}
              onClick={() => remove.mutate()}
            >
              Delete draft
            </Button>
          </>
        )}
      </Box>
      {save.isError && (
        <Alert severity="error" sx={{ mb: 2, whiteSpace: "pre-line" }}>
          {save.error.message}
        </Alert>
      )}
      {clientErrors.map((e) => (
        <Alert key={e} severity="warning" sx={{ mb: 1 }}>
          {e}
        </Alert>
      ))}

      <Paper variant="outlined" sx={{ p: 2, mb: 2 }}>
        <Typography variant="h6" gutterBottom>
          Identity and scope
        </Typography>
        <Box sx={{ display: "flex", gap: 2, flexWrap: "wrap", mb: 2 }}>
          <TextField
            label="Program code"
            size="small"
            value={form.code}
            slotProps={{ input: { readOnly: true, sx: { fontFamily: "monospace" } } }}
            helperText="Matches the artifact key"
            sx={{ width: 190 }}
          />
          <TextField
            label="Program name"
            size="small"
            value={form.name}
            onChange={(e) => update({ name: e.target.value })}
            sx={{ width: 320 }}
          />
          <TextField
            select
            label="Kind"
            size="small"
            value={form.kind}
            onChange={(e) => {
              const kind = e.target.value as ProgramDraft["kind"];
              update({
                kind,
                ...(kind === "investor"
                  ? {
                      attachmentMode: "auto",
                      variantAttachment: "mandatory",
                      variantBehavior: "alwaysApplied",
                      conflictsWith: "",
                    }
                  : {}),
              });
            }}
            sx={{ width: 140 }}
          >
            <MenuItem value="program">program</MenuItem>
            <MenuItem value="feature">feature</MenuItem>
            <MenuItem value="investor">investor</MenuItem>
          </TextField>
        </Box>
        <Box sx={{ display: "flex", gap: 4, flexWrap: "wrap" }}>
          <Box>
            <FormLabel component="legend">Loan types</FormLabel>
            <FormGroup row>
              {LOAN_TYPES.map((t) => (
                <FormControlLabel
                  key={t}
                  control={
                    <Checkbox
                      size="small"
                      checked={form.loanTypes.includes(t)}
                      onChange={() => toggleInList("loanTypes", t)}
                    />
                  }
                  label={t}
                />
              ))}
            </FormGroup>
          </Box>
          <Box>
            <FormLabel component="legend">Amortization</FormLabel>
            <FormGroup row>
              {AMORTIZATION.map((t) => (
                <FormControlLabel
                  key={t}
                  control={
                    <Checkbox
                      size="small"
                      checked={form.amortization.includes(t)}
                      onChange={() => toggleInList("amortization", t)}
                    />
                  }
                  label={t}
                />
              ))}
            </FormGroup>
          </Box>
          <Box>
            <FormLabel component="legend">Agencies</FormLabel>
            <FormGroup row>
              {AGENCIES.map((t) => (
                <FormControlLabel
                  key={t}
                  control={
                    <Checkbox
                      size="small"
                      checked={form.agencies.includes(t)}
                      onChange={() => toggleInList("agencies", t)}
                    />
                  }
                  label={t}
                />
              ))}
            </FormGroup>
          </Box>
          <TextField
            label="Investor codes"
            size="small"
            value={form.investors.join(", ")}
            onChange={(e) =>
              update({
                investors: e.target.value
                  .split(",")
                  .map((value) => value.trim())
                  .filter(Boolean),
              })
            }
            helperText="Comma-separated open execution-owner vocabulary"
            sx={{ minWidth: 260 }}
          />
        </Box>
        <Typography variant="caption" color="text.secondary">
          No selections means a program/feature is unrestricted. Investor overlays require at least one investor code and are never manual shopping variants.
        </Typography>
      </Paper>

      <Paper variant="outlined" sx={{ p: 2, mb: 2 }}>
        <Typography variant="h6" gutterBottom>
          Attachment
        </Typography>
        <Box sx={{ display: "flex", gap: 2, flexWrap: "wrap", alignItems: "flex-start" }}>
          <TextField
            select
            label="Mode"
            size="small"
            value={form.attachmentMode}
            onChange={(e) =>
              update({
                attachmentMode: e.target.value as ProgramDraft["attachmentMode"],
              })
            }
            disabled={form.kind === "investor"}
            helperText={
              form.kind === "investor"
                ? "investor overlays always resolve automatically"
                : "manual = requested, auto = expression only, both = either"
            }
            sx={{ width: 260 }}
          >
            {ATTACHMENT_MODES.map((m) => (
              <MenuItem key={m} value={m}>
                {m}
              </MenuItem>
            ))}
          </TextField>
          <TextField
            label="autoWhen expression"
            size="small"
            value={form.autoWhen}
            onChange={(e) => update({ autoWhen: e.target.value })}
            disabled={form.attachmentMode === "manual"}
            placeholder="borrower.amiRatio <= 80 and loan.purpose == 'purchase'"
            multiline
            minRows={2}
            slotProps={{ input: { sx: { fontFamily: "monospace", fontSize: 13 } } }}
            sx={{ flex: "1 1 520px" }}
          />
        </Box>
        <Divider sx={{ my: 2 }} />
        <Typography variant="subtitle2" gutterBottom>
          Product-search variant behavior
        </Typography>
        <Box sx={{ display: "flex", gap: 2, flexWrap: "wrap", alignItems: "flex-start" }}>
          <TextField
            select
            label="Variant attachment"
            size="small"
            value={form.variantAttachment}
            onChange={(e) =>
              update({ variantAttachment: e.target.value as ProgramDraft["variantAttachment"] })
            }
            disabled={form.kind === "investor"}
            helperText={
              form.kind === "investor"
                ? "investor overlays are mandatory execution layers"
                : "mandatory features must use auto mode"
            }
            sx={{ width: 220 }}
          >
            <MenuItem value="optional">optional</MenuItem>
            <MenuItem value="mandatory">mandatory</MenuItem>
          </TextField>
          <TextField
            select
            label="Expansion behavior"
            size="small"
            value={form.variantBehavior}
            onChange={(e) =>
              update({ variantBehavior: e.target.value as ProgramDraft["variantBehavior"] })
            }
            disabled={form.kind === "investor"}
            helperText={
              form.kind === "investor"
                ? "investor overlays never create shopping variants"
                : "producesVariants creates explicit baseline-plus-program rows"
            }
            sx={{ width: 260 }}
          >
            <MenuItem value="alwaysApplied">alwaysApplied</MenuItem>
            <MenuItem value="producesVariants">producesVariants</MenuItem>
          </TextField>
          <TextField
            label="Conflicts with"
            size="small"
            value={form.conflictsWith}
            onChange={(e) => update({ conflictsWith: e.target.value })}
            disabled={form.kind === "investor"}
            placeholder="homeStyleRenovation, temporaryBuydown"
            helperText={
              form.kind === "investor"
                ? "Investor conflicts must be explicit in autoWhen or scope"
                : "Comma-separated program keys that cannot combine"
            }
            sx={{ flex: "1 1 420px" }}
          />
        </Box>
      </Paper>

      <Paper variant="outlined" sx={{ p: 2, mb: 2 }}>
        <Typography variant="h6" gutterBottom>
          Eligibility deltas
        </Typography>
        <TextField
          label="Suppress reason ids"
          size="small"
          value={form.suppressReasons}
          onChange={(e) => update({ suppressReasons: e.target.value })}
          placeholder="ltv.max, fico.min"
          helperText="Comma-separated incoming reason ids waived while attached, subject to layer order"
          fullWidth
          sx={{ mb: 2 }}
        />
        <RuleTable
          title="Relaxations"
          caption="Suppress the base rule, then re-check it at the program's relaxed threshold."
          rows={form.relax}
          setRows={(rows) => setRules("relax", rows)}
        />
        <Box sx={{ mt: 3 }}>
          <RuleTable
            title="Additional rules"
            caption="Overlay-specific fail conditions emitted with layer-aware overlay provenance."
            rows={form.additionalRules}
            setRows={(rows) => setRules("additionalRules", rows)}
          />
        </Box>
      </Paper>

      <Paper variant="outlined" sx={{ p: 2, mb: 2 }}>
        <Typography variant="h6" gutterBottom>
          Pricing declarations
        </Typography>
        <Box sx={{ display: "grid", gridTemplateColumns: "1fr 1fr", gap: 2 }}>
          <TextField
            label="Suppress exclusion groups"
            size="small"
            value={form.suppressGroups}
            onChange={(e) => update({ suppressGroups: e.target.value })}
            placeholder="ficoLtv"
            helperText="Comma-separated camelCase groups waived while attached"
          />
          <TextField
            label="Overlay-scoped matrices"
            size="small"
            value={form.matrices}
            onChange={(e) => update({ matrices: e.target.value })}
            placeholder="llpa.homeReady.cap"
            helperText="Comma-separated matrix keys active only while attached"
          />
        </Box>
      </Paper>

      <Accordion disableGutters elevation={0} sx={{ border: 1, borderColor: "divider", mb: 2 }}>
        <AccordionSummary expandIcon={<ExpandMoreIcon />}>
          <Typography variant="subtitle2">Effective spec preview</Typography>
        </AccordionSummary>
        <AccordionDetails>
          <Box
            component="pre"
            sx={{ m: 0, fontFamily: "monospace", fontSize: 12, overflow: "auto" }}
          >
            {JSON.stringify(converted.spec ?? {}, null, 2)}
          </Box>
        </AccordionDetails>
      </Accordion>

      {data.history.length > 0 && (
        <>
          <Divider sx={{ my: 3 }} />
          <Typography variant="h6" gutterBottom>
            History
          </Typography>
          {data.history.map((h) => (
            <Typography key={`${h.publicationId}:${h.env}`} variant="body2" color="text.secondary">
              <Chip label={h.env} size="small" variant="outlined" sx={{ mr: 1 }} />
              {h.publicationLabel ?? h.publicationId} —{" "}
              {new Date(h.publishedAt).toLocaleString()}
            </Typography>
          ))}
        </>
      )}
      {data.history.length === 0 && (
        <Chip label="never published" size="small" variant="outlined" sx={{ mt: 2 }} />
      )}
    </>
  );
}

function RuleTable({
  title,
  caption,
  rows,
  setRows,
}: Readonly<{
  title: string;
  caption: string;
  rows: ProgramRuleDraft[];
  setRows: (rows: ProgramRuleDraft[]) => void;
}>) {
  const patch = (i: number, value: Partial<ProgramRuleDraft>) =>
    setRows(rows.map((r, j) => (j === i ? { ...r, ...value } : r)));
  const add = () =>
    setRows([...rows, { uid: nextUid(), reasonId: "", when: "", message: "" }]);
  const remove = (i: number) => setRows(rows.filter((_, j) => j !== i));

  return (
    <>
      <Box sx={{ display: "flex", alignItems: "baseline", gap: 2, mb: 1 }}>
        <Typography variant="subtitle1">{title}</Typography>
        <Typography variant="caption" color="text.secondary">
          {caption}
        </Typography>
      </Box>
      <TableContainer component={Paper} variant="outlined">
        <Table size="small">
          <TableHead>
            <TableRow>
              <TableCell sx={{ width: 170 }}>Reason id</TableCell>
              <TableCell>Fail when (ZEN)</TableCell>
              <TableCell sx={{ width: "32%" }}>Message</TableCell>
              <TableCell sx={{ width: 48 }} />
            </TableRow>
          </TableHead>
          <TableBody>
            {rows.map((r, i) => (
              <TableRow key={r.uid} hover>
                <TableCell>
                  <TextField
                    size="small"
                    value={r.reasonId}
                    onChange={(e) => patch(i, { reasonId: e.target.value })}
                    placeholder="ltv.max"
                    slotProps={{ input: { sx: { fontFamily: "monospace", fontSize: 13 } } }}
                    fullWidth
                  />
                </TableCell>
                <TableCell>
                  <TextField
                    size="small"
                    value={r.when}
                    onChange={(e) => patch(i, { when: e.target.value })}
                    placeholder="loan.ltv > 97"
                    slotProps={{ input: { sx: { fontFamily: "monospace", fontSize: 13 } } }}
                    fullWidth
                  />
                </TableCell>
                <TableCell>
                  <TextField
                    size="small"
                    value={r.message}
                    onChange={(e) => patch(i, { message: e.target.value })}
                    placeholder="ltv exceeds 97% (program cap)"
                    fullWidth
                  />
                </TableCell>
                <TableCell>
                  <IconButton size="small" color="error" onClick={() => remove(i)}>
                    <DeleteIcon fontSize="small" />
                  </IconButton>
                </TableCell>
              </TableRow>
            ))}
            {rows.length === 0 && (
              <TableRow>
                <TableCell colSpan={4}>No rules.</TableCell>
              </TableRow>
            )}
          </TableBody>
        </Table>
      </TableContainer>
      <Box sx={{ mt: 1 }}>
        <Button size="small" startIcon={<AddIcon />} onClick={add}>
          Add rule
        </Button>
      </Box>
    </>
  );
}
