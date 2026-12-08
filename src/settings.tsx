import { t } from "nsh/i18n";
import { Image, platform, Scroll, signal, Text, View, type JSX, type KeyEvent, type Point, type ViewRef } from "nsh";
import { currentWindow, Window } from "nsh/desktop";
import logo from "../assets/rcp-ui-mark.svg";
import type { createAppearance } from "./appearance";
import type { CloseBehavior, createCloseBehavior } from "./close-behavior";
import type { createLanguage, LanguagePreference } from "./language";
import { conflictPolicies, type ConflictPolicy } from "./transfers";
import { AppearanceChoice } from "./ui/appearance-choice";
import { Button, colors, Icon, IconButton, RotateCcw, X } from "./ui/controls";
import { FontSelector } from "./ui/font-choice";
import { SegmentedChoice } from "./ui/segmented-choice";
import { tooltipBubble } from "./ui/tooltip";
import { createTypography } from "./ui/typography";
import { ChevronDown, Settings as SettingsIcon } from "./ui/vendor/ui/lib/icons";
import { Menu, MenuContent, MenuItem, MenuTrigger } from "./ui/vendor/ui/menu";

const DEFAULT_SHORTCUT = "ctrl+shift+j";
const languageOptions = (): { value: LanguagePreference; label: string }[] => [
  { value: "auto", label: t("settings.followSystem") },
  { value: "zh", label: t("settings.chinese") },
  { value: "en", label: t("settings.english") },
];
const closeOptions = (): { value: CloseBehavior; label: string }[] => [
  { value: "tray", label: t("settings.hideToTray") },
  { value: "quit", label: t("settings.quit") },
];
const namedKeys = new Map([
  ["ArrowUp", "up"], ["ArrowDown", "down"], ["ArrowLeft", "left"], ["ArrowRight", "right"],
  ["Enter", "enter"], ["Backspace", "backspace"], ["Delete", "delete"], ["Insert", "insert"],
  ["Home", "home"], ["End", "end"], ["PageUp", "pageup"], ["PageDown", "pagedown"],
  ["Escape", "escape"], ["Tab", "tab"], [" ", "space"],
]);
const physicalLabels = new Map([
  ["Backquote", "`"], ["Minus", "-"], ["Equal", "="], ["BracketLeft", "["], ["BracketRight", "]"],
  ["Backslash", "\\"], ["Semicolon", ";"], ["Quote", "'"], ["Comma", ","], ["Period", "."], ["Slash", "/"],
]);

function keyLabel(part: string) {
  const key = part.trim();
  const physical = key.match(/^\[(\w+)\]$/)?.[1];
  if (physical) {
    return physicalLabels.get(physical)
      ?? physical.replace(/^(Key|Digit|Arrow)(?=[A-Z0-9])/, "");
  }
  if (key.toLowerCase() === "cmd") return platform.os === "windows" ? "Win" : "Cmd";
  return key.charAt(0).toUpperCase() + key.slice(1);
}

export function shortcutLabel(key: string) {
  return key.split(">").map((chord) => chord.split("+").map(keyLabel).join(" + ")).join(" → ");
}

function recordedShortcut(event: KeyEvent, modifiers: string[]) {
  const functionKey = /^F(?:[1-9]|1[0-9]|2[0-4])$/.test(event.key);
  if (!modifiers.length && !functionKey) return null;
  const named = namedKeys.get(event.key);
  if (functionKey || named) return [...modifiers, named ?? event.key.toLowerCase()].join("+");
  if (/^[a-z0-9]$/i.test(event.key)) return [...modifiers, event.key.toLowerCase()].join("+");
  if (/^(Key[A-Z]|Digit[0-9]|Numpad[A-Za-z0-9]+|Intl[A-Za-z]+)$/.test(event.code) || physicalLabels.has(event.code)) {
    return [...modifiers, `[${event.code}]`].join("+");
  }
  return null;
}

function SettingsTitleBar(props: { busy: boolean; close: () => void }) {
  const window = currentWindow();
  let dragOrigin: Point | undefined;
  return (
    <View class="flex-row items-center border-b border-border pr-3">
      <View
        testID="settings-title-bar"
        class="h-11 flex-1 flex-row items-center gap-2 px-4"
        onPanStart={() => { dragOrigin = window.state()?.bounds.origin; }}
        onPanEnd={({ translation, cancelled }) => {
          const origin = dragOrigin;
          dragOrigin = undefined;
          if (origin && !cancelled) {
            window.setBounds({ origin: { x: origin.x + translation.x, y: origin.y + translation.y } });
          }
        }}
      >
        <Image src={logo} class="size-5" accessible={false} style={{ pointerEvents: "none" }} />
        <Text class="text-base text-foreground">{t("settings.title")}</Text>
      </View>
      <IconButton
        size="sm"
        icon={X}
        accessibilityLabel={t("settings.close")}
        tooltip={tooltipBubble(t("settings.close"))}
        disabled={props.busy}
        onPress={props.close}
      />
    </View>
  );
}

