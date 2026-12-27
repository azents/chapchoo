"use client";

import { useMediaQuery } from "@mantine/hooks";
import { githubCopy } from "../githubCopy";
import { GitHubWire as Wire } from "@chapchoo/web-core/github-tools";
import { useCallback, useEffect, useRef, useState } from "react";
import type {
  GitHubClient,
  GitHubRegistrationScope as Scope,
} from "@chapchoo/web-core/github-tools";

type Mode = "pat" | "app" | "bot";
type Selection =
  | { kind: "pat"; value: Wire.AgentGitHubPat; revision?: string }
  | { kind: "app"; value: Wire.AgentGitHubApp; revision?: string }
  | { kind: "empty"; revision?: string };
type Source = {
  user?: Wire.GitHubAppUserSelection;
  bot?: Wire.GitHubAppBotSelection;
};
type Device = {
  session: Wire.GitHubDeviceSession;
  scope: Scope;
  registrationId: string;
  generation: number;
  agentId: string;
  client: GitHubClient;
};
type SettingsProps = {
  locale: string;
  agentId: string;
  teamId?: string;
  client: GitHubClient;
  openExternal?: (url: string) => void | Promise<void>;
};

const read = Wire.GitHubAccess.GIT_HUB_ACCESS_READ;
const write = Wire.GitHubAccess.GIT_HUB_ACCESS_WRITE;
const personal = { personal: {} };
const textBytes = (value: string) => new TextEncoder().encode(value);

function cancelGitHubDevice(client: GitHubClient, device: Device) {
  if (
    device.session.authorized ||
    device.session.failed !== undefined ||
    device.session.cancelled
  )
    return;
  void client("cancel_device", {
    scope: device.scope,
    registrationId: device.registrationId,
    sessionId: device.session.id,
  }).catch(() => undefined);
}

function mergeAccounts<T extends { id: string }>(
  previous: T[],
  next: T[],
): T[] {
  return [
    ...new Map([...previous, ...next].map((item) => [item.id, item])).values(),
  ];
}

async function findAuthorizedAccount(
  client: GitHubClient,
  target: { scope: Scope; registrationId: string },
  accountId: string,
  current: () => boolean,
): Promise<Wire.GitHubAppGrants | undefined> {
  const visited = new Set<string>();
  let after: string | undefined;
  let items: Wire.GitHubAppGrant[] = [];
  while (current()) {
    const page = await client("list_grants", { ...target, after });
    items = mergeAccounts(items, page.items);
    if (page.items.some((item) => item.id === accountId))
      return { ...page, items };
    if (!page.nextAfter || visited.has(page.nextAfter)) break;
    visited.add(page.nextAfter);
    after = page.nextAfter;
  }
  if (current()) throw new Error("Authorized account is unavailable");
  return undefined;
}

