"use client";

import { Button, Fieldset, Group, Stack, Switch, Text } from "@mantine/core";
import { useTranslations } from "next-intl";
import { trpc } from "@/shared/rpc/client";

export function PushDelivery() {
  const text = useTranslations("AdminPushDelivery");
  const current = trpc.pushDelivery.read.useQuery(void 0, { retry: false });
  const utils = trpc.useUtils();
  const save = trpc.pushDelivery.update.useMutation({
    retry: false,
    async onSuccess(next) {
      await utils.pushDelivery.read.cancel();
      utils.pushDelivery.read.setData(void 0, next);
    },
  });
  const value = current.data;
  const error = current.isError || save.isError;
  const locked =
    !value?.writable || current.isFetching || save.isPending || error;
  function update(enabled?: boolean): void {
    if (value && !locked) {
      save.mutate({ expectedRevision: value.revision, enabled });
    }
  }
  return (
    <Fieldset legend={text("title")}>
      <Stack gap="sm">
        {value && (
          <Switch
            label={text("enabled")}
            description={
              value.environmentVariable
                ? text("environment", { variable: value.environmentVariable })
                : text("scope")
            }
            checked={value.enabled}
            disabled={locked}
            onChange={(event) => update(event.currentTarget.checked)}
          />
        )}
        {!value && !error && (
          <Text role="status" size="sm">
            {text("loading")}
          </Text>
        )}
        {(error || (value?.writable && value.savedAtMs !== void 0)) && (
          <Group>
            {value?.writable && value.savedAtMs !== void 0 && (
              <Button
                variant="default"
                disabled={locked}
                onClick={() => update()}
              >
                {text("clear")}
              </Button>
            )}
            {error && (
              <Button
                variant="default"
                disabled={current.isFetching || save.isPending}
                onClick={() => {
                  void current.refetch().then((result) => {
                    if (result.isSuccess) {
                      save.reset();
                    }
                  });
                }}
              >
                {text("reload")}
              </Button>
            )}
          </Group>
        )}
        {error && (
          <Text role="alert" size="sm">
            {text("saveError")}
          </Text>
        )}
      </Stack>
    </Fieldset>
  );
}
