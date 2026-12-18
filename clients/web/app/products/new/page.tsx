"use client";

import Alert from "@mui/material/Alert";
import Typography from "@mui/material/Typography";

import PageHeader from "@/components/PageHeader";
import ProductForm from "@/components/ProductForm";
import { useMe } from "@/lib/me";

export default function NewProductPage() {
  const { isAdmin, isLoading } = useMe();

  if (!isLoading && !isAdmin) {
    return (
      <Alert severity="warning">
        Product creation is an administrator function. Your role can review
        the catalog but cannot create or edit products.
      </Alert>
    );
  }

  return (
    <>
      <PageHeader
        title="Create product"
        description="Add a governed catalog product. References are validated against the artifact and investor catalogs before anything persists; the write is hash-chain audited and visible to evaluation on the next request."
      />
      <Typography variant="body2" color="text.secondary" sx={{ mb: 2, maxWidth: "72ch" }}>
        New products default to the live catalog lane — pick the test lane
        while proving a fixture. Rate source and lender margin are edited on
        the product page after creation.
      </Typography>
      {!isLoading && isAdmin && <ProductForm mode="create" />}
    </>
  );
}
