import classes from "./ActivitySettings.module.css";
import type { ReactElement, ReactNode } from "react";

export function ActivitySettings({
  model,
  permission,
  supply,
  prompt,
  label,
}: {
  model: ReactNode;
  permission: ReactNode;
  supply: ReactNode;
  prompt: ReactNode;
  label: string;
}): ReactElement {
  return (
    <section aria-label={label} className={classes.list}>
      {model ? <div className={classes.row}>{model}</div> : null}
      {permission ? <div className={classes.row}>{permission}</div> : null}
      <div className={classes.row}>{supply}</div>
      <div className={classes.row}>{prompt}</div>
    </section>
  );
}
