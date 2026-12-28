import {
  ProfileImageChoices,
  ProfilePaletteChoices,
} from "@chapchoo/chat/components/ProfileChoices";
import classes from "@chapchoo/chat/components/ProfilePresentation.module.css";
import {
  AgentProfileHeader,
  ProfilePreview,
} from "@chapchoo/chat/components/ProfilePreview";
import { profileStyle } from "@chapchoo/chat/profilePalette";
import { RetryNotice } from "@chapchoo/ui/Feedback";
import { modalGlassSlots } from "@chapchoo/ui/ModalGlass";
import {
  Alert,
  Box,
  Button,
  Drawer,
  Group,
  Modal,
  Stack,
  Text,
  TextInput,
} from "@mantine/core";
import type { AgentsProps } from "../types";
import type { AgentView } from "@chapchoo/web-core/computer";
import type { ReactElement } from "react";

export type AgentProfileProps = Pick<
  AgentsProps,
  | "profileCopy"
  | "mobile"
  | "editor"
  | "images"
  | "imageAfter"
  | "imagesUnavailable"
  | "basePath"
  | "copy"
  | "onEditProfile"
  | "onProfileName"
  | "onProfileImage"
  | "onProfilePalette"
  | "onRandomProfilePalette"
  | "onImagePage"
  | "onRefresh"
  | "onSaveProfile"
  | "onCancelProfile"
> & { agent: AgentView };
/** Saved identity and transient draft have independent presentation ownership. */
export function AgentProfile(props: AgentProfileProps): ReactElement {
  const { agent, profileCopy: p, editor } = props;
  const draft = editor.type === "closed" ? null : editor.draft;
  const busy = editor.type === "saving";
  const options = [...props.images.items];
  if (draft && !options.some((item) => item.id === draft.image.id)) {
    options.unshift({ ...draft.image, internalName: p.currentImage });
  }
  const content = draft ? (
    <Box
      component="form"
      style={profileStyle(draft.paletteKey)}
      onSubmit={(event) => {
        event.preventDefault();
        props.onSaveProfile();
      }}
    >
      <Box className={classes.editorGrid}>
        <Box className={classes.editorPreview}>
          <ProfilePreview
            basePath={props.basePath}
            assetKey={draft.image.assetKey}
            paletteKey={draft.paletteKey}
            name={draft.name || props.copy.name}
            handle={agent.handle}
            label={p.preview}
            caption={p.previewCaption}
          />
          <Text size="xs" c="dimmed" mt="sm">
            {p.previewHint}
          </Text>
        </Box>
        <Stack gap="xl">
          <ProfileImageChoices
            basePath={props.basePath}
            label={p.image}
            images={options}
            selected={draft.image.id}
            disabled={busy || props.imagesUnavailable}
            onChange={props.onProfileImage}
          />
          {props.imageAfter || props.images.nextAfter ? (
            <Group>
              {props.imageAfter ? (
                <Button
                  type="button"
                  variant="subtle"
                  disabled={busy}
                  onClick={() => props.onImagePage(null)}
                >
                  {props.copy.first}
                </Button>
              ) : null}
              {props.images.nextAfter ? (
                <Button
                  type="button"
                  variant="subtle"
                  disabled={busy}
                  onClick={() => props.onImagePage(props.images.nextAfter)}
                >
                  {props.copy.next}
                </Button>
              ) : null}
            </Group>
          ) : null}
          {props.imagesUnavailable ? (
            <RetryNotice
              message={props.copy.unavailable}
              retryLabel={props.copy.retry}
              onRetry={props.onRefresh}
              disabled={busy}
            />
          ) : null}
          <TextInput
            label={p.name}
            value={draft.name}
            onChange={(event) => props.onProfileName(event.currentTarget.value)}
            required
            withAsterisk={false}
            maxLength={120}
            disabled={busy}
          />
          <ProfilePaletteChoices
            copy={p}
            selected={draft.paletteKey}
            disabled={busy}
            onChange={props.onProfilePalette}
            onRandom={props.onRandomProfilePalette}
          />
          <Box
            role="group"
            aria-label={p.handle}
            className={classes.handleNote}
          >
            <Text size="xs">@{agent.handle}</Text>
            <Text size="xs" c="dimmed">
              {p.handlePreserved}
            </Text>
          </Box>
        </Stack>
      </Box>
      {editor.type === "editing" && editor.error ? (
        <Alert color="red" role="alert" mt="lg">
          {editor.error}
        </Alert>
      ) : null}
      <Group justify="flex-end" className={classes.editorFooter}>
        <Button
          type="button"
          variant="default"
          disabled={busy}
          onClick={props.onCancelProfile}
        >
          {props.copy.cancel}
        </Button>
        <Button
          type="submit"
          className={classes.primary}
          loading={busy}
          disabled={!draft.name.trim()}
        >
          {p.save}
        </Button>
      </Group>
    </Box>
  ) : null;
  const dialog = {
    opened: draft !== null,
    onClose: props.onCancelProfile,
    title: (
      <span tabIndex={-1} data-autofocus style={{ outline: "none" }}>
        {p.edit}
      </span>
    ),
    closeOnClickOutside: !busy,
    closeOnEscape: !busy,
    closeButtonProps: { disabled: busy, "aria-label": p.close },
    classNames: { header: classes.editorHeader, title: classes.editorTitle },
  };
  return (
    <>
      <AgentProfileHeader
        basePath={props.basePath}
        assetKey={agent.profileImage.assetKey}
        paletteKey={agent.paletteKey}
        name={agent.name}
        handle={agent.handle}
        editLabel={p.edit}
        onEdit={props.onEditProfile}
      />
      {props.mobile ? (
        <Drawer
          {...dialog}
          classNames={{
            ...modalGlassSlots,
            header: `${modalGlassSlots.header} ${classes.editorHeader}`,
            title: classes.editorTitle,
          }}
          padding="xl"
          position="bottom"
          size="auto"
          styles={{
            content: {
              maxHeight: "92dvh",
              display: "flex",
              flexDirection: "column",
              borderTopLeftRadius: "1.5rem",
              borderTopRightRadius: "1.5rem",
            },
            body: { flex: 1, overflowY: "auto" },
          }}
        >
          {content}
        </Drawer>
      ) : (
        <Modal {...dialog} size="50rem" centered>
          {content}
        </Modal>
      )}
    </>
  );
}
