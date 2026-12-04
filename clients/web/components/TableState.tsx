"use client";

import Skeleton from "@mui/material/Skeleton";
import TableCell from "@mui/material/TableCell";
import TableRow from "@mui/material/TableRow";
import type { ReactNode } from "react";

import EmptyState from "./EmptyState";

export function TableLoadingRows({
  columns,
  rows = 4,
}: {
  columns: number;
  rows?: number;
}) {
  return (
    <>
      {Array.from({ length: rows }, (_, row) => (
        <TableRow key={row}>
          <TableCell colSpan={columns} sx={{ py: 1.25 }}>
            <Skeleton
              variant="text"
              height={24}
              width={`${Math.max(38, 82 - row * 12)}%`}
            />
          </TableCell>
        </TableRow>
      ))}
    </>
  );
}

export function TableEmptyRow({
  columns,
  title,
  description,
  action,
}: {
  columns: number;
  title: string;
  description?: string;
  action?: ReactNode;
}) {
  return (
    <TableRow>
      <TableCell colSpan={columns}>
        <EmptyState compact title={title} description={description} action={action} />
      </TableCell>
    </TableRow>
  );
}
