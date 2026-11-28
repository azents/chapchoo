import classes from "./ModalGlass.module.css";
import type { ModalProps } from "@mantine/core";

/** Only the topmost dialog should render this backdrop. */
export const modalGlassBackdrop = {
  backgroundOpacity: 0.45,
  className: classes.backdrop,
  transitionProps: { duration: 0 },
} satisfies NonNullable<ModalProps["overlayProps"]>;

export const modalGlassSlots = {
  content: classes.surface,
  header: classes.header,
  overlay: classes.backdrop,
};
