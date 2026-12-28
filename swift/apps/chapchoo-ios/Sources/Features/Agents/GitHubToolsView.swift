import SwiftUI

struct GitHubToolsView: View {
  @Environment(\.dismiss) private var dismiss
  @State private var model: GitHubToolsModel
  private enum Step { case summary, account, repositories, permissions, review }
  @State private var step: Step = .summary
  @State private var query = ""
  private var editing: Bool { step != .summary }
  @State private var disconnecting = false
  @State private var registeringApp = false
  @State private var showingPrivateKey = false
  @Environment(\.openURL) private var openURL

  init(active: ActiveClient, agent: ClientAgent) {
    _model = State(initialValue: GitHubToolsModel(active: active, agent: agent))
  }

  var body: some View {
    ChapchooSheetBody {
      VStack(alignment: .leading, spacing: ChapchooTheme.contentPadding) {
        if let error = model.error { ChapchooNotice(message: error) }
        if let connection = model.connection {
          if editing {
            editor
          } else {
            connectionSummary(connection)
            ChapchooActionPair {
              if connection.isConnected {
                Button("Disconnect", role: .destructive) { disconnecting = true }
                  .buttonStyle(ChapchooActionStyle(emphasis: .destructive))
              }
            } trailing: {
              Button(connection.isConnected ? "Edit Connection" : "Connect GitHub") {
                model.startEditing()
                step = .account
                Task { await model.loadCatalog() }
              }
              .buttonStyle(ChapchooActionStyle())
            }
            .disabled(model.busy)
          }
        } else if model.busy {
          ProgressView("Loading GitHub connection…")
            .frame(maxWidth: .infinity)
        } else {
          Button("Load GitHub Connection") { Task { await model.load() } }
            .buttonStyle(ChapchooActionStyle(emphasis: .secondary))
        }
      }
    }
    .navigationTitle("GitHub")
    .navigationBarTitleDisplayMode(.inline)
    .toolbar {
      Button("Close", systemImage: "xmark") { dismiss() }
        .accessibilityIdentifier("github-close")
        .disabled(model.busy)
    }
    .interactiveDismissDisabled(model.busy)
    .task {
      await model.load()
      if case .disconnected = model.connection {
        model.startEditing()
        step = .account
        await model.loadCatalog()
      }
    }
    .task(id: model.awaitingComputerProfile && !editing) {
      if !editing { await model.observeComputerProfile() }
    }
    .task(id: model.device?.session.id) {
      if let id = model.device?.session.id { await model.observeDevice(id: id) }
    }
    .onDisappear {
      model.retireDevice()
      model.clearSecrets()
    }
    .confirmationDialog("Disconnect GitHub?", isPresented: $disconnecting) {
      Button("Disconnect", role: .destructive) { Task { await model.disconnect() } }
    } message: {
      Text("Only this agent’s GitHub connection will be disconnected.")
    }
  }

  @ViewBuilder
  private func connectionSummary(_ connection: GitHubToolsModel.Connection) -> some View {
    VStack(alignment: .leading, spacing: ChapchooMetrics.smallSpacing) {
      switch connection {
      case .disconnected:
        Text("Connect GitHub so this agent can work with your repositories.")
      case .token(let binding, _):
        Text("This agent acts as @\(binding.grant.login).")
        Text("The personal access token determines repository access and permissions.")
          .foregroundStyle(ChapchooTheme.muted)
        if !editing { currentComputerAuthentication(binding.computerAuthentication) }
      case .app(let binding, _):
        if case .bot = binding.source {
          Text("This agent acts as the GitHub bot @\(binding.login).")
        } else {
          Text("This agent acts as @\(binding.login).")
        }
        LabeledContent("Repositories", value: "\(binding.repositoryAccess.repositoryIds.count)")
        if !editing { currentComputerAuthentication(binding.computerAuthentication) }
      }
    }
    .frame(maxWidth: .infinity, alignment: .leading)
    .padding(ChapchooTheme.contentPadding)
    .chapchooCard(fill: ChapchooTheme.surface)
  }

