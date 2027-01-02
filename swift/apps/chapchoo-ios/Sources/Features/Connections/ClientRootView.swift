import SwiftUI
import UIKit

struct ConnectionProgressView: View {
  var serverName: String?

  var body: some View {
    Group {
      if let serverName {
        ChapchooLoading("Connecting to \(serverName)…")
      } else {
        ProgressView().accessibilityLabel("Restoring connection")
      }
    }
    .frame(maxWidth: .infinity, maxHeight: .infinity)
    .chapchooCanvas()
  }
}

struct ClientRootView: View {
  private struct SignInIdentity: Hashable {
    let destination: VerifiedServer
    let expectedAccountID: String?
  }

  private struct ConnectionReturn {
    let scope: SessionScope?
    var successPage: WorkspaceDrawerPage?
  }

  @Environment(\.scenePhase) private var scenePhase
  @Environment(IOSPush.self) private var push
  @State private var model = ClientModel()
  @State private var drawer: WorkspaceDrawerPage?
  @State private var connectionReturn: ConnectionReturn?
  @Environment(\.accessibilityReduceMotion) private var reduceMotion
  @Environment(\.horizontalSizeClass) private var sizeClass

  var body: some View {
    Group {
      switch model.screen {
      case .workspace(let active):
        ClientWorkspaceView(model: model, active: active, drawer: $drawer) { action in
          changeConnection(action, from: active)
        }
        .id(
          WorkspaceIdentity(
            scope: active.scope, workspaceID: active.workspace.id,
            owner: ObjectIdentifier(active.changes)))
      case .launching, .addServer, .serverList, .loading, .signIn, .unavailable, .changed:
        NavigationStack {
          switch model.screen {
          case .launching:
            ConnectionProgressView()
          case .addServer:
            AddServerView(model: model, cancel: backToConnections)
          case .serverList:
            ServerListView(model: model, selected: nil)
          case .signIn(let target):
            ServerSignInView(model: model, target: target, cancel: backToConnections)
              .id(
                SignInIdentity(
                  destination: target.destination, expectedAccountID: target.expectedAccount?.id))
          case .loading(let attempt):
            ConnectionProgressView(serverName: attempt.server.name)
              .toolbar { connectionToolbar }
          case .unavailable(let attempt, let message):
            ContentUnavailableView {
              Label("Connection unavailable", systemImage: "wifi.exclamationmark")
            } description: {
              Text(message)
            } actions: {
              if let attempt {
                if attempt.server.id.scheme == "http" {
                  LocalNetworkActions {
                    Button("Try Again") { model.retry(attempt) }.buttonStyle(
                      ChapchooActionStyle())
                  }
                } else {
                  Button("Try Again") { model.retry(attempt) }.buttonStyle(ChapchooActionStyle())
                }
              }
            }
            .chapchooCanvas()
            .toolbar { connectionToolbar }
          case .changed(let server):
            ServerChangedView(model: model, server: server, showServers: backToConnections)
          case .workspace:
            EmptyView()
          }
        }
      }
    }
    .drawerEdgeSwipe(enabled: sizeClass == .compact && connectionAttempt != nil && drawer == nil) {
      drawer = .navigation
    }
    .accessibilityHidden(showsConnectionDrawer)
    .allowsHitTesting(!showsConnectionDrawer)
    .overlay {
      if showsConnectionDrawer, let attempt = connectionAttempt {
        ConnectionDrawer(
          page: Binding(
            get: { drawer },
            set: { page in
              drawer = page
              if page == nil { connectionReturn?.successPage = nil }
            }), destination: attempt.server.destination,
          account: attempt.account, servers: model.registry.servers,
          connectionAction: switchWhileConnecting,
          manageServers: {
            drawer = nil
            connectionReturn = nil
            model.showServers()
          }
        ) {
          if case .unavailable(_, let message) = model.screen {
            ChapchooRetryNotice(message: message) { model.retry(attempt) }
              .padding(ChapchooTheme.sheetInset)
          } else {
            ChapchooLoading("Connecting to \(attempt.server.name)…")
              .padding(ChapchooTheme.sheetInset)
          }
          Spacer()
        }
      }
    }
    .animation(reduceMotion ? nil : .easeInOut(duration: 0.24), value: drawer != nil)
    .onChange(of: drawerAvailable) {
      if !drawerAvailable { drawer = nil }
    }
    .onChange(of: activeScope) {
      if activeScope != nil, let connectionReturn {
        drawer = sizeClass == .compact ? connectionReturn.successPage : nil
        self.connectionReturn = nil
      }
      routeNotification()
    }
    .onChange(of: sizeClass) {
      if sizeClass == .regular {
        drawer = nil
        connectionReturn?.successPage = nil
      }
    }
    .task {
      model.retireNotifications = push.retire
      model.notificationRegistration = push.registration
      model.start()
    }
    .onChange(of: scenePhase, initial: true) {
      model.setMacRetryActive(scenePhase == .active)
    }
    .onDisappear { model.setMacRetryActive(false) }
    .task(id: push.intent?.id) { routeNotification() }
    .task(id: scenePhase == .active ? activeScope : nil) {
      if scenePhase == .active, let activeScope {
        await model.reconcileInactiveUnread(excluding: activeScope)
      }
    }
    .tint(ChapchooTheme.accentText)
  }

