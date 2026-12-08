import { platform, signal, Storage } from "nsh";
import { t } from "nsh/i18n";
import { Rex } from "rcp-native";
import { activeTheme, defineTheme, selectTheme } from "./vendor/theme";

export type FontChoice = { id: string; label: string; family: string };

const base = activeTheme();
const storageKey = "interfaceFont";
const platformDefault = platform.os === "macos"
  ? { label: "settings.pingFang", family: "PingFang SC, system-ui" } as const
  : platform.os === "windows"
    ? { label: "settings.yaHei", family: "Microsoft YaHei UI, Microsoft YaHei, system-ui" } as const
    : { label: "settings.defaultFont", family: "system-ui" } as const;
const defaultFont: FontChoice = { id: "system", label: "", family: platformDefault.family };
const presets: FontChoice[] = [
  defaultFont,
  { id: "monospace", label: "", family: "monospace" },
  { id: "maple", label: "Maple Mono", family: "Maple Mono Normal NF CN, Maple Mono NF CN, Maple Mono, monospace" },
];

export function fontLabel(font: FontChoice) {
  if (font.id === "system") return t(platformDefault.label);
  if (font.id === "monospace") return t("settings.monospace");
  return font.label;
}

function fontFamily(name: string): FontChoice | undefined {
  name = name.trim();
  if (!name || /[\x00-\x1f\x7f]/.test(name)) return;
  return {
    id: `family:${name}`,
    label: name,
    family: `${JSON.stringify(name)}, ${defaultFont.family}`,
  };
}

function readFont(id: string | null) {
  return presets.find((font) => font.id === id)
    ?? (id?.startsWith("family:") ? fontFamily(id.slice("family:".length)) : undefined);
}

export function configureTypography(font = defaultFont) {
  selectTheme(defineTheme({
    id: base.id,
    label: base.label,
    extends: base.spec,
    tokens: {
      font: { sans: font.family, mono: font.id === "maple" ? font.family : "monospace" },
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

export function createTypography() {
  const choice = signal(defaultFont);
  const ready = signal(false);
  const fonts = signal(presets);
  const loading = signal(false);
  const loadFailed = signal(false);
  let loaded = false;

  function apply(font: FontChoice) {
    configureTypography(font);
    choice.set(font);
  }

  void Storage.getItem(storageKey).then((saved) => {
    const font = readFont(saved);
    if (font) apply(font);
  }).catch(() => {}).finally(() => ready.set(true));

  async function loadFonts() {
    if (loaded || loading()) return;
    loading.set(true);
    loadFailed.set(false);
    try {
      const families = await Rex.installedFonts();
      const pinned = new Set(["maple mono", platformDefault.family.split(",")[0].toLowerCase()]);
      const options = families.flatMap((name) => {
        const font = fontFamily(name);
        return font && !pinned.has(font.label.toLowerCase()) ? [font] : [];
      });
      fonts.set([...presets, ...options]);
      loaded = true;
    } catch {
      loadFailed.set(true);
    } finally {
      loading.set(false);
    }
  }

  async function select(font: FontChoice) {
    const previous = choice();
    apply(font);
    try {
      await Storage.setItem(storageKey, font.id);
    } catch (error) {
      apply(previous);
      throw error;
    }
  }

  return { choice, ready, fonts, loading, loadFailed, loadFonts, select };
}
