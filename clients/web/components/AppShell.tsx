"use client";

import Box from "@mui/material/Box";
import AppBar from "@mui/material/AppBar";
import Toolbar from "@mui/material/Toolbar";
import Typography from "@mui/material/Typography";
import Drawer from "@mui/material/Drawer";
import List from "@mui/material/List";
import ListItemButton from "@mui/material/ListItemButton";
import ListItemIcon from "@mui/material/ListItemIcon";
import ListItemText from "@mui/material/ListItemText";
import Divider from "@mui/material/Divider";
import Button from "@mui/material/Button";
import DashboardIcon from "@mui/icons-material/Dashboard";
import InventoryIcon from "@mui/icons-material/Inventory2";
import WorkspacePremiumIcon from "@mui/icons-material/WorkspacePremium";
import AccountTreeIcon from "@mui/icons-material/AccountTree";
import FunctionsIcon from "@mui/icons-material/Functions";
import GridOnIcon from "@mui/icons-material/GridOn";
import TableChartIcon from "@mui/icons-material/TableChart";
import TuneIcon from "@mui/icons-material/Tune";
import ScienceIcon from "@mui/icons-material/Science";
import AdminPanelSettingsIcon from "@mui/icons-material/AdminPanelSettings";
import SettingsIcon from "@mui/icons-material/Settings";
import FactCheckIcon from "@mui/icons-material/FactCheck";
import PublishIcon from "@mui/icons-material/Publish";
import HistoryIcon from "@mui/icons-material/History";
import LogoutIcon from "@mui/icons-material/Logout";
import Chip from "@mui/material/Chip";
import IconButton from "@mui/material/IconButton";
import Tooltip from "@mui/material/Tooltip";
import Link from "next/link";
import { usePathname } from "next/navigation";
import { useState, type ReactElement } from "react";

import { useMe } from "@/lib/me";
import PublishDialog from "./PublishDialog";

const DRAWER_WIDTH = 248;

type NavItem = {
  href: string;
  label: string;
  icon: ReactElement;
  adminOnly?: boolean;
  auditAccess?: boolean;
};

const NAV_SECTIONS: Array<{ title: string; items: NavItem[] }> = [
  {
    title: "Operate",
    items: [
      { href: "/", label: "Dashboard", icon: <DashboardIcon /> },
      { href: "/products", label: "Products", icon: <InventoryIcon /> },
      { href: "/rate-sheets", label: "Rate sheets", icon: <TableChartIcon /> },
      { href: "/sandbox", label: "Sandbox", icon: <ScienceIcon /> },
    ],
  },
  {
    title: "Rule assets",
    items: [
      { href: "/programs", label: "Programs", icon: <WorkspacePremiumIcon /> },
      { href: "/decisions", label: "Decisions", icon: <AccountTreeIcon /> },
      { href: "/expressions", label: "Expressions", icon: <FunctionsIcon /> },
      { href: "/matrices", label: "Matrices", icon: <GridOnIcon /> },
      { href: "/overrides", label: "Overrides", icon: <TuneIcon /> },
    ],
  },
  {
    title: "Release",
    items: [
      { href: "/publications", label: "Publications", icon: <HistoryIcon /> },
      { href: "/audit", label: "Audit", icon: <FactCheckIcon />, auditAccess: true },
    ],
  },
  {
    title: "Admin",
    items: [
      { href: "/settings", label: "Settings", icon: <SettingsIcon />, adminOnly: true },
      { href: "/grants", label: "Grants", icon: <AdminPanelSettingsIcon />, adminOnly: true },
    ],
  },
];

function canSee(item: NavItem, isAdmin: boolean, canAudit: boolean) {
  if (item.adminOnly) return isAdmin;
  if (item.auditAccess) return canAudit;
  return true;
}

