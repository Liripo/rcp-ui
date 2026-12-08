import { appInfo, Image, Text, View, type ViewRef } from "nsh";
import { Link, Popover } from "nsh/base";
import { t } from "nsh/i18n";
import logo from "../assets/rcp-ui-mark.svg";
import { colors, Icon, IconButton } from "./ui/controls";
import { tooltipBubble } from "./ui/tooltip";
import { ExternalLink } from "./ui/vendor/ui/lib/icons";
import { popInStyles, popupSurface } from "./ui/vendor/ui/lib/popup";

export function ProjectCard() {
  const version = appInfo().version;
  const entrance = () => popInStyles();
  let repository: ViewRef | undefined;

  return (
    <Popover
      align="start"
      offset={6}
      margin={8}
      popupStyle={[popupSurface(), entrance().style]}
      popupStartingStyle={entrance().starting}
      onOpen={() => repository?.focus()}
      trigger={
        <IconButton accessibilityLabel={t("project.open")} tooltip={tooltipBubble(t("project.open"))}>
          <Image src={logo} class="size-5" accessible={false} style={{ pointerEvents: "none" }} />
        </IconButton>
      }
    >
      <View class="w-56 gap-2 p-2">
        <View class="flex-row items-baseline justify-between gap-2">
          <Text class="text-sm text-popover-foreground">RCP UI</Text>
          {version && <Text class="text-xs text-muted-foreground">v{version}</Text>}
        </View>
        <Text class="text-xs text-muted-foreground">{t("project.description")}</Text>
        <Link
          href="https://github.com/Liripo/rcp-ui"
          ref={ref => { repository = ref; }}
          class="flex-row items-center justify-between rounded-md border border-transparent px-2 py-1.5 hover:bg-accent focus-visible:border-ring"
        >
          <Text class="text-sm text-popover-foreground">GitHub</Text>
          <Icon icon={ExternalLink} size={13} tint={colors.mutedForeground} />
        </Link>
      </View>
    </Popover>
  );
}