  private func currentComputerAuthentication(_ enabled: Bool) -> some View {
    VStack(alignment: .leading, spacing: ChapchooMetrics.smallSpacing) {
      Toggle(
        "Use GitHub authentication on this Computer",
        isOn: Binding(
          get: { enabled },
          set: { value in Task { await model.setComputerAuthentication(value) } }
        )
      )
      .disabled(model.busy)
      Text("Git, GitHub CLI, and other programs run by this agent can use the credential.")
        .font(.footnote)
        .foregroundStyle(ChapchooTheme.muted)
      if model.awaitingComputerProfile {
        Text("Saved. Applies before the next task when the Computer is ready.")
          .font(.footnote)
          .foregroundStyle(ChapchooTheme.muted)
      }
    }
  }

  private var editor: some View {
    @Bindable var form = model
    return VStack(alignment: .leading, spacing: ChapchooTheme.contentPadding) {
      if step != .account {
        HStack {
          VStack(alignment: .leading) {
            if model.mode == .token {
              if let login = model.tokenLogin {
                Text("@\(login)").fontWeight(.semibold)
              }
            } else {
              Text("@\(model.actor)").fontWeight(.semibold)
            }
            Text(method).font(.caption).foregroundStyle(ChapchooTheme.muted)
          }
          Spacer()
          Button("Change account") { step = .account }
            .buttonStyle(ChapchooActionStyle(emphasis: .secondary))
        }
        Divider()
      }
      switch step {
      case .summary: EmptyView()
      case .account:
        Text("How should this agent act on GitHub?").font(.headline)
        methodChoice(.token, "Personal access token")
        methodChoice(.user, "Personal GitHub App · OAuth")
        if model.allowsTeamRegistration {
          methodChoice(.user, "Team GitHub App · OAuth", team: true)
        }
        methodChoice(.bot, "GitHub App installation")
        Divider()
        switch model.mode {
        case .token:
          tokenFields
        case .user: userFields
        case .bot: botFields
        }
      case .repositories:
        repositoryFields
      case .permissions:
        scopeSummary
      case .review:
        if model.mode == .token {
          Text("Existing token permissions").font(.headline)
          Text("The agent uses the permissions and repositories granted by the token.")
        } else {
          scopeSummary
        }
        Divider()
        Toggle("Use GitHub authentication on this Computer", isOn: $form.computerAuthentication)
        Text("Git, GitHub CLI, and other programs run by this agent can use the credential.")
          .font(.footnote)
          .foregroundStyle(ChapchooTheme.muted)
      }
      Divider()
      ChapchooActionPair {
        previousAction
      } trailing: {
        nextAction
      }
    }
    .disabled(model.busy)
  }

  @ViewBuilder private var previousAction: some View {
    if step != .account {
      Button("Back") {
        switch step {
        case .permissions: step = .repositories
        case .review: step = model.mode == .token ? .account : .permissions
        default: step = .account
        }
      }
      .buttonStyle(ChapchooActionStyle(emphasis: .secondary))
    } else {
      Button("Cancel", role: .cancel) {
        showingPrivateKey = false
        registeringApp = false
        model.clearScope()
        model.clearSecrets()
        step = .summary
        model.retireDevice()
        if model.connection?.isConnected != true { dismiss() }
      }
      .buttonStyle(ChapchooActionStyle(emphasis: .secondary))
    }
  }

  @ViewBuilder private var nextAction: some View {
    switch step {
    case .summary: EmptyView()
    case .account where model.mode != .token:
      Button("Find Available GitHub Access") {
        Task {
          await model.discoverInstallations()
          if model.error == nil {
            query = ""
            step = .repositories
          }
        }
      }.buttonStyle(ChapchooActionStyle(emphasis: .primary))
        .disabled(!model.canDiscover || model.device != nil)
    case .repositories:
      Button("Token permissions") { step = .permissions }
        .buttonStyle(ChapchooActionStyle(emphasis: .primary))
        .disabled(model.repositoryIDs.isEmpty)
    case .account, .permissions:
      Button("Review connection") { step = .review }
        .buttonStyle(ChapchooActionStyle(emphasis: .primary))
        .disabled(!model.canSave)
    case .review:
      Button("Save Connection") {
        Task {
          if await model.save() {
            showingPrivateKey = false
            step = .summary
          }
        }
      }
      .buttonStyle(ChapchooActionStyle(emphasis: .primary))
      .disabled(!model.canSave || model.busy || model.device != nil)
    }
  }