export default function AppShell({ children }: { children: React.ReactNode }) {
  const pathname = usePathname();
  const [publishOpen, setPublishOpen] = useState(false);
  const { me, canPublish, isAdmin, canAudit } = useMe();

  return (
    <Box sx={{ display: "flex", minHeight: "100vh" }}>
      <AppBar
        position="fixed"
        elevation={0}
        sx={{
          zIndex: (t) => t.zIndex.drawer + 1,
          bgcolor: "background.paper",
          borderBottom: 1,
          borderColor: "divider",
        }}
      >
        <Toolbar variant="dense" sx={{ gap: 2 }}>
          <Typography
            variant="h6"
            component={Link}
            href="/"
            sx={{ color: "primary.main", textDecoration: "none", fontWeight: 750 }}
          >
            MPEx
          </Typography>
          <Typography variant="body2" color="text.secondary" sx={{ flexGrow: 1 }}>
            Mortgage pricing &amp; eligibility operations
          </Typography>
          {canPublish && (
            <Button
              variant="contained"
              size="small"
              startIcon={<PublishIcon />}
              onClick={() => setPublishOpen(true)}
            >
              Publish
            </Button>
          )}
          {me && (
            <Chip
              size="small"
              variant="outlined"
              label={`${me.email ?? me.sub} · ${me.roles.join(", ") || "no roles"}`}
            />
          )}
          <Tooltip title="Sign out">
            <IconButton size="small" component="a" href="/auth/logout">
              <LogoutIcon fontSize="small" />
            </IconButton>
          </Tooltip>
        </Toolbar>
      </AppBar>

      <Drawer
        variant="permanent"
        sx={{
          width: DRAWER_WIDTH,
          flexShrink: 0,
          "& .MuiDrawer-paper": {
            width: DRAWER_WIDTH,
            boxSizing: "border-box",
            bgcolor: "background.paper",
            borderColor: "divider",
            display: "flex",
            flexDirection: "column",
          },
        }}
      >
        <Toolbar variant="dense" />
        <Divider />
        <Box
          component="nav"
          aria-label="Primary"
          sx={{ px: 1, py: 1.5, overflowY: "auto", flexGrow: 1, minHeight: 0 }}
        >
          {NAV_SECTIONS.map((section) => {
            const items = section.items.filter((item) => canSee(item, isAdmin, canAudit));
            if (items.length === 0) return null;
            return (
              <Box key={section.title} sx={{ mb: 2 }}>
                <Typography
                  variant="caption"
                  color="text.secondary"
                  sx={{
                    display: "block",
                    px: 1,
                    pb: 0.5,
                    fontWeight: 700,
                    letterSpacing: "0.08em",
                    textTransform: "uppercase",
                  }}
                >
                  {section.title}
                </Typography>
                <List dense disablePadding>
                  {items.map((item) => {
                    const selected =
                      item.href === "/"
                        ? pathname === "/"
                        : pathname.startsWith(item.href);
                    return (
                      <ListItemButton
                        key={item.href}
                        component={Link}
                        href={item.href}
                        selected={selected}
                        sx={{
                          borderRadius: 1,
                          mb: 0.25,
                          minHeight: 36,
                          "&.Mui-selected": {
                            bgcolor: "action.selected",
                            color: "primary.main",
                          },
                          "&.Mui-selected:hover": {
                            bgcolor: "action.selected",
                          },
                        }}
                      >
                        <ListItemIcon sx={{ minWidth: 34, color: "inherit" }}>
                          {item.icon}
                        </ListItemIcon>
                        <ListItemText
                          primary={item.label}
                          slotProps={{
                            primary: {
                              sx: {
                                fontSize: 13,
                                fontWeight: selected ? 650 : 500,
                              },
                            },
                          }}
                        />
                      </ListItemButton>
                    );
                  })}
                </List>
              </Box>
            );
          })}
        </Box>
        <Divider />
        <Box sx={{ px: 2, py: 1.5 }}>
          <Typography variant="caption" color="text.secondary" sx={{ display: "block" }}>
            Artifact lane
          </Typography>
          <Box sx={{ display: "flex", alignItems: "center", gap: 1, mt: 0.5 }}>
            <Chip size="small" color="primary" variant="outlined" label="dev" />
            <Typography variant="caption" color="text.secondary">
              Drafts and working copies
            </Typography>
          </Box>
        </Box>
      </Drawer>

      <Box component="main" sx={{ flexGrow: 1, p: { xs: 2, md: 3 }, minWidth: 0 }}>
        <Toolbar variant="dense" />
        {children}
      </Box>

      <PublishDialog open={publishOpen} onClose={() => setPublishOpen(false)} />
    </Box>
  );
}
