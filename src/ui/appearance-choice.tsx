import { t } from "nsh/i18n";
import type { Appearance } from "../appearance";
import { SegmentedChoice } from "./segmented-choice";

const options = (): { value: Appearance; label: string }[] => [
  { value: "auto", label: t("settings.autoAppearance") },
  { value: "light", label: t("settings.light") },
  { value: "dark", label: t("settings.dark") },
];

export function AppearanceChoice(props: {
  value: Appearance;
  disabled: boolean;
  change: (mode: Appearance) => void;
}) {
  return (
    <SegmentedChoice
      label={t("settings.appearance")}
      options={options()}
      value={props.value}
      disabled={props.disabled}
      change={props.change}
    />
  );
}
