import Box from "@mui/material/Box";
import Chip from "@mui/material/Chip";
import Paper from "@mui/material/Paper";
import Typography from "@mui/material/Typography";

import type { RateSheetGeneratedMeta } from "@/lib/api";

/// Generation-time provenance for an index-built ladder. The values are
/// stored with the sheet because current product/settings configuration may
/// have moved on since the import that generated this grid.
export default function GeneratedMetaPanel({
  meta,
}: {
  meta: RateSheetGeneratedMeta | null | undefined;
}) {
  if (!meta) {
    return (
      <Paper variant="outlined" sx={{ px: 1.5, py: 1, mb: 2 }}>
        <Typography variant="body2" color="text.secondary">
          Manual sheet — no generated par/margin provenance. Index-generated
          sheets record their par anchor, margin, and rate source here.
        </Typography>
      </Paper>
    );
  }

  const source = meta.source.startsWith("base:")
    ? `${meta.source.slice(5)} ${meta.adjustment >= 0 ? "+" : ""}${meta.adjustment}`
    : meta.source.startsWith("index:")
      ? `index — ${meta.source.slice(6)}`
      : meta.source;
  const parCell = 100 - meta.margin;

  return (
    <Paper variant="outlined" sx={{ px: 1.5, py: 1, mb: 2 }}>
      <Box sx={{ display: "flex", alignItems: "center", gap: 1.25, flexWrap: "wrap" }}>
        <Typography variant="subtitle2">Generated ladder</Typography>
        <Chip
          size="small"
          variant="outlined"
          label={`par ${meta.parRate.toFixed(3)}%`}
        />
        <Chip
          size="small"
          variant="outlined"
          label={`margin ${meta.margin.toFixed(3)} pts`}
        />
        <Chip
          size="small"
          color="info"
          variant="outlined"
          label={`par cell ${parCell.toFixed(3)} @ ${meta.baselineLockTermDays}d`}
        />
        <Typography variant="body2" color="text.secondary">
          {source}
        </Typography>
      </Box>
      <Typography variant="caption" color="text.secondary" sx={{ display: "block", mt: 0.75 }}>
        Provenance from the import that generated this sheet. The exact par
        anchor can fall between eighth-grid rows; its unshifted curve value is
        100.000, so the margined par cell is {parCell.toFixed(3)} by design.
      </Typography>
    </Paper>
  );
}
