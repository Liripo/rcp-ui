import { t } from "nsh/i18n";
import { keymap, signal, Storage, View, type JSX } from "nsh";
import { ResizablePanel, ResizablePanelGroup } from "nsh/base";

const defaultTransferHeight = 208;
const minimumTransferHeight = 104;
const minimumFileHeight = 140;
const keyboardStep = 24;
const heightKey = "transferPanelHeight";
const handleLabel = () => t("panel.resizeSplit");

export function PanelSplit(props: { files: JSX.Element; transfers: JSX.Element }) {
  const transferHeight = signal(defaultTransferHeight);
  let changed = false;
  let measuredFiles = 0;
  let measuredTransfers = 0;

  void Storage.getItem(heightKey).then((saved) => {
    const height = Number(saved);
    if (!changed && Number.isFinite(height) && height >= minimumTransferHeight) {
      transferHeight.set(height);
    }
  }).catch(() => {});

  function resize(height: number) {
    if (!Number.isFinite(height) || height < minimumTransferHeight) return;
    changed = true;
    transferHeight.set(height);
    void Storage.setItem(heightKey, String(height)).catch(() => {});
  }

  function step(delta: number) {
    const maximum = measuredFiles + measuredTransfers - minimumFileHeight;
    if (maximum < minimumTransferHeight) return;
    const height = Math.min(maximum, Math.max(minimumTransferHeight, measuredTransfers + delta));
    if (height !== measuredTransfers) resize(height);
  }

  keymap.bind("alt+shift+up", () => step(keyboardStep), { when: "notEditing" });
  keymap.bind("alt+shift+down", () => step(-keyboardStep), { when: "notEditing" });

  return (
    <ResizablePanelGroup
      axis="vertical"
      class="min-h-0 flex-1"
      handleAccessibilityLabel={handleLabel()}
      handleClass="bg-border group-hover:bg-ring group-active:bg-ring"
      handleThumbClass="h-6 w-1 rounded-full bg-muted-foreground opacity-40 group-hover:opacity-75 group-active:opacity-100"
    >
      <ResizablePanel minSize={minimumFileHeight}>
        <View class="min-h-0 flex-1" testID="directory-panel"
          onLayout={({ bounds }) => { measuredFiles = bounds.size.height; }}>
          {props.files}
        </View>
      </ResizablePanel>
      <ResizablePanel minSize={minimumTransferHeight} size={transferHeight()} onResize={({ size }) => resize(size)}>
        <View class="min-h-0 flex-1" testID="transfer-panel"
          onLayout={({ bounds }) => { measuredTransfers = bounds.size.height; }}>
          {props.transfers}
        </View>
      </ResizablePanel>
    </ResizablePanelGroup>
  );
}
