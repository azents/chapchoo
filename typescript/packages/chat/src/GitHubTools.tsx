"use client";

import { createReactContainer } from "@chapchoo/ui/createReactContainer";
import { GitHubToolsView } from "./components/GitHubTools";
import { useGitHubTools } from "./containers/useGitHubTools";

export const GitHubTools = createReactContainer(
  "GitHubTools",
  useGitHubTools,
  GitHubToolsView,
);