  private func routeNotification() {
    guard let requested = push.intent, activeScope != requested.scope else { return }
    if case .launching = model.screen { return }
    if case .loading = model.screen { return }
    if case .signIn = model.screen { return }
    guard
      let server = model.registry.servers.first(where: {
        $0.destination == requested.scope.destination
      }),
      let account = server.accounts.first(where: { $0.id == requested.scope.accountID })
    else {
      push.unavailable(requested)
      return
    }
    model.select(server, account: account)
  }

  private var activeScope: SessionScope? {
    if case .workspace(let active) = model.screen { return active.scope }
    return nil
  }

  private var drawerAvailable: Bool {
    activeScope != nil || connectionAttempt != nil
  }

  private var connectionAttempt: ClientModel.ConnectionAttempt? {
    switch model.screen {
    case .loading(let attempt): attempt
    case .unavailable(let attempt, _): attempt
    default: nil
    }
  }

  private var showsConnectionDrawer: Bool {
    sizeClass == .compact && drawer != nil && connectionAttempt != nil
  }

  @ToolbarContentBuilder private var connectionToolbar: some ToolbarContent {
    if sizeClass == .compact && connectionAttempt != nil {
      ToolbarItem(placement: .topBarLeading) {
        Button("Open Navigation", systemImage: "line.3.horizontal") { drawer = .navigation }
          .labelStyle(.iconOnly)
      }
    } else {
      ToolbarItem { Button("Servers", action: backToConnections) }
    }
  }

  private func switchWhileConnecting(_ action: WorkspaceConnectionAction) {
    switch action {
    case .select(let server, let account):
      drawer = .navigation
      connectionReturn = ConnectionReturn(scope: connectionReturn?.scope, successPage: .navigation)
      model.select(server, account: account)
    case .addAccount(let server):
      drawer = nil
      model.select(server, addAccount: true)
    case .addServer:
      drawer = nil
      model.showAddServer()
    }
  }

  private func changeConnection(_ action: WorkspaceConnectionAction, from active: ActiveClient) {
    guard model.isCurrent(active) else { return }
    if case .select(let server, let account) = action,
      server.destination == active.scope.destination, account.id == active.account.id
    {
      drawer = .navigation
      return
    }
    connectionReturn = ConnectionReturn(scope: active.scope)
    switchWhileConnecting(action)
  }

  private func backToConnections() {
    let previous = connectionReturn?.scope
    connectionReturn = nil
    guard let previous,
      let server = model.registry.servers.first(where: { $0.destination == previous.destination }),
      let account = server.accounts.first(where: { $0.id == previous.accountID })
    else {
      drawer = nil
      model.showServers()
      return
    }
    connectionReturn = ConnectionReturn(scope: nil, successPage: .connections)
    drawer = .navigation
    model.select(server, account: account)
  }
}

private struct WorkspaceIdentity: Hashable {
  let scope: SessionScope
  let workspaceID: String
  let owner: ObjectIdentifier
}

private struct ClientAuthPanel<Content: View>: View {
  let title: LocalizedStringKey
  @ViewBuilder let content: Content

  var body: some View {
    ScrollView {
      VStack(spacing: 16) {
        AgentMascot(assetKey: "01-retriever", size: 88)
        Text(title).font(.title2.weight(.semibold))
          .accessibilityAddTraits(.isHeader)
        content
      }
      .padding(20)
      .frame(maxWidth: 420)
      .chapchooCard(fill: ChapchooTheme.surface, border: ChapchooTheme.border, radius: 18)
      .padding(ChapchooTheme.contentPadding)
      .frame(maxWidth: .infinity)
    }
    .chapchooCanvas()
  }
}

private struct AddServerView: View {
  let model: ClientModel
  let cancel: () -> Void
  @State private var address = ""
  @State private var pairing = false
  @FocusState private var addressFocused: Bool

