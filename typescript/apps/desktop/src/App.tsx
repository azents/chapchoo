import { FontFaces } from "@chapchoo/ui/FontFaces";
import { AppMantineProvider } from "@chapchoo/ui/provider";
import { Center, Title } from "@mantine/core";
import type { ReactElement } from "react";

export function App(): ReactElement {
  return (
    <>
      <FontFaces basePath="" />
      <AppMantineProvider defaultColorScheme="auto">
        <Center component="main" mih="100dvh" p="lg">
          <Title order={1} ta="center">
            Hello, world!
          </Title>
        </Center>
      </AppMantineProvider>
    </>
  );
}
