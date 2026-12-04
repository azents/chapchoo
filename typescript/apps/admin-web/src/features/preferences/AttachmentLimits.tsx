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

const mib = 1024 * 1024;
type Choice = { fileBytes: number; messageBytes: number; count: number };

export function AttachmentLimits() {
  const ko = useLocale().startsWith("ko");
  const current = trpc.attachmentLimits.read.useQuery(void 0, {
    retry: false,
  });
  const save = trpc.attachmentLimits.update.useMutation({ retry: false });
  const utils = trpc.useUtils();
  const [draft, setDraft] = useState<Partial<Choice>>({});
  const value = current.data;
  const choice = {
    fileBytes: draft.fileBytes ?? Number(value?.fileBytes),
    messageBytes: draft.messageBytes ?? Number(value?.messageBytes),
    count: draft.count ?? Number(value?.count),
  };
  const ready =
    Boolean(value) &&
    choice.fileBytes > 0 &&
    choice.fileBytes <= choice.messageBytes &&
    choice.messageBytes <= 100 * mib &&
    choice.fileBytes <= 25 * mib &&
    choice.count > 0 &&
    choice.count <= 10;
  const number = (input: string | number) =>
    typeof input === "number" ? input : 0;
  return (
    <Fieldset legend={ko ? "채팅 첨부 한도" : "Chat attachment limits"}>
      <Stack gap="sm">
        {value ? (
          <Group align="end">
            <NumberInput
              label={ko ? "파일당 바이트" : "Bytes per file"}
              min={1}
              max={25 * mib}
              allowDecimal={false}
              value={choice.fileBytes}
              onChange={(v) =>
                setDraft((last) => ({ ...last, fileBytes: number(v) }))
              }
            />
            <NumberInput
              label={ko ? "메시지당 바이트" : "Bytes per message"}
              min={1}
              max={100 * mib}
              allowDecimal={false}
              value={choice.messageBytes}
              onChange={(v) =>
                setDraft((last) => ({ ...last, messageBytes: number(v) }))
              }
            />
            <NumberInput
              label={ko ? "메시지당 파일 수" : "Files per message"}
              min={1}
              max={10}
              allowDecimal={false}
              value={choice.count}
              onChange={(v) =>
                setDraft((last) => ({ ...last, count: number(v) }))
              }
            />
            <Button
              disabled={!ready || !Object.keys(draft).length}
              loading={save.isPending}
              onClick={() =>
                save.mutate(choice, {
                  onSuccess(next) {
                    utils.attachmentLimits.read.setData(void 0, next);
                    setDraft({});
                  },
                })
              }
            >
              {ko ? "저장" : "Save"}
            </Button>
          </Group>
        ) : current.isError ? (
          <Button
            variant="subtle"
            onClick={() => {
              void current.refetch();
            }}
          >
            {ko ? "다시 불러오기" : "Reload limits"}
          </Button>
        ) : (
          <Text size="sm">{ko ? "불러오는 중…" : "Loading limits…"}</Text>
        )}
        {save.isError ? (
          <Text c="red" size="sm" role="alert">
            {ko ? "한도를 저장하지 못했습니다." : "Could not save the limits."}
          </Text>
        ) : null}
      </Stack>
    </Fieldset>
  );
}