  var body: some View {
    ClientAuthPanel(title: "Add Server") {
      VStack(alignment: .leading, spacing: 16) {
        Button("Pair a Mac", systemImage: "qrcode.viewfinder") {
          addressFocused = false
          pairing = true
        }
        .buttonStyle(ChapchooActionStyle(emphasis: .secondary))
        .disabled(model.isWorking)
        .sheet(isPresented: $pairing) { PairMacView(model: model).chapchooSheet() }
        VStack(alignment: .leading, spacing: 6) {
          Text("Server address").font(.subheadline.weight(.semibold))
          TextField("https://chapchoo.example.com", text: $address)
            .textContentType(.URL)
            .keyboardType(.URL)
            .autocorrectionDisabled()
            .textInputAutocapitalization(.never)
            .accessibilityLabel("Server address")
            .accessibilityIdentifier("server-address")
            .focused($addressFocused)
            .onSubmit(verify)
            .chapchooField()
            .contentShape(.rect)
            .simultaneousGesture(TapGesture().onEnded { addressFocused = true })
        }
        if usesHTTP {
          Label("HTTP connections are not recommended.", systemImage: "exclamationmark.triangle")
            .font(.footnote)
            .foregroundStyle(ChapchooTheme.warning)
            .accessibilityIdentifier("http-warning")
        }
        if let notice = model.notice {
          ChapchooNotice(message: notice)
        }
        if usesHTTP && model.notice != nil {
          LocalNetworkActions { verifyButton }
          cancelButton
        } else {
          ChapchooActionPair {
            cancelButton
          } trailing: {
            verifyButton
          }
        }
      }
    }
  }

  @ViewBuilder private var cancelButton: some View {
    if !model.registry.servers.isEmpty {
      Button("Cancel", action: cancel)
        .buttonStyle(ChapchooActionStyle(emphasis: .secondary))
    }
  }

  private var verifyButton: some View {
    Button(action: verify) {
      HStack(spacing: ChapchooMetrics.smallSpacing) {
        if model.isWorking { ProgressView().controlSize(.small) }
        Text("Verify Server")
      }
    }
    .buttonStyle(ChapchooActionStyle())
    .disabled(model.isWorking || address.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
  }

  private var usesHTTP: Bool {
    address.trimmingCharacters(in: .whitespacesAndNewlines).lowercased().hasPrefix("http://")
  }

  private func verify() {
    guard !model.isWorking, !address.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
    else { return }
    addressFocused = false
    model.verify(address)
  }
}

private struct ServerSignInView: View {
  private enum Field {
    case email, password
  }

  let model: ClientModel
  let target: ClientModel.SignIn
  let cancel: () -> Void
  @State private var email = ""
  @State private var password = ""
  @FocusState private var focusedField: Field?

  private var signInEmail: String { target.expectedAccount?.email ?? email }

  private var emailField: Binding<String> {
    target.expectedAccount.map { .constant($0.email) } ?? $email
  }

  var body: some View {
    ClientAuthPanel(title: "Sign In") {
      VStack(alignment: .leading, spacing: 16) {
        Label(target.destination.address.absoluteString, systemImage: "checkmark.circle")
          .foregroundStyle(ChapchooTheme.quiet)
        VStack(alignment: .leading, spacing: 6) {
          Text("Email").font(.subheadline.weight(.semibold))
          TextField("Email", text: emailField)
            .textContentType(.username)
            .keyboardType(.emailAddress)
            .textInputAutocapitalization(.never)
            .autocorrectionDisabled()
            .disabled(target.expectedAccount != nil)
            .focused($focusedField, equals: .email)
            .submitLabel(.next)
            .onSubmit { focusedField = .password }
            .chapchooField()
            .contentShape(.rect)
            .simultaneousGesture(
              TapGesture().onEnded {
                if target.expectedAccount == nil { focusedField = .email }
              })
        }
        VStack(alignment: .leading, spacing: 6) {
          Text("Password").font(.subheadline.weight(.semibold))
          SecureField("Password", text: $password)
            .textContentType(.password)
            .focused($focusedField, equals: .password)
            .submitLabel(.go)
            .onSubmit(signIn)
            .chapchooField()
            .contentShape(.rect)
            .simultaneousGesture(TapGesture().onEnded { focusedField = .password })
        }
        if let notice = model.notice { ChapchooNotice(message: notice) }
        HStack {
          Button("Cancel", action: cancel)
            .buttonStyle(ChapchooActionStyle(emphasis: .secondary))
          Spacer()
          Button(action: signIn) {
            if model.isWorking { ProgressView() } else { Text("Sign In") }
          }
          .buttonStyle(ChapchooActionStyle())
          .disabled(model.isWorking || signInEmail.isEmpty || password.isEmpty)
        }
      }
      .frame(maxWidth: .infinity, alignment: .leading)
    }
    .onAppear {
      focusedField = target.expectedAccount == nil ? .email : .password
    }
  }

  private func signIn() {
    guard !signInEmail.isEmpty, !password.isEmpty, !model.isWorking else { return }
    focusedField = nil
    let submitted = password
    password = ""
    model.signIn(target, email: signInEmail, password: submitted)
  }
}

private struct ServerChangedView: View {
  let model: ClientModel
  let server: SavedServer
  let showServers: () -> Void
  @State private var confirm = false

