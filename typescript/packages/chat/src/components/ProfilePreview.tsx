import { CharacterArtwork } from "@chapchoo/ui/CharacterArtwork";
import { ActionIcon, Box, Text, Title } from "@mantine/core";
import { profileStyle } from "../profilePalette";
import classes from "./ProfilePresentation.module.css";
import type { AgentPaletteKey } from "@chapchoo/web-core/agent-profile";
import type { ReactElement } from "react";

export function AgentProfileHeader(props: {
  basePath: string;
  assetKey: string;
  paletteKey: AgentPaletteKey;
  name: string;
  handle: string;
  editLabel: string;
  onEdit: () => void;
}): ReactElement {
  return (
    <Box
      component="section"
      className={classes.hero}
      style={profileStyle(props.paletteKey)}
    >
      <CharacterArtwork
        basePath={props.basePath}
        assetKey={props.assetKey}
        className={classes.heroPortrait}
      />
      <Box className={classes.heroIdentity}>
        <Title order={1} className={classes.heroName}>
          {props.name}
        </Title>
        <Text className={classes.previewHandle}>@{props.handle}</Text>
      </Box>
      <ActionIcon
        className={classes.heroEdit}
        variant="subtle"
        color="dark"
        aria-label={props.editLabel}
        onClick={props.onEdit}
        size="2.75rem"
      >
        <svg
          viewBox="0 0 24 24"
          width="1.25rem"
          height="1.25rem"
          fill="none"
          stroke="currentColor"
          strokeWidth="1.5"
          aria-hidden="true"
        >
          <path d="m16 3 5 5-12 12-6 1 1-6zM14 5l5 5" />
        </svg>
      </ActionIcon>
    </Box>
  );
}

export function ProfilePreview(props: {
  basePath: string;
  assetKey: string;
  paletteKey: AgentPaletteKey;
  name: string;
  handle: string;
  label: string;
  caption?: string;
}): ReactElement {
  return (
    <Box
      component="section"
      aria-label={props.label}
      className={classes.preview}
      style={profileStyle(props.paletteKey)}
    >
      <CharacterArtwork
        basePath={props.basePath}
        assetKey={props.assetKey}
        className={classes.previewImage}
      />
      <Box className={classes.previewIdentity}>
        {props.caption ? (
          <Text size="xs" className={classes.previewCaption}>
            {props.caption}
          </Text>
        ) : null}
        <Text className={classes.previewName}>{props.name}</Text>
        {props.handle ? (
          <Text className={classes.previewHandle}>@{props.handle}</Text>
        ) : null}
      </Box>
    </Box>
  );
}
