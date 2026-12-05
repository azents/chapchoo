"use client";

import {
  Button,
  Fieldset,
  Group,
  NumberInput,
  Stack,
  Text,
} from "@mantine/core";
import { useTranslations } from "next-intl";
import { useState } from "react";
import { trpc } from "@/shared/rpc/client";

type Field = "validity" | "absolute";
type DraftEdit = { action: "set"; days: number | string } | { action: "clear" };
type Draft = {
  revision: bigint;
  values: Partial<Record<Field, DraftEdit>>;
};

function requestEdit(edit?: DraftEdit) {
  if (edit?.action !== "set") {
    return edit;
  }
  return typeof edit.days === "number"
    ? { action: edit.action, days: edit.days }
    : void 0;
}

export function SessionLifetimes() {
  const text = useTranslations("AdminSessionLifetimes");
  const current = trpc.sessionLifetimes.read.useQuery(void 0, {
    retry: false,
  });
  const save = trpc.sessionLifetimes.update.useMutation({ retry: false });
  const utils = trpc.useUtils();
  const [draft, setDraft] = useState<Draft>();
  const value = current.data;
  const maxDays = Number(value?.maxDays ?? 0n);
  const stale = draft !== void 0 && draft.revision !== value?.revision;
  const valid = Object.values(draft?.values ?? {}).every(
    (change) =>
      change.action === "clear" ||
      (typeof change.days === "number" &&
        Number.isInteger(change.days) &&
        change.days > 0 &&
        change.days <= maxDays),
  );

  function edit(field: Field, change: DraftEdit) {
    if (!value?.[field]?.writable || stale) {
      return;
    }
    setDraft((last) => ({
      revision: last?.revision ?? value.revision,
      values: { ...last?.values, [field]: change },
    }));
  }

  function submit() {
    if (!draft || stale || !valid) {
      return;
    }
    const { validity, absolute } = draft.values;
    save.mutate(
      {
        expectedRevision: draft.revision,
        validity: requestEdit(validity),
        absolute: requestEdit(absolute),
      },
      {
        onSuccess(next) {
          utils.sessionLifetimes.read.setData(void 0, next);
          setDraft(void 0);
        },
      },
    );
  }

  return (
    <Fieldset legend={text("title")}>
      <Stack gap="sm">
        {value ? (
          <>
            {(["validity", "absolute"] as const).map((key) => {
              const field = value[key];
              if (!field) {
                return null;
              }
              const edited = draft?.values[key];
              const display =
                edited?.action === "clear"
                  ? key === "validity"
                    ? 180
                    : ""
                  : (edited?.days ??
                    (field.effectiveDays === void 0
                      ? ""
                      : Number(field.effectiveDays)));
              return (
                <Group key={key} align="end">
                  <NumberInput
                    label={text(key)}
                    description={field.environmentVariable}
                    placeholder={key === "absolute" ? text("noLimit") : void 0}
                    value={display}
                    min={1}
                    max={maxDays}
                    allowDecimal={false}
                    disabled={!field.writable || save.isPending || stale}
                    onChange={(days) => edit(key, { action: "set", days })}
                  />
                  {field.writable && field.savedAtMs !== void 0 ? (
                    <Button
                      variant="subtle"
                      aria-label={text(
                        key === "validity" ? "clearValidity" : "clearAbsolute",
                      )}
                      disabled={
                        save.isPending || stale || edited?.action === "clear"
                      }
                      onClick={() => edit(key, { action: "clear" })}
                    >
                      {text("clear")}
                    </Button>
                  ) : null}
                </Group>
              );
            })}
            <Group>
              <Button
                disabled={!draft || !valid || stale}
                loading={save.isPending}
                onClick={submit}
              >
                {text("save")}
              </Button>
              {draft && (stale || save.isError) ? (
                <Button
                  variant="subtle"
                  onClick={() => {
                    setDraft(void 0);
                    save.reset();
                    void current.refetch();
                  }}
                >
                  {text("discardAndReload")}
                </Button>
              ) : null}
            </Group>
          </>
        ) : current.isError ? (
          <Button variant="subtle" onClick={() => void current.refetch()}>
            {text("reload")}
          </Button>
        ) : (
          <Text size="sm">{text("loading")}</Text>
        )}
        {stale || save.isError ? (
          <Text c="red" size="sm" role="alert">
            {text(stale ? "stale" : "saveError")}
          </Text>
        ) : null}
      </Stack>
    </Fieldset>
  );
}