  var body: some View {
    ContentUnavailableView {
      Label("Server changed", systemImage: "exclamationmark.shield")
    } description: {
      Text("Verify the replacement and sign in again to continue.")
    } actions: {
      if let notice = model.notice { Text(notice).foregroundStyle(.secondary) }
      Button("Replace Connection") { confirm = true }.disabled(model.isWorking)
      Button("Servers", action: showServers)
    }
    .confirmationDialog("Replace this connection?", isPresented: $confirm) {
      Button("Replace and Sign In", role: .destructive) { model.replace(server) }
    }
  }
}

private struct ServerListView: View {
  let model: ClientModel
  let selected: VerifiedServer?
  var onSelect: () -> Void = {}
  @State private var editing: SavedServer?

  var body: some View {
    ChapchooSheetBody {
      VStack(alignment: .leading, spacing: 12) {
        if let notice = model.notice { ChapchooNotice(message: notice) }
        ForEach(model.registry.servers) { server in
          HStack(spacing: 8) {
            Button {
              onSelect()
              if server.destination != selected { model.select(server) }
            } label: {
              HStack(spacing: 12) {
                Image(systemName: server.isMac ? "desktopcomputer" : "server.rack")
                  .frame(width: 40, height: 40)
                  .background(ChapchooTheme.surface, in: .rect(cornerRadius: 10))
                VStack(alignment: .leading, spacing: 4) {
                  Text(server.name).font(.subheadline.weight(.semibold))
                  Text(server.displayAddress).font(.caption).foregroundStyle(ChapchooTheme.quiet)
                    .lineLimit(1)
                }
                Spacer(minLength: 0)
              }
              .frame(minHeight: 44)
              .contentShape(.rect)
            }
            .buttonStyle(.plain)
            .accessibilityAddTraits(server.destination == selected ? .isSelected : [])
            Button("Manage", systemImage: "ellipsis") { editing = server }
              .labelStyle(.iconOnly)
              .buttonStyle(ChapchooActionStyle(emphasis: .quiet))
          }
          .padding(12)
          .chapchooCard(
            fill: server.destination == selected ? ChapchooTheme.selected : ChapchooTheme.canvas
          )
        }
      }
    }
    .sheet(item: $editing) { server in
      NavigationStack {
        ServerEditor(model: model, initial: server, onSelect: onSelect)
      }
      .chapchooSheet()
    }
    .navigationTitle("Servers")
    .toolbar {
      Button("Add Server", systemImage: "plus") {
        onSelect()
        model.showAddServer()
      }
    }
  }
}

private struct ServerEditor: View {
  let model: ClientModel
  let initial: SavedServer
  let onSelect: () -> Void
  @Environment(\.dismiss) private var dismiss
  @State private var name = ""
  @State private var removeServer = false

  private var server: SavedServer {
    model.registry.servers.first(where: { $0.id == initial.id }) ?? initial
  }

  var body: some View {
    ChapchooSheetForm {
      Section("Connection") {
        TextField("Name", text: $name)
        Text(server.displayAddress).font(.footnote).foregroundStyle(.secondary)
        if let mac = server.destination.mac {
          LabeledContent("Device ID", value: String(mac.registration.relayText.prefix(8)))
        }
        Button("Rename") { model.rename(server, to: name) }
          .buttonStyle(ChapchooActionStyle(emphasis: .secondary))
          .disabled(
            name.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty || name == server.name)
      }
      .listRowBackground(ChapchooTheme.surface)
      Section("Accounts") {
        ForEach(server.accounts) { account in
          Button(account.email) {
            dismiss()
            onSelect()
            model.select(server, account: account)
          }
          .contextMenu {
            if !server.isMac {
              Button("Sign Out") {
                dismiss()
                onSelect()
                model.signOut(account, of: server, removeAccount: false)
              }
              Button("Remove Account", role: .destructive) {
                dismiss()
                onSelect()
                model.signOut(account, of: server, removeAccount: true)
              }
            }
          }
        }
        if !server.isMac {
          Button("Add Account", systemImage: "person.badge.plus") {
            dismiss()
            onSelect()
            model.select(server, addAccount: true)
          }
        }
      }
      .listRowBackground(ChapchooTheme.surface)
      Button("Remove Server", role: .destructive) { removeServer = true }
        .listRowBackground(ChapchooTheme.dangerSoft)
    }
    .onAppear { name = server.name }
    .navigationTitle("Manage Server")
    .navigationBarTitleDisplayMode(.inline)
    .toolbar { Button("Done") { dismiss() } }
    .confirmationDialog("Remove this server from Chapchoo?", isPresented: $removeServer) {
      Button("Remove Server", role: .destructive) {
        dismiss()
        onSelect()
        model.remove(server)
      }
    }
  }
}

private struct ClientWorkspaceView: View {
  @Environment(\.scenePhase) private var scenePhase
  @Environment(IOSPush.self) private var push
  let model: ClientModel
  let active: ActiveClient
  @Binding var drawer: WorkspaceDrawerPage?
  let changeConnection: (WorkspaceConnectionAction) -> Void
  @Environment(\.horizontalSizeClass) private var sizeClass
  @State private var agentList: WorkspaceAgentRead
  @State private var selected: ClientAgent?
  @State private var explicitChatVisit = false
  @State private var restoring: String?
  @State private var servers = false
  @State private var creating = false
  @State private var notificationSettings = false
  @State private var openedNotification: OpenedNotification?
  @State private var notificationIssue: NotificationIssue?

