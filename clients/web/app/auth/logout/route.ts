import { NextResponse } from "next/server";

import { APP_ORIGIN, clearSession } from "@/lib/auth";

/** Drop the session cookie and bounce back through the login flow. */
export async function GET() {
  await clearSession();
  return NextResponse.redirect(new URL("/auth/login", APP_ORIGIN));
}
