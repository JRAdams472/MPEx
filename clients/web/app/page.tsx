"use client";

import Alert from "@mui/material/Alert";
import Box from "@mui/material/Box";
import Chip from "@mui/material/Chip";
import Paper from "@mui/material/Paper";
import Skeleton from "@mui/material/Skeleton";
import Typography from "@mui/material/Typography";
import ChevronRightIcon from "@mui/icons-material/ChevronRight";
import Link from "next/link";
import { useQueries } from "@tanstack/react-query";

import PageHeader from "@/components/PageHeader";
import { endpoints } from "@/lib/api";

type DashboardItem = {
  href: string;
  title: string;
  desc: string;
  count?: number;
};

type DashboardSection = {
  title: string;
  description: string;
  items: DashboardItem[];
};

function countText(count: number | undefined) {
  return count === undefined ? "—" : String(count);
}

function StatusCell({
  label,
  value,
  detail,
  loading,
}: {
  label: string;
  value: string;
  detail: string;
  loading?: boolean;
}) {
  return (
    <Box sx={{ minWidth: 0 }}>
      <Typography variant="body2" color="text.secondary">
        {label}
      </Typography>
      {loading ? (
        <Skeleton variant="text" width={96} height={30} />
      ) : (
        <Typography variant="subtitle1" sx={{ fontWeight: 700, mt: 0.25 }}>
          {value}
        </Typography>
      )}
      <Typography variant="caption" color="text.secondary" sx={{ display: "block", mt: 0.25 }}>
        {detail}
      </Typography>
    </Box>
  );
}

function WorkflowSection({ section }: { section: DashboardSection }) {
  return (
    <Paper
      variant="outlined"
      sx={{
        bgcolor: "background.paper",
        overflow: "hidden",
      }}
    >
      <Box sx={{ px: 2, pt: 2, pb: 1.25 }}>
        <Typography variant="h6" sx={{ fontWeight: 700 }}>
          {section.title}
        </Typography>
        <Typography variant="body2" color="text.secondary" sx={{ mt: 0.5 }}>
          {section.description}
        </Typography>
      </Box>
      <Box component="nav" aria-label={section.title}>
        {section.items.map((item) => (
          <Box
            key={item.href}
            component={Link}
            href={item.href}
            sx={{
              display: "flex",
              alignItems: "center",
              gap: 1.5,
              px: 2,
              py: 1.25,
              color: "inherit",
              textDecoration: "none",
              borderTop: 1,
              borderColor: "divider",
              "&:hover": {
                bgcolor: "action.hover",
              },
              "&:focus-visible": {
                outline: "2px solid",
                outlineColor: "primary.main",
                outlineOffset: -2,
              },
            }}
          >
            <Box sx={{ flexGrow: 1, minWidth: 0 }}>
              <Box sx={{ display: "flex", alignItems: "center", gap: 1 }}>
                <Typography variant="subtitle2" sx={{ fontWeight: 700 }}>
                  {item.title}
                </Typography>
                {"count" in item && (
                  <Chip size="small" variant="outlined" label={countText(item.count)} />
                )}
              </Box>
              <Typography variant="body2" color="text.secondary" sx={{ mt: 0.25 }}>
                {item.desc}
              </Typography>
            </Box>
            <ChevronRightIcon fontSize="small" color="disabled" />
          </Box>
        ))}
      </Box>
    </Paper>
  );
}

