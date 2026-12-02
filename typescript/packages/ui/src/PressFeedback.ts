import classes from "./PressFeedback.module.css";

/** A single-action control that already paints its pressed state. */
export const stablePressClassName = `${classes.control} ${classes.stable}`;

/** A Mantine action whose root normally clips its loading layer. */
export const clippedPressClassName = classes.clipped;
export const pressLoaderClassName = classes.loader;

/** A custom action surface with no painted press state of its own. */
export const pressSurfaceClassName = `${stablePressClassName} ${classes.tint}`;

/** A button and the separate surface that visually represents its press. */
export const stationaryPressTriggerClassName = classes.trigger;
export const pressTriggerClassName = `${stationaryPressTriggerClassName} ${classes.stable}`;
export const pressTargetClassName = classes.target;
