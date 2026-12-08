import { t } from "nsh/i18n";
import { List, signal, Text, View } from "nsh";
import { childPath } from "./panel";
import { pending, type ActiveTransfer, type Job, type createTransferQueue } from "./transfers";
import { Button, colors, FileGlyph, Folder, Icon, IconButton, RotateCcw, X } from "./ui/controls";
import { Info } from "./ui/vendor/ui/lib/icons";
import { Dialog, DialogContent, DialogFooter, DialogTitle } from "./ui/vendor/ui/dialog";
import { tooltipBubble } from "./ui/tooltip";

type Queue = ReturnType<typeof createTransferQueue>;

function host(job: Job) {
  return job.request.pane.server || t("panel.localRex");
}

function transferStatus(job: Job, active: ActiveTransfer | null) {
  if (active?.id !== job.id) return t(`transfer.state.${job.state}`);
  switch (active.phase) {
    case "paused": return t("transfer.paused");
    case "pausing": return t("transfer.pausing");
    case "cancelling": return t("transfer.cancelling");
    case "committing": return t("transfer.committing");
    default: return t(`transfer.state.${job.state}`);
  }
}

function activelyControlled(id: number, active: ActiveTransfer | null) {
  return active?.id === id
    && (active.phase === "running" || active.phase === "pausing" || active.phase === "paused");
}

function TransferRow(props: { job: Job; queue: Queue; details: () => void }) {
  const canControl = () => activelyControlled(props.job.id, props.queue.active());
  const resumable = () => {
    const phase = props.queue.active()?.phase;
    return phase === "paused" || phase === "pausing";
  };
  return (
    <View class="flex-row items-center gap-2 px-4 py-1">
      <FileGlyph name={props.job.request.name} file={!props.job.request.folder} />
      <View class="flex-1">
        <Text class="line-clamp-1 text-sm text-foreground" tooltip={tooltipBubble(props.job.request.name)}>
          {props.job.request.name}
        </Text>
        <Text class="line-clamp-1 text-xs text-muted-foreground"
          tooltip={tooltipBubble(props.job.detail || host(props.job))}>
          {props.job.detail || `${props.job.request.upload ? t("common.upload") : t("common.download")} · ${host(props.job)}`}
        </Text>
      </View>
      <Text class={props.job.state === "failed" ? "text-xs text-destructive" : "text-xs text-muted-foreground"}>
        {transferStatus(props.job, props.queue.active())}
      </Text>
      <If when={canControl()}>
        <Button size="sm" variant="ghost"
          accessibilityLabel={t(resumable() ? "transfer.resumeItem" : "transfer.pauseItem", { name: props.job.request.name })}
          onPress={() => void props.queue.togglePause(props.job.id)}>
          {resumable() ? t("transfer.resume") : t("transfer.pause")}
        </Button>
      </If>
      <If when={canControl() || props.job.state === "queued" || props.job.state === "confirming"
        || (props.job.state === "running" && props.queue.canCancelBatchItem(props.job.id))}>
        <IconButton size="sm" icon={X} accessibilityLabel={t("transfer.cancelItem", { name: props.job.request.name })}
          tooltip={tooltipBubble(t("transfer.cancel"))} onPress={() => void props.queue.cancel(props.job.id)} />
      </If>
      <If when={props.job.state === "failed"}>
        <IconButton size="sm" icon={RotateCcw} accessibilityLabel={t("transfer.retryItem", { name: props.job.request.name })}
          tooltip={tooltipBubble(t("transfer.retry"))} onPress={() => props.queue.retry(props.job.id)} />
      </If>
      <IconButton size="sm" icon={Info} accessibilityLabel={t("transfer.detailsItem", { name: props.job.request.name })}
        tooltip={tooltipBubble(t("transfer.details"))} onPress={props.details} />
    </View>
  );
}

