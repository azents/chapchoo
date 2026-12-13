import { createReactContainer } from "@chapchoo/ui/createReactContainer";
import { PairedDevicesView } from "./PairedDevicesView";
import { usePairedDevicesContainer } from "./usePairedDevicesContainer";

export const PairedDevices = createReactContainer(
  "PairedDevices",
  usePairedDevicesContainer,
  PairedDevicesView,
);
