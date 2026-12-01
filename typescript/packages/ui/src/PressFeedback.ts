import classes from "./PressFeedback.module.css";

/** A control with its own painted press state (for example a Mantine button). */
export const pressFeedbackClassName = classes.control;

/** A custom single-action control that already paints its pressed state. */
export const stablePressClassName = `${classes.control} ${classes.stable}`;

/** A custom action surface with no painted press state of its own. */
export const pressSurfaceClassName = `${stablePressClassName} ${classes.tint}`;

/** A button and the separate surface that visually represents its press. */
export const pressTriggerClassName = `${classes.trigger} ${classes.stable}`;
export const pressTargetClassName = classes.target;
