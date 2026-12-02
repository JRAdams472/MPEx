/** Shared admin-UI validation for lender-margin inputs. Mirrors the API's
 * finite ±5-point bound; blank is valid only for product overrides, where it
 * means "inherit the global default". */
export function parseMarginInput(
  input: string,
  { allowBlank = false }: { allowBlank?: boolean } = {},
): { ok: boolean; margin: number | null } {
  const trimmed = input.trim();
  if (trimmed === "") {
    return { ok: allowBlank, margin: null };
  }
  const margin = Number(trimmed);
  return {
    ok: Number.isFinite(margin) && Math.abs(margin) <= 5,
    margin: Number.isFinite(margin) ? margin : null,
  };
}
