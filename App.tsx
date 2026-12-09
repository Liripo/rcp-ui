import { t } from "nsh/i18n";
import { Clipboard, cleanup, effect, keymap, List, mount, platform, signal, Text, UrlScheme, View, type InputRef, type ViewRef } from "nsh";
import { TitleBar } from "nsh/base";
import { Application, Tray, Window } from "nsh/desktop";
import trayIcon from "./assets/rcp-ui-mark.svg";
import {
  Dialog,
  DialogContent,
  DialogFooter,
  DialogTitle,
} from "./src/ui/vendor/ui/dialog";
import { Input } from "./src/ui/vendor/ui/input";
import {
  Menu,
  MenuContent,
  MenuItem,
  MenuTrigger,
} from "./src/ui/vendor/ui/menu";
import {
  ContextMenu,
  ContextMenuContent,
  ContextMenuItem,
  ContextMenuTrigger,
} from "./src/ui/vendor/ui/context-menu";
import { Rex, type Entry } from "rcp-native";
import { childPath, createPanel, parentPath } from "./src/panel";
import { FilePropertiesDialog, type PropertiesTarget } from "./src/file-properties";
import { TransferQueue } from "./src/transfer-queue";
import { pending } from "./src/transfers";
import {
  ArrowDown,
  Button,
  colors,
  FileRow,
  Folder,
  FolderOpen,
  Globe,
  Icon,
  IconButton,
  RotateCcw,
  X,
} from "./src/ui/controls";
import { configureTypography } from "./src/ui/typography";
import { ChevronDown, Copy, File, Info, Search } from "./src/ui/vendor/ui/lib/icons";
import { tooltipBubble } from "./src/ui/tooltip";
import { PathBar } from "./src/ui/path-bar";
import { PanelSplit } from "./src/ui/panel-split";
import { Settings, shortcutLabel } from "./src/settings";
import { createAppearance } from "./src/appearance";
import { createCloseBehavior } from "./src/close-behavior";
import { createLanguage } from "./src/language";
import { ProjectCard } from "./src/project-card";

configureTypography();