  private enum NotificationIssue {
    case retry(UUID, String)
    case terminal(String)

    var message: String {
      switch self {
      case .retry(_, let message), .terminal(let message): message
      }
    }

    var retryID: UUID? {
      if case .retry(let id, _) = self { return id }
      return nil
    }
  }

  init(
    model: ClientModel, active: ActiveClient, drawer: Binding<WorkspaceDrawerPage?>,
    changeConnection: @escaping (WorkspaceConnectionAction) -> Void
  ) {
    self.model = model
    self.active = active
    _drawer = drawer
    self.changeConnection = changeConnection
    _agentList = State(initialValue: WorkspaceAgentRead(active: active, session: model))
    _creating = State(initialValue: model.creations[active] != nil)
    let saved = model.registry.selection?.conversationAgentID
    _restoring = State(initialValue: saved)
  }

  var body: some View {
    HStack(spacing: 0) {
      if sizeClass == .regular {
        serverSwitcher
          .frame(width: ChapchooMetrics.touchTarget + 8)
      }
      workspace
    }
    .drawerEdgeSwipe(enabled: sizeClass == .compact && drawer == nil) {
      drawer = .navigation
    }
    .accessibilityHidden(showsDrawer)
    .allowsHitTesting(!showsDrawer)
    .overlay {
      if showsDrawer {
        WorkspaceNavigationDrawer(
          page: $drawer, scope: active.scope, account: active.account,
          servers: model.registry.servers, state: agentList.state,
          notifications: agentList.notifications, unreadTotals: model.unreadTotals,
          currentAgentID: selected?.id ?? restoring,
          showHome: closeChat, openAgent: openAgent, connectionAction: changeConnection,
          manageServers: {
            drawer = nil
            servers = true
          },
          reloadAgents: { Task { await load() } }
        )
      }
    }
    .sheet(isPresented: $servers) {
      NavigationStack {
        ServerListView(model: model, selected: active.scope.destination) { servers = false }
          .toolbar { Button("Done") { servers = false } }
      }
      .chapchooSheet()
    }
    .sheet(isPresented: $creating) {
      CreateAgentView(active: active, creations: model.creations) { id in
        Task { await load(selecting: id) }
      }
      .chapchooSheet()
    }
    .sheet(isPresented: $notificationSettings) {
      IOSPushSettings(active: active)
        .chapchooSheet()
    }
    .alert(
      "Notifications",
      isPresented: Binding(
        get: { notificationIssue != nil },
        set: { if !$0 { notificationIssue = nil } }
      )
    ) {
      if let id = notificationIssue?.retryID {
        Button("Try Again") { push.retryOpen(id) }
        Button("Cancel", role: .cancel) { push.finish(id) }
      } else {
        Button("Done") { notificationIssue = nil }
      }
    } message: {
      Text(notificationIssue?.message ?? "")
    }
    .onChange(of: selected?.id) {
      if let selected, restoring != selected.id { restoring = nil }
      if selected != nil || restoring == nil {
        model.rememberChat(selected?.id, in: active)
      }
    }
    .task(id: scenePhase) {
      if scenePhase == .active { await active.changes.watch(active, session: model) }
    }
    .task(id: scenePhase) {
      if scenePhase == .active {
        await push.refresh(active)
        await push.reconcileToken(active)
      }
    }
    .task(id: push.token) { await push.reconcileToken(active) }
    .task(id: openingID) {
      guard let intent = push.intent, intent.scope == active.scope, openingID == intent.id,
        notificationIssue?.retryID != intent.id, openedNotification?.id != intent.id
      else { return }
      notificationIssue = nil
      openedNotification = nil
      await openNotification(intent)
    }
    .task { await model.refreshMembership(active) }
    .task {
      for await _ in active.changes.updates(.navigation) { await load() }
    }
    .task(id: scenePhase) {
      guard scenePhase == .active else { return }
      for await _ in active.changes.updates(.notifications) {
        await agentList.refreshNotifications()
      }
    }
    .task {
      if let restoring { await restore(restoring) }
    }
  }