  private var tokenFields: some View {
    @Bindable var form = model
    return VStack(alignment: .leading, spacing: ChapchooTheme.contentPadding) {
      if !model.tokens.isEmpty {
        Picker("Saved access token", selection: $form.tokenID) {
          Text("Enter a new token").tag(nil as String?)
          ForEach(model.tokens, id: \.id) { token in
            Text("@\(token.login)").tag(Optional(token.id))
          }
        }
      }
      if model.tokenID == nil {
        SecureField("Enter a new token", text: $form.token)
          .accessibilityIdentifier("github-token")
          .textContentType(.password)
          .textInputAutocapitalization(.never)
          .autocorrectionDisabled()
          .githubField("Personal access token")
        Button("Verify Access Token") { Task { await model.addToken() } }
          .buttonStyle(ChapchooActionStyle(emphasis: .secondary))
          .disabled(model.token.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
      }
      Text("The agent uses the permissions and repositories granted by the token.")
        .font(.footnote)
        .foregroundStyle(ChapchooTheme.muted)
    }
  }

  private var userFields: some View {
    @Bindable var form = model
    return VStack(alignment: .leading, spacing: ChapchooTheme.contentPadding) {
      Text(
        "Permissions reflect the app’s limits. GitHub checks your own repository access when you save."
      )
      .font(.footnote)
      .foregroundStyle(ChapchooTheme.muted)
      Picker("GitHub App", selection: $form.registrationID) {
        Text("Select an app").tag(nil as String?)
        ForEach(model.registrations, id: \.id) { app in
          Text(app.name).tag(Optional(app.id))
        }
      }
      .onChange(of: model.registrationID) {
        model.retireDevice()
        Task { await model.changeRegistration() }
      }
      DisclosureGroup("Register a GitHub App", isExpanded: $registeringApp) {
        ChapchooStack(gap: .group) {
          TextField("App name", text: $form.appName)
            .githubField("App name")
          TextField("Client ID", text: $form.clientID)
            .textInputAutocapitalization(.never).autocorrectionDisabled()
            .githubField("Client ID")
          SecureField("Client secret", text: $form.clientSecret)
            .textInputAutocapitalization(.never).autocorrectionDisabled()
            .githubField("Client secret")
          Button("Register App", systemImage: "plus") { Task { await model.registerApp() } }
            .buttonStyle(ChapchooActionStyle(emphasis: .secondary))
            .disabled(model.appName.isEmpty || model.clientID.isEmpty || model.clientSecret.isEmpty)
            .frame(maxWidth: .infinity, alignment: .trailing)
        }
        .padding(.top, ChapchooMetrics.mediumSpacing)
      }
      .padding(ChapchooTheme.contentPadding)
      .chapchooCard()
      if model.registrationID != nil {
        Picker(
          "GitHub account",
          selection: Binding(
            get: { model.grantID },
            set: { value in
              model.retireDevice()
              model.grantID = value
              model.clearScope()
            })
        ) {
          Text("Select an account").tag(nil as String?)
          ForEach(model.grants, id: \.id) { grant in
            Text("@\(grant.login)").tag(Optional(grant.id))
          }
        }
        if model.device == nil {
          if model.selectedGrant?.signInRequired == true {
            Button("Sign In Again") { Task { await model.startDevice(renew: true) } }
              .buttonStyle(ChapchooActionStyle(emphasis: .secondary))
          }
          Button("Sign In with GitHub") { Task { await model.startDevice(renew: false) } }
            .buttonStyle(ChapchooActionStyle(emphasis: .secondary))
        }
      }
      if let attempt = model.device {
        if case .pending(let challenge) = attempt.session.state,
          let url = URL(string: "https://github.com/login/device")
        {
          LabeledContent("Device code", value: challenge.userCode)
            .textSelection(.enabled)
          Button("Open GitHub", systemImage: "arrow.up.right") { openURL(url) }.buttonStyle(
            ChapchooActionStyle())
        } else {
          ProgressView("Waiting for GitHub…")
        }
        Button("Cancel Sign-in") { model.retireDevice() }
          .buttonStyle(ChapchooActionStyle(emphasis: .secondary))
      }
    }
  }

  private var botFields: some View {
    @Bindable var form = model
    return VStack(alignment: .leading, spacing: ChapchooTheme.contentPadding) {
      TextField("GitHub App ID", text: $form.botAppID)
        .keyboardType(.numberPad)
        .onChange(of: model.botAppID) { model.clearScope() }
        .githubField("GitHub App ID")
      if showingPrivateKey {
        TextField("App private key", text: $form.botPrivateKey, axis: .vertical)
          .lineLimit(3...8)
          .textInputAutocapitalization(.never)
          .autocorrectionDisabled()
          .githubField("App private key")
      } else if !model.botPrivateKey.isEmpty {
        Text("App private key entered").font(.footnote)
      }
      Toggle("Show private key editor", isOn: $showingPrivateKey)
      Text("Paste the GitHub App PEM key. This connection belongs to this agent.")
        .font(.footnote)
        .foregroundStyle(ChapchooTheme.muted)
    }
    .onChange(of: model.botPrivateKey) { model.clearScope() }
  }

  private var method: LocalizedStringKey {
    switch model.mode {
    case .token: "Personal access token"
    case .bot: "GitHub App installation"
    case .user:
      model.useTeamRegistration ? "Team GitHub App · OAuth" : "Personal GitHub App · OAuth"
    }
  }

  private func methodChoice(
    _ mode: GitHubToolsModel.Mode, _ title: LocalizedStringKey, team: Bool = false
  ) -> some View {
    let selected = model.mode == mode && (mode != .user || model.useTeamRegistration == team)
    return Button {
      guard !selected else { return }
      model.retireDevice()
      model.clearSecrets()
      model.clearScope()
      model.mode = mode
      model.useTeamRegistration = team
      model.registrationID = nil
      model.grantID = nil
      showingPrivateKey = false
      registeringApp = false
      Task { await model.loadCatalog() }
    } label: {
      HStack {
        Image(systemName: mode == .bot ? "square.grid.2x2" : "person")
        VStack(alignment: .leading, spacing: 4) {
          Text(title).font(.subheadline.weight(.semibold))
          Text(mode == .bot ? "The agent acts as a GitHub bot" : "The agent acts as you")
            .font(.caption).foregroundStyle(ChapchooTheme.muted)
        }
        Spacer()
        Image(systemName: selected ? "checkmark.circle.fill" : "circle")
      }.padding(ChapchooTheme.contentPadding).chapchooCard(
        fill: selected ? ChapchooTheme.selected : ChapchooTheme.surface,
        border: selected ? ChapchooTheme.accent : ChapchooTheme.border)
    }.buttonStyle(.plain).accessibilityAddTraits(selected ? .isSelected : [])
  }

  private var repositoryFields: some View {
    @Bindable var form = model
    return VStack(alignment: .leading, spacing: ChapchooTheme.contentPadding) {
      if model.installations.isEmpty { Text("No repositories found") }
      if !model.installations.isEmpty {
        Picker("GitHub installation", selection: $form.installationID) {
          Text("Select an installation").tag(nil as UInt64?)
          ForEach(model.installations, id: \.id) { installation in
            Text(installation.account).tag(Optional(installation.id))
          }
        }
        .onChange(of: model.installationID) {
          query = ""
          Task { await model.loadRepositories() }
        }
        .disabled(model.device != nil)
      }
      if model.installation != nil && !model.repositories.isEmpty {
        LabeledContent("Selected", value: String(model.repositoryIDs.count))
        TextField("Search repositories", text: $query).chapchooField()
          .autocorrectionDisabled().textInputAutocapitalization(.never)
        let matches = model.repositories.filter {
          query.isEmpty || $0.fullName.localizedCaseInsensitiveContains(query)
        }
        if matches.isEmpty { Text("No repositories found") }
        VStack {
          ForEach(matches, id: \.id) { repository in
            Toggle(
              repository.fullName,
              isOn: Binding(
                get: { model.repositoryIDs.contains(repository.id) },
                set: {
                  if $0 {
                    model.repositoryIDs.insert(repository.id)
                  } else {
                    model.repositoryIDs.remove(repository.id)
                  }
                }))
          }
        }
      } else if model.installation != nil && !model.busy {
        ChapchooRetryNotice(message: String(localized: "No repositories found"), isError: false) {
          Task { await model.loadRepositories() }
        }
      }
    }
  }

  @ViewBuilder
  private var scopeSummary: some View {
    HStack {
      LabeledContent("Repositories", value: String(model.repositoryIDs.count))
      Button("Change repositories") { step = .repositories }
        .buttonStyle(ChapchooActionStyle(emphasis: .secondary))
    }
    Text(
      model.repositories.filter { model.repositoryIDs.contains($0.id) }.map(\.fullName).joined(
        separator: " · ")
    )
    .font(.footnote).foregroundStyle(ChapchooTheme.muted)
    Divider()
    HStack {
      Text("Token permissions").font(.headline)
      Spacer()
      if step == .review {
        Button("Change permissions") { step = .permissions }
          .buttonStyle(ChapchooActionStyle(emphasis: .secondary))
      }
    }
    if let installation = model.installation {
      ForEach(installation.permissions, id: \.permission) { grant in
        if step == .permissions {
          VStack(alignment: .leading) {
            HStack {
              if let name = grant.permission.displayName { Text(name) }
              Spacer()
              permissionPicker(grant)
            }
            if let hint = grant.permission.hint(
              write: model.permissions[grant.permission] == .write)
            {
              Text(hint).font(.caption).foregroundStyle(ChapchooTheme.muted)
            }
          }
        } else if let name = grant.permission.displayName,
          let value = model.permissions[grant.permission]
        {
          LabeledContent {
            Text(value == .write ? "Read and write" : "Read")
          } label: {
            Text(name)
          }
        }
      }
      if model.permissions.values.contains(.write) {
        Text("GitHub write permissions may include deleting items or merging pull requests.")
          .font(.footnote).foregroundStyle(ChapchooTheme.muted)
      }
    }
  }

  @ViewBuilder
  private func permissionPicker(_ grant: Chapchoo_Computers_GitHubPermissionGrant) -> some View {
    if let name = grant.permission.displayName {
      Picker(
        selection: Binding(
          get: { model.permissions[grant.permission] },
          set: { model.permissions[grant.permission] = $0 }
        )
      ) {
        Text("None").tag(nil as Chapchoo_Computers_GitHubAccess?)
        Text("Read").tag(Optional(Chapchoo_Computers_GitHubAccess.read))
        if grant.access == .write {
          Text("Read and write").tag(Optional(Chapchoo_Computers_GitHubAccess.write))
        }
      } label: {
        Text(name)
      }.pickerStyle(.menu).labelsHidden().accessibilityLabel(Text(name))
    }
  }
}

extension View {
  fileprivate func githubField(_ label: LocalizedStringKey) -> some View {
    VStack(alignment: .leading, spacing: ChapchooMetrics.smallSpacing) {
      Text(label).font(.subheadline.weight(.medium)).accessibilityHidden(true)
      self.chapchooField().accessibilityLabel(Text(label))
    }
  }
}

extension GitHubToolsModel.Connection {
  var isConnected: Bool {
    switch self {
    case .disconnected: false
    case .token, .app: true
    }
  }
}

extension Chapchoo_Computers_GitHubPermission {
  fileprivate func hint(write: Bool) -> LocalizedStringKey? {
    switch self {
    case .contents:
      write ? "Delete files, merge PRs and publish releases" : "Code, commits and releases"
    case .issues: write ? "Edit and close issues, add comments" : "Issues and comments"
    case .pullRequests: write ? "Open PRs and submit reviews" : "Pull requests and reviews"
    case .actions: write ? "Run and rerun workflows" : "Workflow runs and logs"
    case .discussions:
      write ? "Create and edit discussions and comments" : "Discussions and comments"
    case .unspecified, .UNRECOGNIZED: nil
    }
  }

  fileprivate var displayName: LocalizedStringKey? {
    switch self {
    case .contents: "Contents"
    case .issues: "Issues"
    case .pullRequests: "Pull requests"
    case .actions: "Actions"
    case .discussions: "Discussions"
    case .unspecified, .UNRECOGNIZED: nil
    }
  }
}