function Panel(props: {
  panel: ReturnType<typeof createPanel>;
  appearance: ReturnType<typeof createAppearance>;
  language: ReturnType<typeof createLanguage>;
  closeBehavior: ReturnType<typeof createCloseBehavior>;
}) {
  const panel = props.panel;
  const dropping = signal(false);
  const contextMenu = signal<string | null>(null);
  const inspection = signal<PropertiesTarget | null>(null);
  const searchOpen = signal(false);
  const searchFocused = signal(false);
  let searchButton: ViewRef | undefined;
  let searchInput: InputRef | undefined;
  let focusedEntry = "";
  effect(() => {
    panel.directory();
    panel.searchQuery();
    focusedEntry = "";
    contextMenu.set(null);
  });
  const ready = () => !!panel.pane() && !!panel.directory() && !panel.loading();
  const path = () => panel.directory()?.path ?? "";
  const connection = () => panel.pane()?.server || (panel.pane() ? t("panel.localRex") : t("panel.disconnected"));
  const entries = panel.entries;
  const fileCommandsReady = () => ready() && !inspection() && !panel.renameTarget() && !panel.removeTarget()
    && !panel.transfers.conflict() && !contextMenu();
  const searchShortcut = "mod+f";
  keymap.bind(searchShortcut, openSearch);
  effect(() => {
    if (searchOpen() && searchFocused())
      cleanup(keymap.bind("escape", closeSearch, { when: "always", overFocused: true }));
  });
  keymap.bind("mod+a", () => { if (fileCommandsReady()) panel.selectAll(); }, { when: "notEditing" });
  keymap.bind("delete", () => {
    if (fileCommandsReady()) panel.beginRemove();
  }, { when: "notEditing" });
  keymap.bind("shift+f10", () => {
    if (!fileCommandsReady()) return;
    const entry = entries().find(item => item.name === focusedEntry) ?? panel.selected()[0];
    if (entry) openFileMenu(entry);
  }, { when: "notEditing" });
  const parent = () => {
    const current = path();
    if (!current) return null;
    const target = parentPath(current);
    const normalized = (value: string) => value.replaceAll("\\", "/").replace(/\/+$/, "");
    return normalized(current) === normalized(target) ? null : target;
  };
  const listStatus = () => {
    const directory = panel.directory();
    if (!directory) return "—";
    const searching = panel.searching();
    const count = panel.selected().length;
    const total = entries().length;
    const summary = searching
      ? (total === 1 ? t("panel.oneMatch") : t("panel.matchCount", { count: total }))
      : (total === 1 ? t("panel.oneItem") : t("panel.itemCount", { count: total }));
    const parts = [summary];
    if (count) parts.push(t("panel.selectedCount", { count }));
    if (panel.refreshing()) parts.push(t("panel.refreshing"));
    if (directory.truncated) parts.push(searching ? t("panel.searchTruncated") : t("panel.truncated"));
    return parts.join(" · ");
  };

  function openSearch() {
    if (!fileCommandsReady()) return;
    if (searchOpen()) searchInput?.focus();
    else searchOpen.set(true);
  }

  function closeSearch() {
    searchOpen.set(false);
    searchFocused.set(false);
    panel.search("");
    searchButton?.focus();
  }

  function inspect(entry: Entry) {
    const pane = panel.pane(), directory = panel.directory();
    if (pane && directory && ready()) inspection.set({ pane, directory: directory.path, entry });
  }

  function openFileMenu(entry: Entry) {
    if (!panel.isSelected(entry.name)) panel.select(entry);
    contextMenu.set(entry.name);
  }

  async function copyEntries(entry: Entry) {
    const selection = panel.isSelected(entry.name) ? panel.selected() : [entry];
    try {
      if (await Clipboard.writeText(selection.map(item => childPath(path(), item.name)).join("\n")) === "failed")
        panel.reportError(t("panel.copyPathError"));
    } catch (error) {
      panel.reportError(error);
    }
  }

  const parentHeader = (
    <If when={parent()}>
      {(target) => (
        <FileRow
          entry={{ name: "..", file: false, symlink: false, size: null }}
          accessibilityLabel={t("panel.parent")}
          selected={false}
          disabled={panel.refreshing()}
          select={panel.clearSelection}
          enter={() => panel.browse(target())}
        />
      )}
    </If>
  );
  const toolbar = (
    <>
      <TitleBar testID="main-title-bar" class="border-b border-border bg-background">
        <View class="min-w-0 flex-1 flex-row items-center justify-between gap-2 px-2">
          <View class="shrink-0" desktop={{ windowDrag: false }}>
            <ProjectCard />
          </View>
          <View class="min-w-0 shrink flex-row items-center gap-1">
            <View class="shrink-0">
              <Icon icon={Globe} size={13} tint={colors.mutedForeground} />
            </View>
            <Text class="min-w-0 shrink line-clamp-1 text-xs text-muted-foreground" tooltip={tooltipBubble(connection())}>
              {connection()}
            </Text>
            <View class="shrink-0" desktop={{ windowDrag: false }}>
              <Settings
                appearance={props.appearance}
                language={props.language}
                closeBehavior={props.closeBehavior}
                current={panel.shortcut()}
                readError={panel.shortcutReadError()}
                busy={panel.enabling()}
                shortcutMissing={panel.shortcutConfigured() === false}
                refreshShortcut={panel.readShortcut}
                applyShortcut={panel.saveShortcut}
                conflictPolicy={panel.transfers.policy()}
                applyConflictPolicy={panel.transfers.selectPolicy}
              />
            </View>
          </View>
        </View>
      </TitleBar>
      <View class="flex-row flex-wrap items-center gap-1 px-3 py-2">
        <Menu>
          <MenuTrigger>
            <Button
              size="sm"
              variant="ghost"
              disabled={!ready() || panel.picking()}
            >
              <View class="flex-row items-center gap-1">
                <Text class="text-xs text-foreground">{t("common.upload")}</Text>
                <Icon icon={ChevronDown} size={12} tint={colors.mutedForeground} />
              </View>
            </Button>
          </MenuTrigger>
          <MenuContent popupStyle={{ minWidth: 160 }}>
            <MenuItem accessibilityLabel={t("panel.uploadFiles")} onSelect={() => void panel.upload(false)}>
              <Icon icon={File} size={14} tint={colors.mutedForeground} />
              <Text class="text-sm text-foreground">{t("panel.uploadFiles")}</Text>
            </MenuItem>
            <MenuItem accessibilityLabel={t("panel.uploadFolders")} onSelect={() => void panel.upload(true)}>
              <Icon icon={Folder} size={14} tint={colors.mutedForeground} />
              <Text class="text-sm text-foreground">{t("panel.uploadFolders")}</Text>
            </MenuItem>
          </MenuContent>
        </Menu>
        <Button
          size="sm"
          variant="ghost"
          disabled={!ready() || !panel.selected().length || panel.picking()}
          onPress={() => void panel.download()}
        >
          {t("common.download")}
        </Button>
        <Button size="sm" variant="ghost" disabled={!panel.canRemove()} onPress={panel.beginRemove}>
          {t("common.delete")}
        </Button>
        <View class="flex-1" />
        <Button
          size="sm"
          variant="ghost"
          disabled={!panel.canSyncOnce()}
          tooltip={tooltipBubble(t("panel.syncHint"))}
          onPress={panel.syncOnce}
        >
          {t("panel.sync")}
        </Button>
        <Button
          size="sm"
          variant="ghost"
          selected={panel.following()}
          disabled={!panel.canToggleFollow()}
          tooltip={tooltipBubble(panel.following() ? t("panel.stopFollowingHint") : t("panel.followHint"))}
          onPress={panel.toggleFollow}
        >
          {panel.following() ? t("panel.stopFollowing") : t("panel.follow")}
        </Button>
        <IconButton
          ref={value => { searchButton = value; }}
          size="sm"
          icon={Search}
          expanded={searchOpen()}
          accessibilityLabel={t("panel.search")}
          tooltip={tooltipBubble(t("panel.searchTooltip", { shortcut: keymap.label(searchShortcut) }))}
          disabled={!searchOpen() && !ready()}
          onPress={() => searchOpen() ? closeSearch() : openSearch()}
        />
        <IconButton
          size="sm"
          icon={RotateCcw}
          accessibilityLabel={t("panel.refresh")}
          tooltip={tooltipBubble(t("panel.refresh"))}
          hoverStyle={{ backgroundColor: colors.accent, borderColor: colors.border }}
          activeStyle={{ backgroundColor: colors.muted, opacity: 0.75 }}
          disabled={!panel.pane() || panel.loading()}
          onPress={() => (ready() ? panel.browse(path()) : panel.retry())}
        />
      </View>
      <If when={searchOpen()}>
        <View class="flex-row items-center gap-1 px-3 pb-2">
          <View class="flex-1">
            <Input
              ref={value => { searchInput = value; }}
              accessibilityLabel={t("panel.searchName")}
              placeholder={t("panel.searchPlaceholder")}
              value={panel.searchQuery()}
              onChange={({ value }) => panel.search(value)}
              onFocus={() => searchFocused.set(true)}
              onBlur={() => searchFocused.set(false)}
              autoFocus
              selectTextOnFocus
            />
          </View>
          <IconButton size="sm" icon={X} accessibilityLabel={t("panel.closeSearch")}
            tooltip={tooltipBubble(t("panel.closeSearch"))} onPress={closeSearch} />
        </View>
      </If>
      <PathBar pane={panel.pane()} directory={panel.directory()} disabled={!ready()}
        browse={panel.browse} jump={panel.jump} />
      <If when={!!panel.notice()}>
        <View class="gap-1 px-4 py-2">
          <Text class="text-sm text-destructive">{panel.notice()}</Text>
          <If when={panel.browseFailed()}>
            <Button size="sm" variant="outline" onPress={panel.retry}>
              {t("common.retry")}
            </Button>
          </If>
        </View>
      </If>
    </>
  );
  const files = (
    <>
      <If
        when={panel.loading() && !panel.refreshing()}
        else={
          <If
            when={!!panel.directory()}
            else={
              <View class="flex-1 items-center justify-center gap-3 px-4">
                <Icon
                  icon={FolderOpen}
                  size={32}
                  tint={colors.mutedForeground}
                />
                <Text class="text-base text-foreground">
                  {panel.pane() ? t("panel.waiting") : t("panel.openFromRex")}
                </Text>
                <If when={panel.shortcutConfigured() ? panel.shortcut() : null}>
                  {(key) => (
                    <Text class="text-sm text-muted-foreground">
                      {t("panel.openShortcut", { shortcut: shortcutLabel(key()) })}
                    </Text>
                  )}
                </If>
                <If when={panel.shortcut() === null && !panel.pane()}>
                  <Text class="text-sm text-muted-foreground">{t("panel.openConfiguredShortcut")}</Text>
                </If>
                <If when={panel.shortcutConfigured() === false && !panel.pane()}>
                  <Text class="text-sm text-muted-foreground">{t("panel.shortcutSetupHint")}</Text>
                </If>
              </View>
            }
          >
            <View
              class={dropping() ? "flex-1 bg-accent" : "flex-1"}
              testID="file-list"
              onFileDragEnter={() => { if (ready() && !panel.picking()) dropping.set(true); }}
              onFileDragLeave={() => dropping.set(false)}
              onFileDrop={({ uris }) => {
                dropping.set(false);
                void panel.dropUploads(uris);
              }}
            >
              <If when={dropping()}>
                <Text class="line-clamp-1 px-4 py-2 text-sm text-accent-foreground" accessibilityLiveRegion="polite">
                  {t("panel.dropTarget", { path: path() })}
                </Text>
              </If>
              <List
                class="flex-1"
                each={entries()}
                keyExtractor={(e) => e.name}
                header={parentHeader}
                empty={() => (
                  <View class="p-4">
                    <Text class="text-sm text-muted-foreground">
                      {panel.searching() ? t("panel.noMatches") : t("panel.empty")}
                    </Text>
                  </View>
                )}
              >
                {(item) => (
                  <ContextMenu
                    open={ready() && contextMenu() === item().name}
                    onOpenChange={({ open }) => {
                      if (open && ready()) openFileMenu(item());
                      else if (contextMenu() === item().name) {
                        contextMenu.set(null);
                      }
                    }}
                  >
                    <ContextMenuTrigger>
                      <FileRow
                        entry={item()}
                        selected={panel.isSelected(item().name)}
                        disabled={panel.refreshing()}
                        select={({ modifiers }) => panel.select(item(), modifiers)}
                        enter={() => panel.enter(item())}
                        focus={() => { focusedEntry = item().name; }}
                        blur={() => { if (focusedEntry === item().name) focusedEntry = ""; }}
                      />
                    </ContextMenuTrigger>
                    <ContextMenuContent popupStyle={{ minWidth: 144 }}>
                      <ContextMenuItem
                        testID="download-entry"
                        accessibilityLabel={panel.selected().length > 1 ? t("panel.downloadSelected") : t("common.download")}
                        disabled={panel.picking()}
                        onSelect={() => void panel.download(item())}
                      >
                        <Icon icon={ArrowDown} size={14} tint={colors.mutedForeground} />
                        <Text class="text-sm text-foreground">
                          {panel.selected().length > 1 ? t("panel.downloadMany", { count: panel.selected().length }) : t("common.download")}
                        </Text>
                      </ContextMenuItem>
                      <ContextMenuItem accessibilityLabel={t("panel.copyPath")} onSelect={() => void copyEntries(item())}>
                        <Icon icon={Copy} size={14} tint={colors.mutedForeground} />
                        <Text class="text-sm text-foreground">{t("panel.copyPath")}</Text>
                      </ContextMenuItem>
                      <ContextMenuItem accessibilityLabel={t("panel.properties")} disabled={panel.selected().length > 1}
                        onSelect={() => inspect(item())}>
                        <Icon icon={Info} size={14} tint={colors.mutedForeground} />
                        <Text class="text-sm text-foreground">{t("panel.properties")}</Text>
                      </ContextMenuItem>
                      <ContextMenuItem
                        accessibilityLabel={t("panel.rename")}
                        disabled={panel.selected().length > 1 || panel.picking() || panel.transfers.jobs().some(pending)}
                        onSelect={() => panel.beginRename(item())}
                      >
                        <Icon icon={File} size={14} tint={colors.mutedForeground} />
                        <Text class="text-sm text-foreground">{t("panel.rename")}</Text>
                      </ContextMenuItem>
                      <ContextMenuItem
                        accessibilityLabel={t("panel.deleteSelected")}
                        disabled={!panel.canRemove()}
                        onSelect={panel.beginRemove}
                      >
                        <Icon icon={X} size={14} tint={colors.mutedForeground} />
                        <Text class="text-sm text-destructive">
                          {panel.selected().length > 1 ? t("panel.deleteMany", { count: panel.selected().length }) : t("common.delete")}
                        </Text>
                      </ContextMenuItem>
                    </ContextMenuContent>
                  </ContextMenu>
                )}
              </List>
            </View>
          </If>
        }
      >
        <View class="flex-1 items-center justify-center">
          <Text class="text-sm text-muted-foreground">{t("panel.loading")}</Text>
        </View>
      </If>
      <View class="border-t border-border px-4 py-1">
        <Text class="text-xs text-muted-foreground" accessibilityLiveRegion="polite">{listStatus()}</Text>
      </View>
    </>
  );
  return (
    <View class="flex-1 bg-background">
      {toolbar}
      <PanelSplit files={files} transfers={<TransferQueue queue={panel.transfers} downloads={panel.downloads()} />} />
      <FilePropertiesDialog target={inspection()} onClose={() => inspection.set(null)} />
      <If when={panel.removeTarget()}>
        {(target) => (
          <Dialog open onOpenChange={({ open }) => { if (!open) panel.cancelRemove(); }}>
            <DialogContent
              accessibilityLabel={t("panel.confirmDelete")}
              role="alertdialog"
              closeOnEscape={!panel.removing()}
              closeOnBackdropPress={false}
            >
              <DialogTitle>{target().names.length === 1
                ? t("panel.deleteSingleTitle")
                : t("panel.deleteTitle", { count: target().names.length })}</DialogTitle>
              <Text class="text-sm text-muted-foreground">{target().directory}</Text>
              <Text class="line-clamp-3 text-sm text-foreground">{target().names.join("、")}</Text>
              <Text class="text-sm text-muted-foreground">{t("panel.deleteWarning")}</Text>
              <DialogFooter>
                <Button size="sm" variant="outline" disabled={panel.removing()} onPress={panel.cancelRemove}>{t("common.cancel")}</Button>
                <Button size="sm" variant="destructive" busy={panel.removing()}
                  accessibilityLabel={t("panel.confirmDeleteSelected")} onPress={() => void panel.confirmRemove()}>
                  {t("common.delete")}
                </Button>
              </DialogFooter>
            </DialogContent>
          </Dialog>
        )}
      </If>
      <If when={!!panel.renameTarget()}>
        <Dialog
          open
          onOpenChange={({ open }) => {
            if (!open) panel.cancelRename();
          }}
        >
          <DialogContent
            accessibilityLabel={t("panel.rename")}
            animation="none"
            closeOnEscape={!panel.renaming()}
            closeOnBackdropPress={false}
          >
            <DialogTitle>{t("panel.rename")}</DialogTitle>
            <Input
              accessibilityLabel={t("panel.newName")}
              value={panel.renameName()}
              onChange={({ value }) => panel.renameName.set(value)}
              onSubmit={() => void panel.confirmRename()}
              readonly={panel.renaming()}
              autoFocus
              selectTextOnFocus
              invalid={!!panel.renameError()}
            />
            <If when={!!panel.renameError()}>
              <Text class="text-sm text-destructive">{panel.renameError()}</Text>
            </If>
            <DialogFooter>
              <Button
                variant="outline"
                disabled={panel.renaming()}
                onPress={panel.cancelRename}
              >
                {t("common.cancel")}
              </Button>
              <Button
                busy={panel.renaming()}
                disabled={!panel.renameName()}
                onPress={() => void panel.confirmRename()}
              >
                {t("common.save")}
              </Button>
            </DialogFooter>
          </DialogContent>
        </Dialog>
      </If>
    </View>
  );
}

