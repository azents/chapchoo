import { ComputerControls as SharedComputerControls } from "@chapchoo/chat/components/ComputerControls";
import type { ComputerControlsProps } from "@chapchoo/chat/components/ComputerControls";
import type { AgentView } from "@chapchoo/web-core/computer";
import type { ReactElement } from "react";

type Props = Omit<ComputerControlsProps, "computer"> & { agent: AgentView };

export function ComputerControls({ agent, ...props }: Props): ReactElement {
  return <SharedComputerControls {...props} computer={agent.computer} />;
}
