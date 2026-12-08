import { t } from "nsh/i18n";
import { cleanup, locale, signal, Text, View } from "nsh";
import { Rex, type Entry, type FileProperties, type Pane } from "rcp-native";
import { Button } from "./ui/controls";
import { fileSize } from "./ui/file-size";
import { Dialog, DialogContent, DialogFooter, DialogTitle } from "./ui/vendor/ui/dialog";

export type PropertiesTarget = {
  pane: Pane;
  directory: string;
  entry: Entry;
};

const message = (error: unknown) => error instanceof Error ? error.message : String(error);

function fileKind(kind: string) {
  switch (kind) {
    case "file": return t("fileTypes.file");
    case "folder": return t("fileTypes.folder");
    case "symlink": return t("fileTypes.symlink");
    case "special": return t("fileTypes.special");
    default: return kind;
  }
}

function PropertyRows(props: { value: FileProperties }) {
  const rows = () => [
    { key: "properties.kind", value: fileKind(props.value.kind) },
    { key: "properties.size", value: props.value.size == null ? null : fileSize(props.value.size) },
    { key: "properties.modified", value: props.value.modified == null ? null : new Date(props.value.modified * 1000).toLocaleString(locale()) },
    { key: "properties.permissions", value: props.value.permissions },
    { key: "properties.owner", value: props.value.uid },
    { key: "properties.group", value: props.value.gid },
    { key: "properties.link", value: props.value.linkTarget },
  ] as const;

  return (
    <View class="gap-2" selectable>
      <Each of={rows().filter(row => row.value != null)} key={(row) => row.key}>
        {(row) => (
          <View class="flex-row gap-3">
            <Text class="w-24 text-sm text-muted-foreground">{t(row().key)}</Text>
            <Text class="flex-1 text-sm text-foreground">{String(row().value ?? "")}</Text>
          </View>
        )}
      </Each>
    </View>
  );
}

type ReadState =
  | { kind: "loading" }
  | { kind: "error"; detail: string }
  | { kind: "properties"; value: FileProperties };

function PropertiesDialog(props: { target: PropertiesTarget; onClose: () => void }) {
  const { pane, directory, entry } = props.target;
  const state = signal<ReadState>({ kind: "loading" });
  const failure = () => {
    const value = state();
    return value.kind === "error" ? value.detail : null;
  };
  const properties = () => {
    const value = state();
    return value.kind === "properties" ? value.value : null;
  };
  let disposed = false;

  cleanup(() => { disposed = true; });

  async function load() {
    state.set({ kind: "loading" });
    try {
      const value = await Rex.fileProperties(pane, directory, entry);
      if (!disposed) state.set({ kind: "properties", value });
    } catch (error) {
      if (!disposed) state.set({ kind: "error", detail: message(error) });
    }
  }

  void load();

  return (
    <Dialog open onOpenChange={({ open }) => { if (!open) props.onClose(); }}>
      <DialogContent accessibilityLabel={t("panel.properties")}>
        <DialogTitle>{t("panel.properties")}</DialogTitle>
        <Text class="text-sm text-muted-foreground">{entry.name}</Text>
        <If when={state().kind === "loading"}>
          <Text class="text-sm text-muted-foreground">{t("properties.loading")}</Text>
        </If>
        <If when={failure()}>
          {(detail) => <Text class="text-sm text-destructive">{detail()}</Text>}
        </If>
        <If when={properties()}>
          {(value) => <PropertyRows value={value()} />}
        </If>
        <DialogFooter>
          <If when={state().kind === "error"}>
            <Button size="sm" variant="ghost" onPress={() => void load()}>{t("common.retry")}</Button>
          </If>
          <Button size="sm" variant="outline" onPress={props.onClose}>{t("common.close")}</Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

export function FilePropertiesDialog(props: { target: PropertiesTarget | null; onClose: () => void }) {
  return (
    <Each of={props.target ? [props.target] : []}>
      {(target) => <PropertiesDialog target={target()} onClose={props.onClose} />}
    </Each>
  );
}
