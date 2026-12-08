import { effect, localeSettings, signal, Storage } from "nsh";
import { setLocale } from "nsh/i18n";
import { Rex } from "rcp-native";

export type LanguagePreference = "auto" | "zh" | "en";

const storageKey = "interfaceLanguage";

function preferredLanguage(languages: readonly string[]) {
  for (const tag of languages) {
    const language = tag.split("-", 1)[0]?.toLowerCase();
    if (language === "en" || language === "zh") return language;
  }
}

export function createLanguage() {
  const mode = signal<LanguagePreference>("auto");
  const ready = signal(false);
  let usingFallback = false;

  effect(() => {
    const preference = mode();
    if (preference !== "auto") {
      Rex.setLanguage(preference);
      return;
    }
    const languages = localeSettings().languages;
    // NSH prepends the app's override to the device's preferred languages.
    const preferred = preferredLanguage(usingFallback ? languages.slice(1) : languages);
    if (usingFallback && preferred) {
      usingFallback = false;
      setLocale(null);
    } else if (!usingFallback && !preferred) {
      usingFallback = true;
      setLocale("zh");
    }
    Rex.setLanguage(preferred ?? "zh");
  });

  function applyLanguage(value: LanguagePreference) {
    usingFallback = false;
    setLocale(value === "auto" ? null : value);
    mode.set(value);
  }

  void Storage.getItem(storageKey).then(saved => {
    if (saved === "zh" || saved === "en") applyLanguage(saved);
  }).catch(() => {}).finally(() => ready.set(true));

  async function select(value: LanguagePreference) {
    await Storage.setItem(storageKey, value);
    applyLanguage(value);
  }

  return { mode, ready, select };
}
