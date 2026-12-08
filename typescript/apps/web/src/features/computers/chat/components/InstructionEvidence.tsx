import { InstructionEvidenceContent } from "@chapchoo/chat/components/InstructionEvidence";
import {
  ApplicationShell,
  WorkspaceHeading,
} from "@chapchoo/ui/ApplicationShell";
import { agentChatPath, agentsPath } from "@chapchoo/web-core/workspace";
import { Anchor, Stack } from "@mantine/core";
import type { InstructionEvidenceProps } from "../instructionEvidenceTypes";
import type { ReactElement } from "react";

export function InstructionEvidence(
  props: InstructionEvidenceProps,
): ReactElement {
  const { copy: c } = props;
  const back = agentChatPath(
    props.basePath,
    props.teamHandle,
    props.agentHandle,
  );
  return (
    <ApplicationShell
      basePath={props.basePath}
      appearance={props.appearance}
      contextLabel={props.agentsLabel}
      title={c.title}
      identityLabel={props.identity}
      mascotReplayLabel={props.replayLabel}
      navigation={[
        {
          key: "agents",
          label: props.agentsLabel,
          active: true,
          href: agentsPath(props.basePath, props.teamHandle),
        },
      ]}
      header={
        <Stack gap="lg">
          <Anchor href={back}>{c.back}</Anchor>
          <WorkspaceHeading title={c.title} />
        </Stack>
      }
    >
      <InstructionEvidenceContent copy={c} prompt={props.prompt} />
    </ApplicationShell>
  );
}
