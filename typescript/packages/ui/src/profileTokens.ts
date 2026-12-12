import type { MantineColorsTuple } from "@mantine/core";
import profilePalettes from "./profileColors.json" with { type: "json" };

const { light: profileColors, dark: darkProfileColors } = profilePalettes;
export type AgentPalette = keyof typeof profileColors;
export const agentThemeColors = Object.fromEntries(
  Object.entries(profileColors).map(
    ([key, { surface, ink, border, swatch }]) => {
      const shades: MantineColorsTuple = [
        surface,
        surface,
        border,
        border,
        swatch,
        swatch,
        swatch,
        ink,
        ink,
        ink,
      ];
      return [`agent-${key}`, shades];
    },
  ),
);
export function profileVariables(dark: boolean): Record<string, string> {
  return Object.fromEntries(
    Object.entries(dark ? darkProfileColors : profileColors).flatMap(
      ([key, { surface, ink, border, swatch }]): [string, string][] => [
        ...Object.entries({ surface, ink, border, swatch }).map(
          ([role, value]): [string, string] => [
            `--chapchoo-profile-${key}-${role}`,
            value,
          ],
        ),
        [`--mantine-color-agent-${key}-filled`, swatch],
        [`--mantine-color-agent-${key}-filled-hover`, border],
        [`--mantine-color-agent-${key}-light`, surface],
        [`--mantine-color-agent-${key}-light-hover`, border],
        [`--mantine-color-agent-${key}-light-color`, ink],
        [`--mantine-color-agent-${key}-outline`, ink],
        [`--mantine-color-agent-${key}-outline-hover`, surface],
        [`--mantine-color-agent-${key}-text`, ink],
      ],
    ),
  );
}