  private var workspace: some View {
    // Keep one detail subtree mounted across width changes and peer selections.
    NavigationSplitView(preferredCompactColumn: .constant(.detail)) {
      regularNavigation
    } detail: {
      workspaceContent
        .navigationBarBackButtonHidden(sizeClass == .compact)
    }
  }

  @ViewBuilder private var workspaceContent: some View {
    if let selected {
      AgentChatView(
        active: active, agent: selected, session: model,
        didRefreshAgent: { Task { await load() } }, leaveChat: closeChat,
        openNavigation: { drawer = .navigation },
        navigationVisible: showsDrawer, explicitVisit: explicitChatVisit,
        notification: openedNotification,
        finishNotification: finishNotification
      )
      .id(selected.id)
    } else if let restoring {
      if case .failed(let message) = agentList.restoration {
        ContentUnavailableView {
          Label("Conversation unavailable", systemImage: "exclamationmark.circle")
        } description: {
          Text(message)
        } actions: {
          Button("Try Again") { Task { await restore(restoring) } }.buttonStyle(
            ChapchooActionStyle())
          Button("Agents", action: closeChat)
        }
      } else {
        ChapchooLoading("Opening conversation…")
      }
    } else {
      home
    }
  }

  private var regularNavigation: some View {
    List {
      Button(action: closeChat) {
        Label("Home", systemImage: "house")
      }
      .accessibilityAddTraits(selected == nil && restoring == nil ? .isSelected : [])
      .listRowBackground(selected == nil && restoring == nil ? ChapchooTheme.selected : nil)

      switch agentList.state {
      case .loading:
        ChapchooLoading("Loading Agents…")
      case .failed(let message):
        ChapchooRetryNotice(message: message) { Task { await load() } }
      case .loaded(let agents):
        ForEach(agents) { agent in
          let isSelected = (selected?.id ?? restoring) == agent.id
          Button {
            if !isSelected { openAgent(agent) }
          } label: {
            HStack(spacing: ChapchooMetrics.smallSpacing) {
              Label {
                Text(agent.name)
              } icon: {
                AgentMascot(assetKey: agent.mascot, size: 28)
              }
              Spacer(minLength: 0)
              ChapchooUnreadBadge(
                count: agentList.notifications[agent.id]?.unreadCount ?? 0,
                muted: agentList.notifications[agent.id]?.muted ?? false)
            }
          }
          .accessibilityAddTraits(isSelected ? .isSelected : [])
          .listRowBackground(isSelected ? ChapchooTheme.selected : nil)
        }
      }
    }
    .listStyle(.sidebar)
    .navigationTitle("Chapchoo")
    .navigationBarTitleDisplayMode(.inline)
    .toolbar {
      ToolbarItem(placement: .topBarLeading) {
        Button("Servers", systemImage: "server.rack") { servers = true }
      }
      ToolbarItem(placement: .topBarTrailing) { workspaceMenu }
    }
  }

  private var home: some View {
    Group {
      switch agentList.state {
      case .failed(let failure):
        ContentUnavailableView {
          Label("Agents unavailable", systemImage: "exclamationmark.circle")
        } description: {
          Text(failure)
        } actions: {
          Button("Try Again") { Task { await load() } }.buttonStyle(ChapchooActionStyle())
        }
      case .loaded(let agents):
        ScrollView {
          VStack(alignment: .leading, spacing: 20) {
            listHeading(isEmpty: agents.isEmpty)
            if agents.isEmpty {
              emptyAgents
            } else {
              Text("• Agent companions")
                .font(.caption).foregroundStyle(ChapchooTheme.quiet)
              LazyVGrid(
                columns: sizeClass == .compact
                  ? [GridItem(.flexible())] : [GridItem(.adaptive(minimum: 270), spacing: 16)],
                spacing: 16
              ) {
                ForEach(agents) { agent in
                  AgentListCard(agent: agent) { openAgent(agent) }
                }
              }
              Divider().padding(.top, 12)
              Button("Add a companion", systemImage: "plus") { creating = true }
                .buttonStyle(ChapchooActionStyle(emphasis: .quiet))
            }
          }
          .padding(ChapchooTheme.contentPadding)
        }
        .refreshable { await load() }
      case .loading:
        ChapchooLoading("Loading Agents…")
      }
    }
    .chapchooCanvas()
    .navigationTitle("Chapchoo")
    .navigationBarTitleDisplayMode(.inline)
    .toolbar {
      if sizeClass == .compact {
        ToolbarItem(placement: .topBarLeading) {
          Button("Open Navigation", systemImage: "line.3.horizontal") { drawer = .navigation }
            .labelStyle(.iconOnly)
        }
        ToolbarItem(placement: .topBarTrailing) { workspaceMenu }
      }
    }
  }