mount(() => {
  const language = createLanguage();
  const panel = createPanel();
  const appearance = createAppearance();
  const closeBehavior = createCloseBehavior();
  const development = Rex.isDevelopment();
  Application.setQuitMode("explicit");
  function showMain() {
    Rex.setDockIconVisible(true);
    Window.get("main")?.focus();
    if (platform.os === "windows") void Rex.activateMainWindow().catch(() => {});
  }
  function quitApp() {
    Window.get("settings")?.close();
    Window.get("main")?.close();
    Tray.set(null);
    Application.quit();
  }

  async function closeMain() {
    await closeBehavior.loaded;
    if (closeBehavior.mode() === "quit") {
      quitApp();
      return;
    }
    Window.get("settings")?.close();
    Window.get("main")?.hide();
    Rex.setDockIconVisible(false);
  }

  effect(() => {
    Tray.set(closeBehavior.ready() && closeBehavior.mode() === "tray" ? {
      icon: trayIcon,
      tooltip: "RCP UI",
      menu: [
        { label: t("panel.openPanel"), onSelect: showMain },
        { label: t("settings.quit"), onSelect: quitApp },
      ],
    } : null);
  });

  const openLink = (url: string) => {
    showMain();
    void appearance.refresh();
    panel.open(url);
  };
  const stopOpen = UrlScheme.on("open", ({ url }) => openLink(url));
  const stopReopen = Application.on("reopen", showMain);
  const stopQuitRequest = Application.on("quitRequest", quitApp);
  const timer = development
    ? setInterval(() => {
        const url = Rex.developmentLink();
        if (url) openLink(url);
      }, 50)
    : undefined;
  const stopQuit = Application.on("quit", () => {
    clearInterval(timer);
    Rex.closeDevelopment();
    return Rex.disconnect();
  });
  cleanup(() => {
    clearInterval(timer);
    stopOpen();
    stopReopen();
    stopQuitRequest();
    stopQuit();
  });
  return (
    <Window
      id="main"
      title="RCP UI"
      titleBar={{ style: "hidden", height: 36 }}
      defaultSize={{ width: 500, height: 620 }}
      minSize={{ width: 332, height: 440 }}
      restoreBounds
      closeOnPress={false}
      onClosePress={() => void closeMain()}
      onFocusChange={({ focused }) => { if (focused) void appearance.refresh(); }}
    >
      {() => <Panel panel={panel} appearance={appearance} language={language} closeBehavior={closeBehavior} />}
    </Window>
  );
});
