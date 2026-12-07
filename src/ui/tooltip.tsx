import { Text } from "nsh";
import { colors, surface } from "./vendor/theme";
import { TooltipContent } from "./vendor/ui/tooltip";

export function tooltipBubble(label: string) {
  return (
    <TooltipContent
      testID="hover-tooltip"
      style={{
        backgroundColor: colors.popover,
        borderColor: colors.border,
        borderWidth: 1,
        boxShadow: surface("overlay").style.boxShadow,
      }}
    >
      <Text class="text-xs text-foreground">{label}</Text>
    </TooltipContent>
  );
}