  private var workspaceMenu: some View {
    Menu("Workspace", systemImage: "person.2") {
      Text(active.account.email)
      Button("Notifications", systemImage: "bell") { notificationSettings = true }
      Picker(
        "Workspace",
        selection: Binding(
          get: { active.workspace },
          set: { model.selectWorkspace($0, in: active) }
        )
      ) {
        ForEach(active.workspaces) { workspace in
          Text(workspace.name).tag(workspace)
        }
      }
    }
  }

  private func listHeading(isEmpty: Bool) -> some View {
    VStack(alignment: .leading, spacing: 8) {
      Text(active.workspace.name).font(.subheadline).foregroundStyle(ChapchooTheme.quiet)
      HStack {
        Text("Agents").font(.title.weight(.semibold))
        Spacer(minLength: 8)
        if !isEmpty {
          Button("New Agent", systemImage: "plus") { creating = true }
            .buttonStyle(ChapchooActionStyle())
        }
      }
    }
  }

  private var emptyAgents: some View {
    VStack(spacing: 12) {
      AgentMascot(assetKey: "01-retriever", size: 112)
      Text("No Agents").font(.title2.weight(.semibold))
      Text("Create your first Agent to start a conversation.")
        .font(.subheadline).foregroundStyle(ChapchooTheme.quiet)
      Button("New Agent", systemImage: "plus") { creating = true }
        .buttonStyle(ChapchooActionStyle())
        .padding(.top, 8)
    }
    .multilineTextAlignment(.center)
    .frame(maxWidth: .infinity)
    .padding(.vertical, 40)
  }

  private var serverSwitcher: some View {
    ScrollView {
      VStack(spacing: 4) {
        ForEach(model.registry.servers) { server in
          ForEach(server.accounts) { account in
            let selected =
              server.destination == active.scope.destination && account.id == active.scope.accountID
            Button {
              if !selected { model.select(server, account: account) }
            } label: {
              Text((String(server.name.prefix(1)) + String(account.email.prefix(1))).uppercased())
                .font(.subheadline.weight(.semibold))
                .frame(width: 28, height: 28)
                .background(ChapchooTheme.surface, in: .rect(cornerRadius: 8))
                .frame(width: ChapchooMetrics.touchTarget, height: ChapchooMetrics.touchTarget)
                .background(
                  selected ? ChapchooTheme.selected : .clear,
                  in: .rect(cornerRadius: ChapchooMetrics.controlRadius)
                )
                .overlay(alignment: .topTrailing) {
                  ChapchooUnreadBadge(
                    count: model.unreadTotals[
                      SessionScope(destination: server.destination, accountID: account.id)] ?? 0)
                }
            }
            .accessibilityLabel("\(server.name) · \(account.email)")
            .accessibilityAddTraits(selected ? .isSelected : [])
            .help("\(server.name) · \(account.email)")
          }
        }
        Button {
          model.showAddServer()
        } label: {
          Image(systemName: "plus")
            .frame(width: ChapchooMetrics.touchTarget, height: ChapchooMetrics.touchTarget)
        }
        .accessibilityLabel("Add Server")
        .help("Add Server")
      }
      .buttonStyle(.plain)
      .padding(4)
    }
    .scrollIndicators(.hidden)
    .background(ChapchooTheme.navigation)
    .overlay(alignment: .trailing) {
      LinearGradient(
        colors: [.clear, ChapchooTheme.border, ChapchooTheme.border, .clear],
        startPoint: .top, endPoint: .bottom
      )
      .frame(width: 1)
      .padding(.vertical, 4)
      .allowsHitTesting(false)
    }
  }

  private func load(selecting selectedID: String? = nil) async {
    guard let results = await agentList.refresh() else { return }
    if let selected, !results.contains(where: { $0.id == selected.id }) {
      model.reads.clear(AgentReadScope(active, agentID: selected.id))
      closeChat()
    }
    if let id = selectedID ?? selected?.id, let agent = results.first(where: { $0.id == id }) {
      selected = agent
      if selectedID != nil {
        restoring = nil
      }
    }
  }

  private func restore(_ id: String) async {
    await agentList.restore(id)
    guard !Task.isCancelled, restoring == id else { return }
    switch agentList.restoration {
    case .found(let agent):
      selected = agent
      restoring = nil
    case .none:
      closeChat()
    case .opening, .failed:
      break
    }
  }

  private var showsDrawer: Bool { sizeClass == .compact && drawer != nil }

  private func cancelNotification() {
    if let intent = push.intent, intent.scope == active.scope, intent.reply == nil {
      push.finish(intent.id)
    }
    openedNotification = nil
  }

  private func openAgent(_ agent: ClientAgent) {
    restoring = nil
    cancelNotification()
    explicitChatVisit = true
    selected = agent
  }

