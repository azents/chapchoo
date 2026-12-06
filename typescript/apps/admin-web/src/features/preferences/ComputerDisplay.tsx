"use client";

import { Button, Fieldset, Group, Stack, Text, TextInput } from "@mantine/core";
import { useTranslations } from "next-intl";
import { useState } from "react";
import { trpc } from "@/shared/rpc/client";

type Draft = { revision: bigint; milliseconds: string };

export function ComputerDisplay() {
  const text = useTranslations("AdminComputerDisplay");
  const current = trpc.computerDisplay.read.useQuery(void 0, { retry: false });
  const utils = trpc.useUtils();
  const [draft, setDraft] = useState<Draft>();
  const save = trpc.computerDisplay.update.useMutation({
    retry: false,
    async onSuccess(next) {
      await utils.computerDisplay.read.cancel();
      utils.computerDisplay.read.setData(void 0, next);
      setDraft(void 0);
    },
  });
  const value = current.data;
  const stale = draft !== void 0 && draft.revision !== value?.revision;
  const needsReload = stale || save.isError || current.isError;
  const locked =
    !value?.writable || save.isPending || current.isFetching || needsReload;
  const milliseconds =
    draft && /^[1-9][0-9]{0,18}$/u.test(draft.milliseconds)
      ? BigInt(draft.milliseconds)
      : 0n;

  function submit(
    edit: { action: "set"; milliseconds: bigint } | { action: "clear" },
  ) {
    if (!value || locked) {
      return;
    }
    save.mutate({ expectedRevision: draft?.revision ?? value.revision, edit });
  }

  return (
    <Fieldset legend={text("title")}>
      {value ? (
        <Stack gap="sm">
          <TextInput
            label={text("delay")}
            description={value.environmentVariable}
            value={draft?.milliseconds ?? value.startDelayMs.toString()}
            inputMode="numeric"
            disabled={locked}
            onChange={(event) =>
              setDraft({
                revision: draft?.revision ?? value.revision,
                milliseconds: event.currentTarget.value,
              })
            }
          />
          <Group>
            <Button
              disabled={
                locked ||
                !draft ||
                milliseconds === 0n ||
                milliseconds > 9_223_372_036_854_775_807n
              }
              loading={save.isPending}
              onClick={() => submit({ action: "set", milliseconds })}
            >
              {text("save")}
            </Button>
            {value.writable && value.savedAtMs !== void 0 ? (
              <Button
                variant="subtle"
                disabled={locked}
                onClick={() => submit({ action: "clear" })}
              >
                {text("clear")}
              </Button>
            ) : null}
            {needsReload ? (
              <Button
                variant="subtle"
                disabled={save.isPending || current.isFetching}
                onClick={() => {
                  void current.refetch().then((result) => {
                    if (result.isSuccess) {
                      setDraft(void 0);
                      save.reset();
                    }
                  });
                }}
              >
                {text("reload")}
              </Button>
            ) : null}
          </Group>
          {needsReload ? (
            <Text role="alert" size="sm">
              {text("saveError")}
            </Text>
          ) : null}
        </Stack>
      ) : current.isError ? (
        <Button variant="subtle" onClick={() => void current.refetch()}>
          {text("reload")}
        </Button>
      ) : (
        <Text role="status" size="sm">
          {text("loading")}
        </Text>
      )}
    </Fieldset>
  );
}
