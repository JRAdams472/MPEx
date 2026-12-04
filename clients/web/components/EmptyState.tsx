"use client";

import { createElement, type ReactNode } from "react";
import Box from "@mui/material/Box";
import Paper from "@mui/material/Paper";
import Typography from "@mui/material/Typography";
import type { SvgIconComponent } from "@mui/icons-material";

interface EmptyStateProps {
  icon?: SvgIconComponent;
  title: string;
  description?: string;
  action?: ReactNode;
  compact?: boolean;
}

export default function EmptyState({
  icon: Icon,
  title,
  description,
  action,
  compact = false,
}: EmptyStateProps) {
  const content = (
    <>
      {Icon &&
        createElement(Icon, {
          sx: {
            fontSize: 38,
            color: "primary.main",
            opacity: 0.42,
            mb: 1,
          },
        })}
      <Typography variant="subtitle1" sx={{ fontWeight: 650 }}>
        {title}
      </Typography>
      {description && (
        <Typography
          variant="body2"
          color="text.secondary"
          sx={{
            mt: 0.5,
            mb: action ? 2 : 0,
            mx: "auto",
            maxWidth: 460,
            lineHeight: 1.55,
          }}
        >
          {description}
        </Typography>
      )}
      {action}
    </>
  );

  if (compact) {
    return <Box sx={{ py: 3, textAlign: "center" }}>{content}</Box>;
  }

  return (
    <Paper
      variant="outlined"
      sx={{
        p: 4,
        textAlign: "center",
        bgcolor: "background.paper",
      }}
    >
      {content}
    </Paper>
  );
}
