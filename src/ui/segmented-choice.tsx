import { Text, View } from "nsh";
import { Radio, RadioGroup } from "nsh/base";

export function SegmentedChoice<T extends string>(props: {
  label: string;
  options: readonly { value: T; label: string }[];
  value: T;
  disabled: boolean;
  change: (value: T) => void;
}) {
  return (
    <RadioGroup
      axis="horizontal"
      accessibilityLabel={props.label}
      class="flex-row gap-0.5 rounded-md border border-border bg-muted p-0.5"
    >
      <Each of={props.options} key={option => option.value}>
        {option => (
          <Radio
            accessibilityLabel={option().label}
            checked={props.value === option().value}
            disabled={props.disabled}
            class="min-h-7 min-w-0 flex-1 flex-row items-center justify-center gap-1 rounded-sm border border-transparent px-1 checked:border-border checked:bg-background hover:bg-accent active:opacity-75 focus-visible:border-ring disabled:opacity-50"
            onChange={() => props.change(option().value)}
          >
            <View class="size-2.5 shrink-0 items-center justify-center rounded-full border border-muted-foreground" accessible={false}>
              <If when={props.value === option().value}>
                <View class="size-1 rounded-full bg-foreground" />
              </If>
            </View>
            <Text class="text-xs text-foreground">{option().label}</Text>
          </Radio>
        )}
      </Each>
    </RadioGroup>
  );
}
