import { FontFaces } from "@chapchoo/ui/FontFaces";
import { AppMantineProvider } from "@chapchoo/ui/provider";
import { Box, Center, rem, Title } from "@mantine/core";
import type { ReactElement } from "react";

export function App(): ReactElement {
  return (
    <>
      <FontFaces basePath="" />
      <AppMantineProvider defaultColorScheme="auto">
        <Center component="main" mih="100dvh" p="lg" pos="relative">
          <Box
            pos="absolute"
            top={0}
            left={0}
            right={0}
            h={rem(32)}
            data-tauri-drag-region
          />
          <Title order={1} ta="center">
            Hello, world!
          </Title>
        </Center>
      </AppMantineProvider>
    </>
  );
}
