"use client";

import Typography from "@mui/material/Typography";
import Table from "@mui/material/Table";
import TableBody from "@mui/material/TableBody";
import TableCell from "@mui/material/TableCell";
import TableContainer from "@mui/material/TableContainer";
import TableHead from "@mui/material/TableHead";
import TableRow from "@mui/material/TableRow";
import Paper from "@mui/material/Paper";
import Chip from "@mui/material/Chip";
import Alert from "@mui/material/Alert";
import Link from "next/link";
import { useQuery } from "@tanstack/react-query";
import Button from "@mui/material/Button";

import PageHeader from "@/components/PageHeader";
import StatusChip from "@/components/StatusChip";
import { TableEmptyRow, TableLoadingRows } from "@/components/TableState";
import { endpoints, type Product } from "@/lib/api";
import { useMe } from "@/lib/me";

function rateSource(p: Product): string {
  if (p.mndLabel) return `index — ${p.mndLabel}`;
  if (p.baseProductCode) {
    const sign = p.rateAdjustment >= 0 ? "+" : "";
    return `${p.baseProductCode} ${sign}${p.rateAdjustment}`;
  }
  return "manual";
}

export default function ProductsPage() {
  const { data, isLoading, error } = useQuery({
    queryKey: ["products"],
    queryFn: endpoints.products,
  });
  const { isAdmin } = useMe();

  if (error) return <Alert severity="error">{`${error}`}</Alert>;

  return (
    <>
      <PageHeader
        title="Products"
        description="Review the loan products teams price and evaluate. Select a product to inspect its rate source, margin behavior, and catalog details."
        actions={
          isAdmin ? (
            <Button component={Link} href="/products/new" variant="contained" size="small">
              New product
            </Button>
          ) : undefined
        }
      />
      <TableContainer component={Paper} variant="outlined">
        <Table size="small">
          <TableHead>
            <TableRow>
              <TableCell>Code</TableCell>
              <TableCell>Name</TableCell>
              <TableCell>Loan type</TableCell>
              <TableCell>Agency</TableCell>
              <TableCell>Catalog lane</TableCell>
              <TableCell>Amortization</TableCell>
              <TableCell align="right">Bucket anchor (mo)</TableCell>
              <TableCell>Rate source</TableCell>
              <TableCell>Lifecycle</TableCell>
              <TableCell>Status</TableCell>
            </TableRow>
          </TableHead>
          <TableBody>
            {isLoading && <TableLoadingRows columns={10} />}
            {data?.products.map((p) => (
              <TableRow key={p.code} hover>
                <TableCell>
                  <Link
                    href={`/products/${p.code}`}
                    style={{ color: "inherit", fontWeight: 600 }}
                  >
                    {p.code}
                  </Link>
                </TableCell>
                <TableCell>{p.name}</TableCell>
                <TableCell>{p.loanType}</TableCell>
                <TableCell>{p.agency ?? "—"}</TableCell>
                <TableCell>
                  <Chip
                    label={p.catalogLane}
                    size="small"
                    color={p.catalogLane === "test" ? "warning" : "info"}
                    variant="outlined"
                  />
                </TableCell>
                <TableCell>{p.amortization}</TableCell>
                <TableCell align="right">{p.termMonths}</TableCell>
                <TableCell>
                  <Typography variant="body2" color="text.secondary">
                    {rateSource(p)}
                  </Typography>
                </TableCell>
                <TableCell>
                  <StatusChip
                    status={p.status ?? "published"}
                    hasPublished={p.hasPublished}
                  />
                </TableCell>
                <TableCell>
                  <Chip
                    label={p.active ? "active" : "inactive"}
                    size="small"
                    color={p.active ? "success" : "default"}
                    variant="outlined"
                  />
                </TableCell>
              </TableRow>
            ))}
            {data && data.products.length === 0 && (
              <TableEmptyRow
                columns={10}
                title="No products in the catalog"
                description="Products are seeded by the backend catalog. If you expected entries here, verify the catalog seed or contact an administrator."
              />
            )}
          </TableBody>
        </Table>
      </TableContainer>
    </>
  );
}
