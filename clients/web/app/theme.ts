"use client";

import { createTheme } from "@mui/material/styles";

// GitHub-dark-inspired house style: near-black surfaces, laser-blue accent,
// compact operational type, and restrained depth.
const theme = createTheme({
  palette: {
    mode: "dark",
    primary: { main: "#2f9cff" },
    secondary: { main: "#79c0ff" },
    success: { main: "#3fb950" },
    warning: { main: "#d29922" },
    error: { main: "#f85149" },
    background: { default: "#0d1117", paper: "#161b22" },
    text: { primary: "#e6edf3", secondary: "#9198a1" },
    divider: "#30363d",
  },
  shape: { borderRadius: 6 },
  typography: {
    fontSize: 13,
    h4: { fontSize: "1.55rem", lineHeight: 1.25 },
    h5: { fontSize: "1.25rem", lineHeight: 1.3 },
    h6: { fontSize: "1rem", lineHeight: 1.35 },
    subtitle1: { fontSize: "0.925rem", lineHeight: 1.4 },
    subtitle2: { fontSize: "0.825rem", lineHeight: 1.4 },
    body1: { fontSize: "0.875rem", lineHeight: 1.55 },
    body2: { fontSize: "0.8125rem", lineHeight: 1.5 },
    button: { textTransform: "none", fontWeight: 650 },
  },
  components: {
    MuiCssBaseline: {
      styleOverrides: {
        body: { backgroundColor: "#0d1117" },
        "::selection": {
          backgroundColor: "rgba(47, 156, 255, 0.28)",
          color: "#e6edf3",
        },
      },
    },
    MuiButton: {
      styleOverrides: {
        root: {
          textTransform: "none",
          fontWeight: 650,
        },
      },
    },
    MuiTableCell: {
      styleOverrides: {
        head: {
          color: "#9198a1",
          fontWeight: 650,
        },
        body: {
          fontVariantNumeric: "tabular-nums",
        },
      },
    },
    MuiTableBody: {
      styleOverrides: {
        root: {
          // Alternating row striping: subtle scan aid on the dark surfaces,
          // kept faint so status/match coloring layered on cells still reads.
          "& .MuiTableRow-root:nth-of-type(even)": {
            backgroundColor: "rgba(230, 237, 243, 0.03)",
          },
          // Hover must win over the stripe or striped rows lose the affordance.
          "& .MuiTableRow-hover:hover": {
            backgroundColor: "rgba(230, 237, 243, 0.08)",
          },
        },
      },
    },
  },
});

export default theme;