export function useGitHubTools({
  locale,
  agentId,
  teamId,
  client,
  openExternal,
}: SettingsProps) {
  const [selection, setSelection] = useState<Selection>();
  const [error, setError] = useState<string>();
  const [busy, setBusy] = useState(false);
  const t = githubCopy(locale);
  const mobile = useMediaQuery("(max-width: 48em)", false);
  const [step, setStep] = useState<
    "closed" | "account" | "repos" | "permissions" | "review"
  >("closed");
  const editing = step !== "closed";
  const [query, setQuery] = useState("");
  const [disconnecting, setDisconnecting] = useState(false);
  const [mode, setMode] = useState<Mode>("pat");
  const [computer, setComputer] = useState(false);

  const [pat, setPat] = useState("");
  const [pats, setPats] = useState<Wire.GitHubPatGrants>();
  const [patId, setPatId] = useState<string>();

  const [team, setTeam] = useState(false);
  const [apps, setApps] = useState<Wire.GitHubApps>();
  const [appId, setAppId] = useState<string>();
  const [registeringApp, setRegisteringApp] = useState(false);
  const [appName, setAppName] = useState("");
  const [clientId, setClientId] = useState("");
  const [clientSecret, setClientSecret] = useState("");
  const [grants, setGrants] = useState<Wire.GitHubAppGrants>();
  const [grantId, setGrantId] = useState<string>();
  const [device, setDevice] = useState<Device>();
  const activeDevice = useRef<Device | undefined>(undefined);
  const deviceGeneration = useRef(0);
  const grantListGeneration = useRef(0);
  const [botAppId, setBotAppId] = useState("");
  const [botKey, setBotKey] = useState("");
  const [showBotKey, setShowBotKey] = useState(false);

  const [installations, setInstallations] = useState<Wire.GitHubScopeChoices>();
  const [installationId, setInstallationId] = useState<string>();
  const [repositories, setRepositories] = useState<Wire.GitHubScopeChoices>();
  const [selectedRepos, setSelectedRepos] = useState<string[]>([]);
  const [permissions, setPermissions] = useState<Wire.GitHubPermissionGrant[]>(
    [],
  );
  const activeTeamId = team ? teamId : undefined;
  const scope: Scope = activeTeamId ? { teamId: activeTeamId } : personal;
  const visibleDevice =
    editing &&
    mode === "app" &&
    device?.agentId === agentId &&
    device.client === client &&
    device.registrationId === appId &&
    device.scope.teamId === activeTeamId
      ? device
      : undefined;
  const signInPending =
    visibleDevice !== undefined &&
    visibleDevice.session.failed === undefined &&
    !visibleDevice.session.cancelled;
  const activeGrant = grants?.items.find((item) => item.id === grantId);
  const installation = installations?.installations.find(
    (item) => item.id.toString() === installationId,
  );

  const retireDevice = useCallback(() => {
    deviceGeneration.current += 1;
    const previous = activeDevice.current;
    activeDevice.current = undefined;
    if (previous) cancelGitHubDevice(client, previous);
  }, [client]);

  const updateDevice = useCallback((next: Device | undefined) => {
    activeDevice.current = next;
    setDevice(next);
  }, []);

  useEffect(
    () => () => {
      retireDevice();
      grantListGeneration.current += 1;
    },
    [activeTeamId, agentId, retireDevice],
  );

  const clearScope = useCallback(() => {
    setInstallations(undefined);
    setInstallationId(undefined);
    setRepositories(undefined);
    setSelectedRepos([]);
    setPermissions([]);
  }, []);

  const retrieve = useCallback(async (): Promise<Selection> => {
    const [patBinding, appBinding] = await Promise.all([
      client("get_pat", { agentId }),
      client("get_app", { agentId }),
    ]);
    if (patBinding.revision !== appBinding.revision) {
      throw new Error("Selection changed during loading");
    }
    if (appBinding.binding) {
      return {
        kind: "app",
        value: appBinding.binding,
        revision: appBinding.revision,
      };
    }
    if (patBinding.binding) {
      return {
        kind: "pat",
        value: patBinding.binding,
        revision: patBinding.revision,
      };
    }
    return { kind: "empty", revision: patBinding.revision };
  }, [agentId, client]);

  useEffect(() => {
    let active = true;
    void retrieve().then(
      (saved) => {
        if (active) setSelection(saved);
      },
      () => {
        if (active)
          setError("Could not load the GitHub connection. Try again.");
      },
    );
    return () => {
      active = false;
    };
  }, [retrieve]);

  const awaitingComputerProfile =
    selection !== undefined &&
    selection.kind !== "empty" &&
    selection.value.computerAuthentication &&
    !selection.value.computerAuthenticationApplied;
  useEffect(() => {
    if (!awaitingComputerProfile || busy || editing) return;
    let current = true;
    const timer = window.setInterval(() => {
      if (document.visibilityState !== "visible") return;
      void retrieve().then(
        (observed) => {
          if (current) setSelection(observed);
        },
        () => undefined,
      );
    }, 5000);
    return () => {
      current = false;
      window.clearInterval(timer);
    };
  }, [awaitingComputerProfile, busy, editing, retrieve]);

  useEffect(() => {
    if (!editing || mode !== "app") return;
    let active = true;
    void client("list_apps", {
      scope: team && teamId ? { teamId } : personal,
    }).then(
      (result) => {
        if (active) setApps(result);
      },
      () => {
        if (active)
          setError(
            "Could not load GitHub Apps. Switch connection scope or try again.",
          );
      },
    );
    return () => {
      active = false;
    };
  }, [client, editing, mode, team, teamId]);

  useEffect(() => {
    if (!editing || mode !== "app" || !appId) return;
    let active = true;
    const generation = grantListGeneration.current;
    const current = () => active && generation === grantListGeneration.current;
    void client("list_grants", {
      scope: team && teamId ? { teamId } : personal,
      registrationId: appId,
    }).then(
      (result) => {
        if (current()) setGrants(result);
      },
      () => {
        if (current()) setError("Could not load accounts for this GitHub App.");
      },
    );
    return () => {
      active = false;
    };
  }, [appId, client, editing, mode, team, teamId]);

  useEffect(() => {
    const device = visibleDevice;
    if (!device || device.generation !== deviceGeneration.current) return;
    const target = {
      scope: device.scope,
      registrationId: device.registrationId,
    };
    let active = true;
    const current = () =>
      active && device.generation === deviceGeneration.current;
    if (device.session.authorized) {
      const { grantId: id } = device.session.authorized;
      void findAuthorizedAccount(client, target, id, current).then(
        (result) => {
          if (!current() || !result) return;
          grantListGeneration.current += 1;
          retireDevice();
          clearScope();
          setGrants(result);
          setGrantId(id);
          updateDevice(undefined);
        },
        () => {
          if (current()) {
            updateDevice(undefined);
            setError(
              "Sign-in succeeded. Reopen the GitHub App to refresh its accounts.",
            );
          }
        },
      );
      return () => {
        active = false;
      };
    }
    if (device.session.failed !== undefined || device.session.cancelled) return;
    const next = device.session.pending?.nextPollAt;
    const proposed = next
      ? Number(next.seconds) * 1000 + next.nanos / 1_000_000
      : Date.now() + 1000;
    const timer = setTimeout(
      () => {
        void client("poll_device", {
          ...target,
          sessionId: device.session.id,
        }).then(
          (result) => {
            if (current()) updateDevice({ ...device, session: result });
          },
          () => {
            if (current()) {
              retireDevice();
              setError(
                "Could not check GitHub sign-in. Start again or check your connection.",
              );
              updateDevice(undefined);
            }
          },
        );
      },
      Math.max(500, proposed - Date.now()),
    );
    return () => {
      active = false;
      clearTimeout(timer);
    };
  }, [clearScope, client, retireDevice, updateDevice, visibleDevice]);

  function run(
    action: () => Promise<void>,
    message: string,
    generation = deviceGeneration.current,
  ) {
    if (busy) return;
    setBusy(true);
    setError(undefined);
    void action()
      .catch(() => {
        if (generation === deviceGeneration.current) setError(message);
      })
      .finally(() => setBusy(false));
  }

  function clearDevice() {
    retireDevice();
    setDevice(undefined);
  }

  function close() {
    grantListGeneration.current += 1;
    clearDevice();
    setStep("closed");
    setQuery("");
    setRegisteringApp(false);
    setPat("");
    setClientSecret("");
    setBotKey("");
    setShowBotKey(false);
    clearScope();
  }

  function chooseMode(next: string) {
    if (next !== "pat" && next !== "app" && next !== "bot") return;
    grantListGeneration.current += 1;
    clearDevice();
    setMode(next);
    clearScope();
  }

  function chooseApp(value: string | null) {
    grantListGeneration.current += 1;
    clearDevice();
    setAppId(value ?? undefined);
    setGrants(undefined);
    setGrantId(undefined);
    clearScope();
  }

  function chooseTeam(enabled: boolean) {
    setTeam(enabled);
    setApps(undefined);
    chooseApp(null);
  }

  function chooseAccount(value: string | null) {
    clearDevice();
    setGrantId(value ?? undefined);
    clearScope();
  }

  function startSignIn() {
    if (!appId || busy) return;
    clearDevice();
    const generation = deviceGeneration.current;
    run(async () => {
      const session = await client("start_device", {
        scope,
        registrationId: appId,
        requestId: crypto.randomUUID(),
        reauthorizeGrantId: activeGrant?.signInRequired
          ? activeGrant.id
          : undefined,
      });
      const attempt = {
        session,
        scope,
        registrationId: appId,
        generation,
        agentId,
        client,
      };
      if (generation === deviceGeneration.current) updateDevice(attempt);
      else cancelGitHubDevice(client, attempt);
    }, "Could not start GitHub sign-in. Confirm that the app has device flow enabled.");
  }

  function loadMoreGrants() {
    if (!appId || !grants?.nextAfter) return;
    const generation = deviceGeneration.current;
    run(async () => {
      const next = await client("list_grants", {
        scope,
        registrationId: appId,
        after: grants.nextAfter,
      });
      if (generation === deviceGeneration.current) {
        setGrants((current) =>
          current && current.nextAfter === grants.nextAfter
            ? { ...next, items: mergeAccounts(current.items, next.items) }
            : current,
        );
      }
    }, "Could not load more accounts for this GitHub App.");
  }

  function edit() {
    if (!selection) return;
    setMode(
      selection.kind === "app" ? (selection.value.bot ? "bot" : "app") : "pat",
    );
    setComputer(
      selection.kind === "empty"
        ? false
        : selection.value.computerAuthentication,
    );
    setPatId(selection.kind === "pat" ? selection.value.grant?.id : undefined);
    setError(undefined);
    setStep("account");
    void client("list_pats", {}).then(setPats, () =>
      setError("Could not load saved access tokens."),
    );
  }

  function createSource(): Source | undefined {
    if (mode === "app" && appId && activeGrant && !activeGrant.signInRequired) {
      return {
        user: {
          registrationScope: scope,
          registrationId: appId,
          grantId: activeGrant.id,
        },
      };
    }
    if (mode === "bot" && /^[1-9]\d{0,18}$/u.test(botAppId) && botKey.trim()) {
      return {
        bot: { appId: BigInt(botAppId), privateKey: textBytes(botKey.trim()) },
      };
    }
    return undefined;
  }

  function loadChoices(repository: bigint | undefined, page: number) {
    const source = createSource();
    if (!source || signInPending) return;
    const generation = deviceGeneration.current;
    run(async () => {
      const result = await client("scope_choices", {
        agentId,
        installationId: repository ?? 0n,
        page,
        ...source,
      });
      if (generation !== deviceGeneration.current) return;
      if (repository) {
        setRepositories((current) =>
          page > 1 && current
            ? {
                ...result,
                repositories: [...current.repositories, ...result.repositories],
              }
            : result,
        );
      } else {
        if (page === 1) {
          setStep("repos");
          setQuery("");
          setInstallationId(undefined);
          setRepositories(undefined);
          setSelectedRepos([]);
          setPermissions([]);
        }
        setInstallations((current) =>
          page > 1 && current
            ? {
                ...result,
                installations: [
                  ...current.installations,
                  ...result.installations,
                ],
              }
            : result,
        );
      }
    }, "Could not load GitHub access. Check the selected account and try again.");
  }

  async function confirmChange(
    requestId: string,
    write: () => Promise<unknown>,
  ) {
    try {
      await write();
    } catch (failure) {
      const observed = await client("integration_result", {
        agentId,
        requestId,
      });
      if (!observed.receipt) throw failure;
    }
    return retrieve();
  }

  function addToken() {
    const token = pat.trim();
    if (!token) return;
    run(async () => {
      const grant = await client("register_pat", {
        requestId: crypto.randomUUID(),
        token: textBytes(token),
      });
      setPat("");
      setPatId(grant.id);
      setPats((current) => ({
        ...current,
        items: [
          grant,
          ...(current?.items.filter((item) => item.id !== grant.id) ?? []),
        ],
      }));
    }, "Could not verify this personal access token. Check it in GitHub and try again.");
  }

  function setComputerAuthentication(enabled: boolean) {
    if (!selection?.revision || selection.kind === "empty") return;
    const requestId = crypto.randomUUID();
    const priorRevision = selection.revision;
    run(async () => {
      setSelection(
        await confirmChange(requestId, () =>
          client("change_pat", {
            agentId,
            priorRevision,
            requestId,
            computerAuthentication: { enabled },
          }),
        ),
      );
    }, "Could not save Computer authentication. Refresh the connection and try again.");
  }

  const patLogin =
    pats?.items.find((item) => item.id === patId)?.login ??
    (selection?.kind === "pat" && selection.value.grant?.id === patId
      ? selection.value.grant?.login
      : undefined);
  function save() {
    if (!selection || signInPending) return;
    const priorRevision = selection.revision;
    const requestId = crypto.randomUUID();
    run(async () => {
      let saved: Selection;
      if (mode === "pat") {
        if (!patId || !patLogin || pat.trim()) return;
        const grantId = patId;
        saved = await confirmChange(requestId, () =>
          client("change_pat", {
            agentId,
            priorRevision,
            requestId,
            select: { grantId, computerAuthentication: computer },
          }),
        );
      } else {
        const source = createSource();
        if (
          !source ||
          !installation ||
          !selectedRepos.length ||
          !permissions.length
        )
          return;
        saved = await confirmChange(requestId, () =>
          client("select_app", {
            ...source,
            agentId,
            priorRevision,
            requestId,
            installationId: installation.id,
            computerAuthentication: computer,
            repositoryAccess: {
              accountId: installation.accountId,
              repositoryIds: selectedRepos.map(BigInt),
              permissions,
            },
          }),
        );
      }
      setSelection(saved);
      close();
    }, "Could not save the connection. Check your GitHub access and try again.");
  }

  function retryLoad() {
    run(
      async () => setSelection(await retrieve()),
      "Could not load the GitHub connection.",
    );
  }

  function disconnect() {
    run(async () => {
      const requestId = crypto.randomUUID();
      setSelection(
        await confirmChange(requestId, () =>
          client("change_pat", {
            agentId,
            requestId,
            priorRevision: selection?.revision,
            disconnect: {},
          }),
        ),
      );
      setDisconnecting(false);
      close();
    }, "Could not disconnect GitHub. Try again.");
  }

  function loadMoreTokens() {
    if (!pats?.nextAfter) return;
    run(async () => {
      const result = await client("list_pats", { after: pats.nextAfter });
      setPats({ ...result, items: mergeAccounts(pats.items, result.items) });
    }, "Could not load saved accounts.");
  }

  function loadMoreApps() {
    if (!apps?.nextAfter) return;
    const generation = deviceGeneration.current;
    run(async () => {
      const result = await client("list_apps", {
        scope,
        after: apps.nextAfter,
      });
      if (generation === deviceGeneration.current) {
        setApps({ ...result, items: mergeAccounts(apps.items, result.items) });
      }
    }, "Could not load GitHub Apps.");
  }

  function registerApp() {
    const generation = deviceGeneration.current;
    run(async () => {
      const app = await client("save_app", {
        scope,
        requestId: crypto.randomUUID(),
        name: appName.trim(),
        clientId: clientId.trim(),
        clientSecret: textBytes(clientSecret),
        replace: undefined,
      });
      if (generation !== deviceGeneration.current) return;
      setClientSecret("");
      setApps((current) => ({
        items: mergeAccounts(current?.items ?? [], [app]),
        nextAfter: current?.nextAfter,
      }));
      chooseApp(app.id);
      setRegisteringApp(false);
    }, "Could not register the app. Check the credentials and your Team role.");
  }

  function chooseInstallation(value: string | null) {
    if (busy || signInPending) return;
    setQuery("");
    setInstallationId(value ?? undefined);
    setRepositories(undefined);
    setSelectedRepos([]);
    setPermissions([]);
    if (value) loadChoices(BigInt(value), 1);
  }

  function choosePermission(
    permission: Wire.GitHubPermission,
    value: string | null,
  ) {
    const access =
      value === String(read)
        ? read
        : value === String(write)
          ? write
          : undefined;
    setPermissions((items) => {
      const rest = items.filter((item) => item.permission !== permission);
      return access === undefined ? rest : [...rest, { permission, access }];
    });
  }

  const actor =
    selection?.kind === "pat"
      ? selection.value.grant?.login
      : selection?.kind === "app"
        ? selection.value.login
        : undefined;
  const deviceURL =
    visibleDevice?.session.pending?.verificationUri ===
    "https://github.com/login/device"
      ? visibleDevice.session.pending.verificationUri
      : undefined;

  return {
    state: {
      actor,
      t,
      mobile,
      step,
      query,
      draftActor: mode === "pat" ? patLogin : installations?.actorLogin,
      chosen:
        repositories?.repositories
          .filter((r) => selectedRepos.includes(String(r.id)))
          .map((r) => r.fullName) ?? [],
      visibleRepos:
        repositories?.repositories.filter((r) =>
          r.fullName.toLowerCase().includes(query.trim().toLowerCase()),
        ) ?? [],
      selection,
      awaitingComputerProfile,
      error,
      busy,
      editing,
      disconnecting,
      mode,
      computer,
      pat,
      pats,
      patId,
      teamId,
      team,
      apps,
      appId,
      registeringApp,
      appName,
      clientId,
      clientSecret,
      grants,
      grantId,
      signInRequired: activeGrant?.signInRequired,
      deviceURL,
      signInPending,
      deviceCode: visibleDevice?.session.pending?.userCode,
      deviceFailed: visibleDevice?.session.failed !== undefined,
      botAppId,
      botKey,
      showBotKey,
      canFindAccess: createSource() !== undefined,
      installations,
      installation,
      installationId,
      repositories,
      selectedRepos,
      permissions,
    },
    actions: {
      edit,
      setStep,
      setQuery,
      close,
      disconnect,
      setDisconnecting,
      retryLoad,
      setComputerAuthentication,
      chooseMode,
      chooseTeam,
      chooseApp,
      chooseAccount,
      chooseInstallation,
      choosePermission,
      startSignIn,
      loadMoreGrants,
      loadMoreApps,
      loadMoreTokens,
      registerApp,
      addToken,
      loadChoices,
      save,
      setComputer,
      setPat,
      setPatId,
      setRegisteringApp,
      setAppName,
      setClientId,
      setClientSecret,
      setShowBotKey,
      setSelectedRepos,
      changeBotAppId: (value: string) => {
        if (busy) return;
        setBotAppId(value);
        clearScope();
      },
      changeBotKey: (value: string) => {
        if (busy) return;
        setBotKey(value);
        clearScope();
      },
      openDeviceURL:
        openExternal && deviceURL
          ? () => {
              void openExternal(deviceURL);
            }
          : undefined,
    },
  };
}