export default function Home() {
  const [
    products,
    programs,
    decisions,
    expressions,
    matrices,
    rateSheets,
    overrides,
    publications,
  ] = useQueries({
    queries: [
      { queryKey: ["products"], queryFn: endpoints.products },
      { queryKey: ["programs"], queryFn: () => endpoints.programs() },
      { queryKey: ["decisions"], queryFn: () => endpoints.decisions() },
      { queryKey: ["expressions"], queryFn: () => endpoints.expressions() },
      { queryKey: ["matrices"], queryFn: () => endpoints.matrices() },
      { queryKey: ["rateSheets"], queryFn: () => endpoints.rateSheets() },
      { queryKey: ["overrides"], queryFn: () => endpoints.overrides() },
      { queryKey: ["publications"], queryFn: endpoints.publications },
    ],
  });

  const latestPublication = publications.data?.publications[0];
  const failed = [
    products,
    programs,
    decisions,
    expressions,
    matrices,
    rateSheets,
    overrides,
    publications,
  ].find((q) => q.error);

  const sections: DashboardSection[] = [
    {
      title: "Run pricing operations",
      description: "Start with the product catalog, current pricing, or a loan scenario.",
      items: [
        {
          href: "/products",
          title: "Products",
          desc: "Review catalog entries, margins, and rate-source relationships.",
          count: products.data?.products.length,
        },
        {
          href: "/rate-sheets",
          title: "Rate sheets",
          desc: "Maintain the price grids used for each product and lock term.",
          count: rateSheets.data?.rateSheets.length,
        },
        {
          href: "/sandbox",
          title: "Sandbox",
          desc: "Test a loan scenario before publishing or promoting changes.",
        },
      ],
    },
    {
      title: "Maintain rule inputs",
      description: "Edit the business logic and adjustments that shape eligibility and price.",
      items: [
        {
          href: "/programs",
          title: "Programs",
          desc: "Manage overlays that change eligibility or pricing treatment.",
          count: programs.data?.programs.length,
        },
        {
          href: "/decisions",
          title: "Decisions",
          desc: "Author the rules behind eligibility and pricing outcomes.",
          count: decisions.data?.decisions.length,
        },
        {
          href: "/expressions",
          title: "Expressions",
          desc: "Reuse small pieces of rule logic across artifacts.",
          count: expressions.data?.expressions.length,
        },
        {
          href: "/matrices",
          title: "Matrices",
          desc: "Maintain row-and-column adjustment grids.",
          count: matrices.data?.matrices.length,
        },
        {
          href: "/overrides",
          title: "Overrides",
          desc: "Patch individual values when a targeted correction is required.",
          count: overrides.data?.overrides.length,
        },
      ],
    },
    {
      title: "Release and review",
      description: "See what is published, compare revisions, and promote verified work.",
      items: [
        {
          href: "/publications",
          title: "Publications",
          desc: "Review published versions and move them between environments.",
          count: publications.data?.publications.length,
        },
      ],
    },
  ];

  return (
    <Box>
      <PageHeader
        title="Operations dashboard"
        description="Start with the job you need to complete: maintain products and pricing, edit rule inputs, release verified changes, or test a loan scenario."
      />

      {failed && (
        <Alert severity="error" sx={{ mb: 2 }}>
          Some dashboard information could not be loaded. The navigation links below remain available.
        </Alert>
      )}

      <Paper variant="outlined" sx={{ bgcolor: "background.paper", p: 2, mb: 3 }}>
        <Box
          sx={{
            display: "grid",
            gridTemplateColumns: { xs: "1fr", sm: "repeat(2, 1fr)", lg: "repeat(4, 1fr)" },
            gap: 2,
          }}
        >
          <StatusCell
            label="Working lane"
            value="dev"
            detail="Draft changes stay here until they are published."
          />
          <StatusCell
            label="Product catalog"
            value={countText(products.data?.products.length)}
            detail="Products available for eligibility and pricing."
            loading={products.isLoading}
          />
          <StatusCell
            label="Rate sheets"
            value={countText(rateSheets.data?.rateSheets.length)}
            detail="Product price grids in the working set."
            loading={rateSheets.isLoading}
          />
          <StatusCell
            label="Latest publication"
            value={latestPublication?.label ?? "None yet"}
            detail={
              latestPublication
                ? `${latestPublication.env} · ${new Date(latestPublication.publishedAt).toLocaleString()}`
                : "Publish when the working set is ready to release."
            }
            loading={publications.isLoading}
          />
        </Box>
      </Paper>

      <Box
        sx={{
          display: "grid",
          gridTemplateColumns: { xs: "1fr", lg: "repeat(3, minmax(0, 1fr))" },
          gap: 2,
          alignItems: "start",
        }}
      >
        {sections.map((section) => (
          <WorkflowSection key={section.title} section={section} />
        ))}
      </Box>
    </Box>
  );
}