  private func closeChat() {
    restoring = nil
    explicitChatVisit = false
    cancelNotification()
    selected = nil
    model.rememberChat(nil, in: active)
  }

  private var openingID: UUID? {
    guard let intent = push.intent else { return nil }
    if intent.reply == nil && scenePhase != .active { return nil }
    return intent.id
  }

  private func finishNotification(_ id: UUID, visible: Bool) {
    guard openedNotification?.id == id else { return }
    openedNotification = nil
    guard let intent = push.intent, intent.id == id, intent.finishesOnVisibility else { return }
    if visible {
      push.finish(id)
    } else {
      notificationIssue = .retry(id, String(localized: "Conversation unavailable"))
    }
  }

  private func openNotification(_ intent: IOSPush.Intent) async {
    let target = intent.notification
    if active.workspace.id != target.teamId {
      guard let workspace = active.workspaces.first(where: { $0.id == target.teamId }) else {
        push.unavailable(intent)
        notificationIssue = .terminal(
          String(localized: "This notification is no longer available."))
        return
      }
      model.selectWorkspace(workspace, in: active)
      return
    }
    do {
      let (agent, snapshot, page) = try await loadNotification(
        connected: { intent.reply != nil || active.changes.connected },
        request: { try await active.notificationTarget(target) })
      try Task.checkCancellation()
      guard push.intent?.id == intent.id, model.isCurrent(active) else { return }
      if target.kind == .permission, !target.stillDeliverable {
        notificationIssue = .terminal(String(localized: "This permission request expired."))
      }
      restoring = nil
      explicitChatVisit = false
      drawer = nil
      openedNotification = OpenedNotification(id: intent.id, target: target, page: page)
      selected = agent
      if let reply = try intent.reply?.claimForDelivery(
        snapshotID: snapshot.capture.hasSnapshotID ? snapshot.capture.snapshotID : nil)
      {
        _ = try await active.sendSavedReply(reply.draft, snapshot: snapshot)
        try reply.remove()
      }
      if !intent.finishesOnVisibility { push.finish(intent.id) }
    } catch is CancellationError {
      return
    } catch ClientFailure.sessionExpired {
      model.reauthenticate(active)
    } catch {
      guard !Task.isCancelled, model.isCurrent(active), push.intent?.id == intent.id else { return }
      if intent.reply == nil, ClientModel.canReconnect(error) || uncertainClientResult(error) {
        notificationIssue = .retry(intent.id, String(localized: "Connection unavailable"))
        return
      }
      push.finish(intent.id)
      notificationIssue = .terminal(
        intent.reply == nil
          ? String(localized: "This notification is no longer available.")
          : String(localized: "Check the saved reply before sending it again."))
    }
  }
}

private struct AgentListCard: View {
  let agent: ClientAgent
  let open: () -> Void

  var body: some View {
    let palette = AgentColors(agent.palette)
    Button(action: open) {
      HStack(spacing: 16) {
        AgentMascot(assetKey: agent.mascot, size: 120)
        VStack(alignment: .leading, spacing: 4) {
          Text(agent.name).font(.title2.weight(.semibold))
          Text("@\(agent.handle)").font(.subheadline).opacity(0.8)
          if let computer = agent.computer {
            if computer.connector == .connected || computer.connector == .disconnected {
              HStack(spacing: 6) {
                Circle().frame(width: 6, height: 6)
                Text(computer.connector == .connected ? "Connected" : "Disconnected")
              }
              .font(.caption)
              .padding(.top, 4)
            }
            Text(computerStatus(computer)).font(.caption2).opacity(0.8)
          }
          HStack(spacing: 6) {
            Text("Open").font(.subheadline)
            Image(systemName: "chevron.right")
              .font(.caption2).frame(width: 24, height: 24)
              .foregroundStyle(palette.surface)
              .background(palette.ink, in: .circle)
          }
          .padding(.top, 8)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
      }
      .foregroundStyle(palette.ink)
      .padding(16)
      .frame(minHeight: 176)
      .chapchooCard(fill: palette.surface, border: palette.border, radius: 28)
    }
    .buttonStyle(.plain)
    .accessibilityLabel(agent.name)
    .accessibilityIdentifier("home-agent-\(agent.id)")
  }
}

private struct LocalNetworkActions<Action: View>: View {
  @ViewBuilder let action: Action
  @Environment(\.openURL) private var openURL

  var body: some View {
    ChapchooStack(gap: .group) {
      Text("If local network access is disabled, allow it for Chapchoo in Settings.")
        .font(.footnote)
        .foregroundStyle(ChapchooTheme.muted)
      ChapchooActionPair {
        Button("Open Settings") {
          if let settings = URL(string: UIApplication.openSettingsURLString) { openURL(settings) }
        }
        .buttonStyle(ChapchooActionStyle(emphasis: .secondary))
      } trailing: {
        action
      }
    }
  }

}
