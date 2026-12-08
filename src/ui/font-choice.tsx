import { t } from "nsh/i18n";
import { Text, View } from "nsh";
import { Select } from "nsh/base";
import { fontLabel, type FontChoice } from "./typography";
import { colors } from "./controls";
import { Check, ChevronDown, Icon } from "./vendor/ui/lib/icons";
import { popInStyles, popupSurface } from "./vendor/ui/lib/popup";

export function FontSelector(props: {
  value: FontChoice;
  fonts: FontChoice[];
  loading: boolean;
  loadFailed: boolean;
  disabled: boolean;
  change: (font: FontChoice) => void;
}) {
  const fonts = () => props.fonts.some(({ id }) => id === props.value.id)
    ? props.fonts : [props.value, ...props.fonts];
  const entrance = () => popInStyles();
  return (
    <View class="gap-1">
      <Select
        accessibilityLabel={t("settings.font")}
        value={props.value.id}
        items={fonts().map(font => ({ value: font.id, title: fontLabel(font) }))}
        disabled={props.disabled}
        searchable
        searchAccessibilityLabel={t("settings.searchFonts")}
        searchPlaceholder={t("settings.searchFonts")}
        searchClass="mb-1 min-h-8 rounded-md border border-border px-2 text-sm text-foreground focus-visible:border-ring"
        placement="bottom"
        cover={false}
        offset={4}
        popupStyle={[popupSurface(), entrance().style]}
        popupStartingStyle={entrance().starting}
        listClass="max-h-48"
        itemClass="min-h-8 justify-center rounded-sm px-2 focus:bg-accent selected:bg-muted"
        trigger={
          <View class="min-h-8 flex-row items-center justify-between rounded-md border border-border px-3 hover:bg-accent active:opacity-80 focus-visible:border-ring disabled:opacity-50">
            <Text class="line-clamp-1 flex-1 text-sm text-foreground">{fontLabel(props.value)}</Text>
            <Icon icon={ChevronDown} size={14} tint={colors.mutedForeground} />
          </View>
        }
        renderItem={({ value, title }) => (
          <View class="flex-row items-center justify-between">
            <Text class="line-clamp-1 flex-1 text-sm text-foreground">{title}</Text>
            <If when={props.value.id === value}>
              <Icon icon={Check} size={14} tint={colors.foreground} />
            </If>
          </View>
        )}
        empty={<Text class="px-2 py-2 text-sm text-muted-foreground">{t("settings.noFonts")}</Text>}
        onChange={({ value }) => {
          const selected = fonts().find(({ id }) => id === value);
          if (selected) props.change(selected);
        }}
      />
      <If when={props.loading || props.loadFailed}>
        <Text class="text-xs text-muted-foreground" accessibilityLiveRegion="polite">
          {props.loading ? t("settings.loadingFonts") : t("settings.fontLoadError")}
        </Text>
      </If>
      <View class="flex-row items-center justify-between gap-2 rounded-md bg-muted px-2 py-1">
        <Text class="text-xs text-muted-foreground">{t("settings.fontPreview")}</Text>
        <Text class="line-clamp-1 text-sm text-foreground" style={{ fontFamily: props.value.family }}>
          {t("settings.sampleText")}
        </Text>
      </View>
    </View>
  );
}
