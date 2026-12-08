import { harnessSupplyChoice } from "@chapchoo/web-core/conversation-types";
import {
  Alert,
  Button,
  Collapse,
  Group,
  Radio,
  Stack,
  Text,
  TextInput,
} from "@mantine/core";
import type { SupplyChoice, SupplyProps } from "../supplyTypes";
import type { ReactElement } from "react";

function choiceLabel(choice: SupplyChoice, copy: SupplyProps["copy"]): string {
  return choice.type === "managed"
    ? copy.managed
    : (choice.path ?? copy.existing);
}
export function Supply({
  opened,
  onToggle,
  ...props
}: SupplyProps): ReactElement {
  return (
    <Stack gap="sm" mt="md">
      <Button
        variant="default"
        fullWidth
        aria-expanded={opened}
        onClick={onToggle}
      >
        {props.copy.title}
      </Button>
      <Collapse expanded={opened}>
        <SupplyContent {...props} />
      </Collapse>
    </Stack>
  );
}

export function SupplyContent({
  copy,
  state,
  observation,
  onMode,
  onPath,
  onSave,
  onRead,
}: Omit<SupplyProps, "opened" | "onToggle">): ReactElement {
  const ready = state.type === "ready" ? state : null;
  const locked = !ready?.writable || ready.submission === "saving";
  const changed =
    ready?.applied &&
    (ready.saved.choice.type !== ready.applied.type ||
      (onPath &&
        ready.saved.choice.type === "existing" &&
        ready.applied.type === "existing" &&
        ready.saved.choice.path !== ready.applied.path));
  return (
    <Stack gap="md" role="region" aria-label={copy.title}>
      {observation?.preparation ? (
        <section aria-label={copy.preparation}>
          <Text size="sm" fw={600}>
            {copy.preparation}
          </Text>
          <Text>
            {
              copy[
                observation.preparation.freshness === "current"
                  ? "current"
                  : "cached"
              ]
            }
          </Text>
          <Text size="sm" style={{ overflowWrap: "anywhere" }}>
            Node {observation.preparation.node} · ACP{" "}
            {observation.preparation.adapter} · Codex{" "}
            {observation.preparation.codex}
          </Text>
        </section>
      ) : null}
      {observation?.appliedAuthenticationId ? (
        <section aria-label={copy.authentication}>
          <Text size="sm" fw={600}>
            {copy.authentication}
          </Text>
          <Text>
            {observation.appliedAuthenticationId ===
            observation.savedAuthenticationId
              ? copy.authenticationMatches
              : copy.authenticationDiffers}
          </Text>
        </section>
      ) : null}
      {state.type === "loading" ? (
        <Text role="status">{copy.loading}</Text>
      ) : state.type === "error" ? (
        <Group role="alert">
          <Text>{copy.error}</Text>
          <Button variant="subtle" onClick={onRead}>
            {copy.read}
          </Button>
        </Group>
      ) : (
        <>
          <section aria-label={copy.saved}>
            <Text size="sm" fw={600}>
              {copy.saved}
            </Text>
            <Text style={{ overflowWrap: "anywhere", whiteSpace: "pre-wrap" }}>
              {choiceLabel(state.saved.choice, copy)}
            </Text>
          </section>
          {state.applied ? (
            <section aria-label={copy.applied}>
              <Text size="sm" fw={600}>
                {copy.applied}
              </Text>
              <Text
                style={{ overflowWrap: "anywhere", whiteSpace: "pre-wrap" }}
              >
                {choiceLabel(state.applied, copy)}
              </Text>
            </section>
          ) : null}
          {changed ? (
            <Alert color="blue">{copy.nextStart}</Alert>
          ) : (
            <Text size="sm" c="dimmed">
              {copy.nextStart}
            </Text>
          )}
          <Radio.Group
            label={copy.title}
            value={state.draft.type}
            onChange={onMode}
          >
            <Stack gap="xs" mt="xs">
              <Radio value="managed" label={copy.managed} disabled={locked} />
              <Radio value="existing" label={copy.existing} disabled={locked} />
            </Stack>
          </Radio.Group>
          {state.draft.type === "existing" && onPath ? (
            <TextInput
              label={copy.path}
              value={state.draft.path ?? ""}
              error={
                state.draft.path &&
                !harnessSupplyChoice.safeParse(state.draft).success
                  ? copy.invalidPath
                  : void 0
              }
              onChange={(event) => onPath(event.currentTarget.value)}
              disabled={locked}
              autoComplete="off"
              spellCheck={false}
            />
          ) : null}
          <Group>
            <Button
              onClick={onSave}
              disabled={!state.saveable || locked}
              loading={state.submission === "saving"}
            >
              {copy.save}
            </Button>
            <Button
              variant="subtle"
              onClick={onRead}
              disabled={state.submission === "saving"}
            >
              {copy.read}
            </Button>
          </Group>
          {state.stale ? <Text role="alert">{copy.error}</Text> : null}
          {state.submission === "saved" ? (
            <Text role="status">{copy.savedNotice}</Text>
          ) : state.saveError ? (
            <Text c="red" role="alert">
              {state.saveError}
            </Text>
          ) : null}
        </>
      )}
    </Stack>
  );
}