function SettingsRow(props: { label: string; children: JSX.Element }) {
  return (
    <View class="flex-row items-start gap-3">
      <View class="min-h-8 min-w-0 flex-1 justify-center">
        <Text class="text-sm text-foreground">{props.label}</Text>
      </View>
      <View class="w-60 shrink-0 gap-1">{props.children}</View>
    </View>
  );
}

function ShortcutKeys(props: { label: string }) {
  return (
    <View class="min-w-0 flex-1 flex-row flex-wrap gap-1" accessibilityLiveRegion="polite">
      {props.label.split(" + ").filter(Boolean).map((key) => (
        <View class="min-h-6 min-w-6 items-center justify-center rounded-sm border border-border bg-muted px-1.5">
          <Text class="font-mono text-xs text-foreground">{key}</Text>
        </View>
      ))}
    </View>
  );
}

export function Settings(props: {
  appearance: ReturnType<typeof createAppearance>;
  language: ReturnType<typeof createLanguage>;
  closeBehavior: ReturnType<typeof createCloseBehavior>;
  current: string | null | undefined;
  readError: string;
  busy: boolean;
  shortcutMissing: boolean;
  refreshShortcut: () => Promise<void>;
  applyShortcut: (key?: string) => Promise<void>;
  conflictPolicy: ConflictPolicy;
  applyConflictPolicy: (policy: ConflictPolicy) => Promise<void>;
}) {
  const open = signal(false);
  const error = signal("");
  const recording = signal(false);
  const applying = signal(false);
  const typography = createTypography();
  const busy = () => props.busy || applying();
  let recordButton: ViewRef | undefined;

  function showSettings() {
    if (open()) {
      Window.get("settings")?.focus();
      return;
    }
    error.set("");
    void props.refreshShortcut();
    open.set(true);
    void typography.loadFonts();
  }

  function closeSettings() {
    recording.set(false);
    open.set(false);
  }

  function record(event: KeyEvent) {
    if (!recording() || event.repeat) return;
    const { control, alt, shift, platform: command, altGraph } = event.modifiers;
    if (altGraph) return;
    const modifiers = [
      ...(control ? ["ctrl"] : []), ...(alt ? ["alt"] : []),
      ...(shift ? ["shift"] : []), ...(command ? ["cmd"] : []),
    ];
    if (!modifiers.length && (event.key === "Escape" || event.key === "Tab")) {
      recording.set(false);
      return;
    }
    const key = recordedShortcut(event, modifiers);
    if (!key) return;
    recording.set(false);
    if (key.toLowerCase() !== props.current?.toLowerCase()) void apply(() => props.applyShortcut(key));
  }

  async function apply(change: () => Promise<void>) {
    if (busy()) return;
    applying.set(true);
    error.set("");
    try {
      await change();
    } catch (cause) {
      error.set(cause instanceof Error ? cause.message : String(cause));
    } finally {
      applying.set(false);
    }
  }

  return (
    <>
      <IconButton
        icon={SettingsIcon}
        accessibilityLabel={t("settings.open")}
        tooltip={tooltipBubble(t("settings.open"))}
        disabled={busy()}
        onPress={showSettings}
      />
      <Window
        id="settings"
        kind="dialog"
        title={t("settings.title")}
        parent="main"
        open={open()}
        defaultSize={{ width: 400, height: 520 }}
        defaultPosition="parentCenter"
        frame="none"
        titleBar={{ style: "hidden", height: 44 }}
        resizable={false}
        movable
        closeOnPress={!busy()}
        closeOnEscape={!busy() && !recording()}
        onOpenChange={({ open: visible }) => { if (!visible) closeSettings(); }}
      >
        {() => (
          <View class="flex-1 bg-background">
            <SettingsTitleBar busy={busy()} close={closeSettings} />
            <Scroll class="flex-1 bg-muted/40" contentClass="gap-2.5 px-4 py-3">
              <View class="gap-2 rounded-lg border border-border bg-card px-3 py-2">
                <SettingsRow label={t("settings.language")}>
                  <SegmentedChoice
                    label={t("settings.language")}
                    options={languageOptions()}
                    value={props.language.mode()}
                    disabled={busy() || !props.language.ready()}
                    change={(value) => {
                      if (value !== props.language.mode()) void apply(() => props.language.select(value));
                    }}
                  />
                </SettingsRow>
                <View class="border-t border-border pt-2">
                  <SettingsRow label={t("settings.appearance")}>
                    <AppearanceChoice
                      value={props.appearance.mode()}
                      disabled={busy() || !props.appearance.ready()}
                      change={(value) => {
                        if (value !== props.appearance.mode()) void apply(() => props.appearance.select(value));
                      }}
                    />
                    <Text class="text-xs text-muted-foreground">
                      {platform.os === "macos" ? t("settings.autoRexAppearance") : t("settings.autoSystemAppearance")}
                    </Text>
                  </SettingsRow>
                </View>
                <View class="border-t border-border pt-2">
                  <SettingsRow label={t("settings.font")}>
                    <FontSelector
                      value={typography.choice()}
                      fonts={typography.fonts()}
                      loading={typography.loading()}
                      loadFailed={typography.loadFailed()}
                      disabled={busy() || !typography.ready()}
                      change={(font) => {
                        if (font.id !== typography.choice().id) void apply(() => typography.select(font));
                      }}
                    />
                  </SettingsRow>
                </View>
              </View>
              <View class="gap-2 rounded-lg border border-border bg-card px-3 py-2">
                <SettingsRow label={t("settings.closeBehavior")}>
                  <SegmentedChoice
                    label={t("settings.closeBehavior")}
                    options={closeOptions()}
                    value={props.closeBehavior.mode()}
                    disabled={busy() || !props.closeBehavior.ready()}
                    change={(value) => {
                      if (value !== props.closeBehavior.mode()) void apply(() => props.closeBehavior.select(value));
                    }}
                  />
                </SettingsRow>
                <View class="border-t border-border pt-2">
                  <SettingsRow label={t("settings.transferConflict")}>
                    <Menu>
                      <MenuTrigger>
                        <Button
                          variant="outline"
                          size="sm"
                          style={{ minHeight: 32 }}
                          accessibilityLabel={t("settings.transferConflict")}
                          disabled={busy()}
                        >
                          <Text class="flex-1 text-sm text-foreground">
                            {t(conflictPolicies.find(item => item.value === props.conflictPolicy)?.labelKey ?? "transfer.askPolicy")}
                          </Text>
                          <Icon icon={ChevronDown} size={14} tint={colors.mutedForeground} />
                        </Button>
                      </MenuTrigger>
                      <MenuContent>
                        {conflictPolicies.map(option => (
                          <MenuItem onSelect={() => void apply(() => props.applyConflictPolicy(option.value))}>
                            <Text class="text-sm text-foreground">{t(option.labelKey)}</Text>
                          </MenuItem>
                        ))}
                      </MenuContent>
                    </Menu>
                  </SettingsRow>
                </View>
              </View>
              <View class="gap-2 rounded-lg border border-border bg-card p-3">
                <View class="flex-row items-center justify-between gap-2">
                  <Text class="text-sm text-foreground">{t("settings.shortcut")}</Text>
                  <If when={props.shortcutMissing}>
                    <Button
                      size="sm"
                      variant="outline"
                      disabled={busy() || recording()}
                      onPress={() => void apply(() => props.applyShortcut())}
                    >
                      {t("panel.enableShortcut")}
                    </Button>
                  </If>
                </View>
                <Text class="text-xs text-muted-foreground">
                  {props.current === null ? t("settings.customShortcut") : t("settings.shortcutHint")}
                </Text>
                <If when={props.current !== null}>
                  <View class="flex-row items-center gap-2">
                    <ShortcutKeys label={shortcutLabel(props.current || "")} />
                    <View class="shrink-0 flex-row items-center gap-1">
                      <View
                        captureKeys={recording() ? "all" : "none"}
                        onKeyDown={record}
                        onFocusOut={() => recording.set(false)}
                      >
                        <Button
                          size="sm"
                          variant="outline"
                          ref={(ref) => { recordButton = ref; }}
                          accessibilityLabel={t("settings.record")}
                          selected={recording()}
                          disabled={busy() || (props.current === undefined && !props.readError)}
                          onPress={() => {
                            recording.set(!recording());
                            if (recording()) recordButton?.focus();
                          }}
                        >
                          {recording() ? t("settings.recording") : t("settings.record")}
                        </Button>
                      </View>
                      <IconButton
                        size="sm"
                        icon={RotateCcw}
                        accessibilityLabel={t("settings.resetShortcut")}
                        tooltip={tooltipBubble(t("settings.resetShortcut"))}
                        disabled={busy() || recording() || props.current?.toLowerCase() === DEFAULT_SHORTCUT}
                        onPress={() => void apply(() => props.applyShortcut(DEFAULT_SHORTCUT))}
                      />
                    </View>
                  </View>
                  <If when={recording()}>
                    <Text class="text-xs text-muted-foreground" accessibilityLiveRegion="polite">{t("settings.recordHint")}</Text>
                  </If>
                  <If when={!!props.readError}>
                    <Text class="text-sm text-destructive">{props.readError}</Text>
                  </If>
                </If>
              </View>
            </Scroll>
            <If when={!!error()}>
              <View class="border-t border-border bg-background px-4 py-2">
                <Text class="text-sm text-destructive" accessibilityLiveRegion="polite">{error()}</Text>
              </View>
            </If>
          </View>
        )}
      </Window>
    </>
  );
}
