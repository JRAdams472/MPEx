"use client";

import Alert from "@mui/material/Alert";
import Box from "@mui/material/Box";
import Button from "@mui/material/Button";
import Paper from "@mui/material/Paper";
import TextField from "@mui/material/TextField";
import Typography from "@mui/material/Typography";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";

import { endpoints, mutationError } from "@/lib/api";
import { parseMarginInput } from "@/lib/margin";
import { useMe } from "@/lib/me";

export default function SettingsPage() {
  const { isAdmin } = useMe();
  const settings = useQuery({
    queryKey: ["pricingSettings"],
    queryFn: endpoints.pricingSettings,
    enabled: isAdmin,
  });

  if (!isAdmin) {
    return <Alert severity="warning">Pricing settings require the admin role.</Alert>;
  }

  return (
    <Box sx={{ maxWidth: 760 }}>
      <Typography variant="h4" component="h1" gutterBottom>
        Settings
      </Typography>
      <Typography variant="body2" color="text.secondary" sx={{ mb: 3 }}>
        Account-wide pricing configuration for generated market-anchored rate
        sheet ladders.
      </Typography>

      <Paper variant="outlined" sx={{ p: 2 }}>
        <Typography variant="h6" gutterBottom>
          Lender margin
        </Typography>
        <Typography variant="body2" color="text.secondary" sx={{ mb: 2, maxWidth: "68ch" }}>
          The uniform points spread between market-anchored par pricing and
          offered pricing. The importer subtracts this margin from every
          generated cell; a product-level override wins over this global
          default. At the zero-spread lock term, the par anchor therefore
          prices at <strong>100 − margin</strong> before LLPAs.
        </Typography>

        {settings.isLoading && <Typography>Loading settings…</Typography>}
        {settings.error && <Alert severity="error">{`${settings.error}`}</Alert>}
        {settings.data && <MarginSettingsForm initialMargin={settings.data.lenderMargin} />}
      </Paper>
    </Box>
  );
}

function MarginSettingsForm({ initialMargin }: { initialMargin: number }) {
  const queryClient = useQueryClient();
  const [margin, setMargin] = useState(initialMargin.toFixed(3));
  const [dirty, setDirty] = useState(false);
  const [savedMargin, setSavedMargin] = useState<number | null>(null);

  const save = useMutation({
    mutationFn: () => {
      const parsed = parseMarginInput(margin);
      if (!parsed.ok || parsed.margin === null) throw new Error("invalid margin");
      return endpoints.savePricingSettings(parsed.margin);
    },
    onSuccess: async ({ status, data }) => {
      if (status >= 400) return;
      setDirty(false);
      setSavedMargin(data.lenderMargin);
      await queryClient.invalidateQueries({ queryKey: ["pricingSettings"] });
    },
  });

  const parsed = parseMarginInput(margin);
  const validationError = parsed.ok
    ? null
    : "Enter a finite margin within ±5 points.";
  const saveError = mutationError(save);

  return (
    <>
      <Box sx={{ display: "flex", gap: 2, alignItems: "flex-start", flexWrap: "wrap" }}>
        <TextField
          label="Global margin"
          size="small"
          value={margin}
          error={validationError !== null}
          helperText={validationError ?? "Points subtracted from every generated cell"}
          onChange={(e) => {
            setMargin(e.target.value);
            setDirty(true);
            setSavedMargin(null);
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
        <Button
          variant="contained"
          size="small"
          disabled={!dirty || !parsed.ok || save.isPending}
          onClick={() => save.mutate()}
          sx={{ mt: 0.25 }}
        >
          Save settings
        </Button>
      </Box>
      <Alert severity="info" sx={{ mt: 2, maxWidth: "68ch" }}>
        Existing sheets are immutable point-in-time artifacts and do not
        reprice retroactively. This setting applies the next time the
        rate-index importer generates ladders.
      </Alert>
      {saveError && (
        <Alert severity="error" sx={{ mt: 2 }}>
          {saveError}
        </Alert>
      )}
      {savedMargin !== null && !saveError && (
        <Alert severity="success" sx={{ mt: 2 }}>
          Global margin saved at {savedMargin.toFixed(3)} points.
        </Alert>
      )}
    </>
  );
}