export function TransferQueue(props: { queue: Queue; downloads: string }) {
  const detailsId = signal<number | null>(null);
  const details = () => props.queue.jobs().find(job => job.id === detailsId());
  return (
    <>
      <View class="shrink-0 flex-row items-center border-b border-border bg-muted px-4 py-1">
        <Text class="flex-1 text-sm text-foreground">{t("transfer.title")}</Text>
        <Text class="text-xs text-muted-foreground">{props.queue.jobs().length}</Text>
        <IconButton
          size="sm" icon={X} accessibilityLabel={t("transfer.clear")} tooltip={tooltipBubble(t("transfer.clear"))}
          disabled={!props.queue.jobs().some(job => !pending(job))}
          onPress={props.queue.clearFinished}
        />
      </View>
      <List
        class="min-h-0 flex-1"
        each={props.queue.jobs()}
        keyExtractor={job => String(job.id)}
        empty={() => (
          <View class="px-4 py-3"><Text class="text-xs text-muted-foreground">{t("transfer.empty")}</Text></View>
        )}
      >
        {(job) => <TransferRow job={job()} queue={props.queue} details={() => detailsId.set(job().id)} />}
      </List>
      <View class="shrink-0 flex-row items-center gap-2 border-t border-border px-3 py-1">
        <Icon icon={Folder} size={14} tint={colors.mutedForeground} />
        <Text class="line-clamp-1 flex-1 text-xs text-muted-foreground">
          {props.downloads || t("transfer.downloadDirectory")}
        </Text>
      </View>
      <If when={details()}>
        {(job) => (
          <Dialog open onOpenChange={({ open }) => { if (!open) detailsId.set(null); }}>
            <DialogContent accessibilityLabel={t("transfer.details")}>
              <DialogTitle>{t("transfer.details")}</DialogTitle>
              <View class="gap-2" selectable>
                <Text class="text-sm text-foreground">
                  {`${job().request.upload ? t("common.upload") : t("common.download")} · ${transferStatus(job(), props.queue.active())}`}
                </Text>
                <Text class="text-sm text-foreground">
                  {`${host(job())}\n${childPath(job().request.directory, job().request.name)}`}
                </Text>
                <If when={job().destination ?? job().request.local}>
                  {(path) => (
                    <Text class="text-sm text-foreground">{t("transfer.localPath", { path: path() })}</Text>
                  )}
                </If>
                <If when={job().detail}>
                  {(detail) => <Text class="text-sm text-muted-foreground">{detail()}</Text>}
                </If>
              </View>
              <DialogFooter>
                <Button size="sm" variant="outline" onPress={() => detailsId.set(null)}>{t("common.close")}</Button>
              </DialogFooter>
            </DialogContent>
          </Dialog>
        )}
      </If>
      <If when={props.queue.conflict()}>
        {(conflict) => (
          <Dialog open onOpenChange={({ open }) => { if (!open) props.queue.resolveConflict("skip"); }}>
            <DialogContent accessibilityLabel={t("transfer.conflict")} closeOnBackdropPress={false}>
              <DialogTitle>{t("transfer.destinationExists")}</DialogTitle>
              <View class="gap-2" selectable>
                <Text class="text-sm text-foreground">{conflict().job.request.name}</Text>
                <Text class="text-xs text-muted-foreground">
                  {conflict().job.request.upload
                    ? `${host(conflict().job)} · ${childPath(conflict().job.request.directory, conflict().job.request.name)}`
                    : conflict().job.request.local}
                </Text>
                <If when={conflict().overwrite && conflict().job.request.folder}>
                  <Text class="text-sm text-muted-foreground">{t("transfer.overwriteFolders")}</Text>
                </If>
                <If when={!conflict().overwrite}>
                  <Text class="text-sm text-muted-foreground">{t("transfer.cannotOverwrite")}</Text>
                </If>
              </View>
              <DialogFooter style={{ flexWrap: "wrap" }}>
                <Button size="sm" variant="outline" onPress={() => props.queue.resolveConflict("skip")}>{t("transfer.skip")}</Button>
                <If when={!conflict().job.request.upload}>
                  <Button size="sm" variant="outline" onPress={() => props.queue.resolveConflict("rename")}>{t("transfer.keepBoth")}</Button>
                </If>
                <If when={conflict().overwrite}>
                  <Button size="sm" variant="destructive" onPress={() => props.queue.resolveConflict("overwrite")}>{t("transfer.overwrite")}</Button>
                </If>
                <If when={conflict().overwrite && conflict().moreInBatch}>
                  <Button size="sm" variant="outline" onPress={() => props.queue.resolveConflict("overwrite-batch")}>
                    {t("transfer.overwriteBatch")}
                  </Button>
                </If>
              </DialogFooter>
            </DialogContent>
          </Dialog>
        )}
      </If>
    </>
  );
}
