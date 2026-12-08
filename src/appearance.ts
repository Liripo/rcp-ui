import { effect, platform, setColorScheme, signal, Storage } from "nsh";
import { Rex } from "rcp-native";

export type Appearance = "auto" | "light" | "dark";

const storageKey = "interfaceAppearance";

export function createAppearance() {
  const mode = signal<Appearance>("auto");
  const rexMode = signal<"light" | "dark" | "system">("system");
  const ready = signal(false);
  let reading = false;

  effect(() => {
    const selected = mode();
    setColorScheme(selected === "auto" ? rexMode() : selected);
  });

  async function refresh() {
    if (platform.os !== "macos" || !ready() || mode() !== "auto" || reading) return;
    reading = true;
    try {
      const value = await Rex.interfaceAppearance();
      rexMode.set(value === "light" || value === "dark" ? value : "system");
    } catch {
      rexMode.set("system");
    } finally {
      reading = false;
    }
  }

  void Storage.getItem(storageKey).then((saved) => {
    if (saved === "light" || saved === "dark") mode.set(saved);
  }).catch(() => {}).finally(() => {
    ready.set(true);
    void refresh();
  });

  async function select(value: Appearance) {
    const previous = mode();
    mode.set(value);
    if (value === "auto") void refresh();
    try {
      await Storage.setItem(storageKey, value);
    } catch (error) {
      mode.set(previous);
      if (previous === "auto") void refresh();
      throw error;
    }
  }

  return { mode, ready, refresh, select };
}
