"use client";

import {
  Button,
  Checkbox,
  Fieldset,
  Group,
  NativeSelect,
  Stack,
  Text,
  TextInput,
} from "@mantine/core";
import { isTRPCClientError } from "@trpc/client";
import { useTranslations } from "next-intl";
import { useRef, useState } from "react";
import { trpc } from "@/shared/rpc/client";
import type { AppRouter } from "@/shared/server/router";
import type { inferRouterOutputs } from "@trpc/server";

type BlobView = inferRouterOutputs<AppRouter>["chatBlobSettings"]["read"];
type Field = BlobView["fields"][number];
type Edit =
  | { field: Field["name"]; action: "set"; value: string }
  | { field: Field["name"]; action: "clear" };

function BlobFieldControl({
  field,
  disabled,
}: {
  field: Field;
  disabled: boolean;
}) {
  const text = useTranslations("AdminBlobSettings");
  const [clear, setClear] = useState(false);
  const label = text(field.name);
  const description = field.ownershipUnknown
    ? text("ownershipUnknown")
    : (field.environmentVariable ??
      (field.secret && field.configured ? text("credentialStored") : void 0));
  const input = {
    name: field.name,
    label,
    description,
    error: field.invalid ? text("incomplete") : void 0,
    disabled: disabled || !field.writable || clear,
    defaultValue: field.value ?? "",
  };
  return (
    <Stack gap="xs">
      {field.name === "admission" ? (
        <NativeSelect
          {...input}
          data={[
            { value: "", label: text("unset"), disabled: true },
            { value: "true", label: text("enabled") },
            { value: "false", label: text("disabled") },
          ]}
        />
      ) : (
        <TextInput
          {...input}
          type={field.secret ? "password" : "text"}
          autoComplete={field.secret ? "new-password" : "off"}
          maxLength={8192}
        />
      )}
      {field.writable && field.saved ? (
        <Checkbox
          name={`clear:${field.name}`}
          label={text("clear", { field: label })}
          checked={clear}
          disabled={disabled}
          onChange={(event) => setClear(event.currentTarget.checked)}
        />
      ) : null}
    </Stack>
  );
}

export function BlobSettings() {
  const text = useTranslations("AdminBlobSettings");
  const current = trpc.chatBlobSettings.read.useQuery(void 0, {
    retry: false,
    refetchOnWindowFocus: false,
    refetchOnReconnect: false,
  });
  const utils = trpc.useUtils();
  const pending = useRef(false);
  const [saving, setSaving] = useState(false);
  const [feedback, setFeedback] = useState<
    "saved" | "unchanged" | "invalid" | "rejected" | "stale" | "saveUnknown"
  >();
  const [formRevision, setFormRevision] = useState(0);
  const displayed = current.data;
  const needsReload =
    current.isError || feedback === "stale" || feedback === "saveUnknown";

  async function save(form: HTMLFormElement, view: BlobView) {
    if (pending.current || needsReload || current.isFetching) {
      return;
    }
    const values = new FormData(form);
    const edits: Edit[] = [];
    for (const field of view.fields) {
      if (!field.writable) {
        continue;
      }
      if (values.has(`clear:${field.name}`)) {
        edits.push({ field: field.name, action: "clear" });
        continue;
      }
      const value = values.get(field.name);
      if (typeof value !== "string" || value === (field.value ?? "")) {
        continue;
      }
      if (!value) {
        setFeedback("invalid");
        return;
      }
      edits.push({ field: field.name, action: "set", value });
    }
    if (edits.length === 0) {
      setFeedback("unchanged");
      return;
    }
    pending.current = true;
    setSaving(true);
    for (const field of view.fields) {
      if (field.secret) {
        const input = form.elements.namedItem(field.name);
        if (input instanceof HTMLInputElement) {
          input.value = "";
        }
        values.delete(field.name);
      }
    }
    try {
      // Keep credentials out of the query and mutation caches.
      const next = await utils.client.chatBlobSettings.update.mutate({
        expectedRevision: view.revision,
        edits,
      });
      await utils.chatBlobSettings.read.cancel();
      utils.chatBlobSettings.read.setData(void 0, next);
      setFormRevision((value) => value + 1);
      setFeedback("saved");
    } catch (error) {
      if (isTRPCClientError<AppRouter>(error)) {
        if (error.data?.reason === "DOMAIN_REASON_INVALID_INPUT") {
          setFeedback("rejected");
          return;
        }
        if (error.data?.reason === "DOMAIN_REASON_CONFLICT") {
          setFeedback("stale");
          return;
        }
      }
      // A lost response cannot establish that the update failed to commit.
      setFeedback("saveUnknown");
    } finally {
      pending.current = false;
      setSaving(false);
    }
  }

  async function reload() {
    if (pending.current) {
      return;
    }
    const result = await current.refetch();
    if (result.isSuccess) {
      setFormRevision((value) => value + 1);
      setFeedback(void 0);
    }
  }

  return (
    <Fieldset legend={text("title")}>
      <Stack gap="sm">
        {displayed ? (
          <Text size="sm">
            {text(
              displayed.locationBound === void 0
                ? "locationUnknown"
                : displayed.locationBound
                  ? "locationBound"
                  : "locationUnbound",
            )}
          </Text>
        ) : null}
        {displayed ? (
          <form
            key={`${displayed.revision}:${formRevision}`}
            method="post"
            onSubmit={(event) => {
              event.preventDefault();
              void save(event.currentTarget, displayed);
            }}
          >
            <Stack gap="sm">
              {displayed.fields.map((field) => (
                <BlobFieldControl
                  key={field.name}
                  field={field}
                  disabled={saving || needsReload || current.isFetching}
                />
              ))}
              <Group>
                <Button
                  type="submit"
                  loading={saving}
                  disabled={
                    needsReload ||
                    current.isFetching ||
                    !displayed.fields.some((field) => field.writable)
                  }
                >
                  {text("save")}
                </Button>
                {needsReload ? (
                  <Button
                    type="button"
                    variant="subtle"
                    loading={current.isFetching}
                    onClick={() => void reload()}
                  >
                    {text("reload")}
                  </Button>
                ) : null}
              </Group>
            </Stack>
          </form>
        ) : current.isError ? (
          <Button variant="subtle" onClick={() => void reload()}>
            {text("reload")}
          </Button>
        ) : (
          <Text size="sm">{text("loading")}</Text>
        )}
        {feedback ? (
          <Text size="sm" role="status">
            {text(feedback)}
          </Text>
        ) : null}
      </Stack>
    </Fieldset>
  );
}
