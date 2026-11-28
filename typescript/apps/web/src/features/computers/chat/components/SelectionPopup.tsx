import { modalGlassBackdrop } from "@chapchoo/ui/ModalGlass";
import { Modal } from "@mantine/core";
import { ModelSelectionPage } from "./ModelSelection";
import classes from "./SelectionPopup.module.css";
import type { ModelSelectionControls } from "./ModelSelection";
import type { ReactElement, Ref } from "react";

export function SelectionPopup({
  controls,
  closeLabel,
  actionRef,
}: {
  controls: ModelSelectionControls;
  closeLabel: string;
  actionRef: Ref<HTMLButtonElement>;
}): ReactElement {
  return (
    <Modal
      opened
      onClose={controls.leave}
      centered
      title={
        controls.editKind === "permission"
          ? controls.copy.changePermission
          : controls.copy.change
      }
      zIndex={410}
      size="28rem"
      xOffset="1rem"
      yOffset="1rem"
      lockScroll={false}
      returnFocus={false}
      closeOnEscape={!controls.locked}
      closeOnClickOutside={false}
      closeButtonProps={{
        "aria-label": closeLabel,
        disabled: controls.locked,
      }}
      overlayProps={modalGlassBackdrop}
      classNames={{ content: classes.glassContent }}
    >
      <ModelSelectionPage controls={controls} actionRef={actionRef} />
    </Modal>
  );
}
