import { activeTheme, defineTheme, selectTheme } from "./vendor/theme";

const family = "Maple Mono Normal NF CN, Maple Mono NF CN, Maple Mono, monospace";

export function configureTypography() {
  const current = activeTheme();
  selectTheme(defineTheme({
    id: current.id,
    label: current.label,
    extends: current.spec,
    tokens: {
      font: { sans: family, mono: family },
      light: { foreground: "#525252" },
      dark: { foreground: "#d4d4d4" },
    },
    metrics: {
      typography: {
        caption: { fontWeight: 400 },
        detail: { fontWeight: 400 },
        body: { fontWeight: 400 },
        label: { fontWeight: 400 },
        title: { fontWeight: 400 },
        headline: { fontWeight: 400 },
        display: { fontWeight: 400 },
      },
    },
  }));
}
