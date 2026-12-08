import { Alert, Button, Stack, Text, Title } from "@mantine/core";
import classes from "./InstructionEvidence.module.css";
import type { InstructionEvidenceCopy } from "../instructionEvidenceCopy";
import type {
  InstructionEvidenceView,
  InstructionSourceRole,
} from "@chapchoo/web-core/instruction-evidence";
import type { ReactElement } from "react";

const roles: InstructionSourceRole[] = [
  "product",
  "function",
  "owner",
  "execution",
];
export function InstructionEvidenceNotice({
  copy,
  onRetry,
}: {
  copy: InstructionEvidenceCopy;
  onRetry?: () => void;
}): ReactElement {
  return onRetry ? (
    <Stack gap="md">
      <Alert color="red" role="alert">
        {copy.failed}
      </Alert>
      <Button variant="default" onClick={onRetry}>
        {copy.retry}
      </Button>
    </Stack>
  ) : (
    <Text role="status">{copy.loading}</Text>
  );
}
export function InstructionEvidenceContent({
  copy: c,
  prompt,
}: {
  copy: InstructionEvidenceCopy;
  prompt: InstructionEvidenceView | null;
}): ReactElement {
  return (
    <Stack gap="xl" maw="60rem">
      {prompt ? (
        <>
          <Text size="sm" c="dimmed" role="status">
            {prompt.appliedAt === void 0 ? c.prepared : c.supplied}
          </Text>
          {roles.map((role) => {
            const instructions = prompt.sources.filter(
              (item) => item.role === role,
            );
            if (!instructions.length) {
              return null;
            }
            return (
              <section key={role} aria-label={c[role]}>
                <Title order={2} size="h4">
                  {c[role]}
                </Title>
                {instructions.map((item, index) => (
                  <pre key={index} className={classes.source}>
                    {item.text}
                  </pre>
                ))}
              </section>
            );
          })}
        </>
      ) : (
        <Text size="sm" c="dimmed">
          {c.empty}
        </Text>
      )}
    </Stack>
  );
}
