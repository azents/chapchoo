import { InteractiveSurface } from "@chapchoo/ui/InteractiveSurface";
import { NavigationIcon } from "@chapchoo/ui/NavigationIcon";
import { ProviderIcon } from "@chapchoo/ui/ProviderIcon";
import { Box, Stack, Stepper, Text, Title } from "@mantine/core";
import classes from "./ProfilePresentation.module.css";
import type { ReactElement, ReactNode } from "react";

export function AgentSetupHeader({
  back,
  steps,
  step,
  title,
  hint,
  children,
}: {
  back: ReactNode;
  steps: [string, string, string];
  step: 0 | 1 | 2;
  title: string;
  hint: string;
  children?: ReactNode;
}): ReactElement {
  return (
    <Box
      className={[
        classes.creationHeader,
        step === 1 ? classes.authenticationHeader : "",
      ].join(" ")}
    >
      {back}
      <Stepper
        active={step}
        size="xs"
        mt="xl"
        mb="xl"
        allowNextStepsSelect={false}
      >
        {steps.map((label) => (
          <Stepper.Step key={label} label={label} />
        ))}
      </Stepper>
      <Title order={1} className={classes.creationTitle}>
        {title}
      </Title>
      <Text c="dimmed" mt="sm">
        {hint}
      </Text>
      {children}
    </Box>
  );
}

export function AgentEnvironmentChoices({
  label,
  items,
  selected,
  disabled,
  onSelect,
}: {
  label: string;
  items: readonly {
    id: string;
    name: string;
    kind: "mac" | "kubernetes" | "docker";
    title?: string;
  }[];
  selected: string | null;
  disabled: boolean;
  onSelect: (id: string) => void;
}): ReactElement {
  return (
    <Box
      role="radiogroup"
      aria-label={label}
      className={classes.environmentCards}
    >
      {items.map((item) => (
        <InteractiveSurface
          key={item.id}
          role="radio"
          aria-label={item.name}
          aria-checked={selected === item.id}
          disabled={disabled}
          className={classes.environmentCard}
          data-selected={selected === item.id || void 0}
          onClick={() => onSelect(item.id)}
        >
          <Box className={classes.environmentMark}>
            {item.kind === "mac" ? (
              <NavigationIcon name="monitor" />
            ) : (
              <ProviderIcon kind={item.kind} size={24} />
            )}
          </Box>
          <Stack component="span" gap="xs">
            <Text component="span" fw={600}>
              {item.title ??
                (item.kind === "kubernetes" ? "Kubernetes" : "Docker")}
            </Text>
            <Text component="span" size="sm" c="dimmed">
              {item.name}
            </Text>
          </Stack>
        </InteractiveSurface>
      ))}
    </Box>
  );
}
