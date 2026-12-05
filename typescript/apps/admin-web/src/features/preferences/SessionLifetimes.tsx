"use client";

import {
  Button,
  Fieldset,
  Group,
  NumberInput,
  Stack,
  Text,
} from "@mantine/core";
import { useLocale } from "next-intl";
import { useState } from "react";
import { trpc } from "@/shared/rpc/client";

type Field = "validity" | "absolute";
type Draft = {
  revision: bigint;
  values: Partial<Record<Field, number | string | null>>;
};

export function SessionLifetimes() {
  const ko = useLocale().startsWith("ko");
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
    (days) =>
      days === null ||
      (typeof days === "number" &&
        Number.isInteger(days) &&
        days > 0 &&
        days <= maxDays),
  );

  function edit(field: Field, days: number | string | null) {
    if (!value?.[field]?.writable || stale) {
      return;
    }
    setDraft((last) => ({
      revision: last?.revision ?? value.revision,
      values: { ...last?.values, [field]: days },
    }));
  }

  function submit() {
    if (!draft || stale || !valid) {
      return;
    }
    const { validity, absolute } = draft.values;
    if (typeof validity === "string" || typeof absolute === "string") {
      return;
    }
    save.mutate(
      { expectedRevision: draft.revision, validity, absolute },
      {
        onSuccess(next) {
          utils.sessionLifetimes.read.setData(void 0, next);
          setDraft(void 0);
        },
      },
    );
  }

  return (
    <Fieldset legend={ko ? "로그인 세션 기간" : "Login session lifetime"}>
      <Stack gap="sm">
        {value ? (
          <>
            {(["validity", "absolute"] as const).map((key) => {
              const field = value[key];
              if (!field) {
                return null;
              }
              const label =
                key === "validity"
                  ? ko
                    ? "유효 기간(일)"
                    : "Validity (days)"
                  : ko
                    ? "최대 기간(일)"
                    : "Absolute limit (days)";
              const edited = draft?.values[key];
              const display =
                edited === null
                  ? key === "validity"
                    ? 180
                    : ""
                  : (edited ??
                    (field.effectiveDays === void 0
                      ? ""
                      : Number(field.effectiveDays)));
              return (
                <Group key={key} align="end">
                  <NumberInput
                    label={label}
                    description={field.environmentVariable}
                    placeholder={
                      key === "absolute"
                        ? ko
                          ? "제한 없음"
                          : "No limit"
                        : void 0
                    }
                    value={display}
                    min={1}
                    max={maxDays}
                    allowDecimal={false}
                    disabled={!field.writable || save.isPending || stale}
                    onChange={(days) => edit(key, days)}
                  />
                  {field.writable && field.savedAtMs !== void 0 ? (
                    <Button
                      variant="subtle"
                      aria-label={
                        ko ? `${label} 기본값 사용` : `Use default for ${label}`
                      }
                      disabled={save.isPending || stale || edited === null}
                      onClick={() => edit(key, null)}
                    >
                      {ko ? "기본값 사용" : "Use default"}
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
                {ko ? "저장" : "Save"}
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
                  {ko
                    ? "변경 취소 후 다시 불러오기"
                    : "Discard edits and reload"}
                </Button>
              ) : null}
            </Group>
          </>
        ) : current.isError ? (
          <Button variant="subtle" onClick={() => void current.refetch()}>
            {ko ? "기간 다시 불러오기" : "Reload lifetimes"}
          </Button>
        ) : (
          <Text size="sm">{ko ? "불러오는 중…" : "Loading lifetimes…"}</Text>
        )}
        {stale || save.isError ? (
          <Text c="red" size="sm" role="alert">
            {stale
              ? ko
                ? "다른 곳에서 설정이 변경됐습니다."
                : "The settings changed in another session."
              : ko
                ? "기간을 저장하지 못했습니다."
                : "Could not save the lifetimes."}
          </Text>
        ) : null}
      </Stack>
    </Fieldset>
  );
}
