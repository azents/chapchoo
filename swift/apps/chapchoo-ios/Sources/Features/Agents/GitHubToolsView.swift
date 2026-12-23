import SwiftUI

struct GitHubToolsView: View {
  @State private var model: GitHubToolsModel
  @State private var editing = false
  @State private var disconnecting = false
  @State private var registeringApp = false
  @State private var showingPrivateKey = false
  @Environment(\.openURL) private var openURL

  init(active: ActiveClient, agent: ClientAgent) {
    _model = State(initialValue: GitHubToolsModel(active: active, agent: agent))
  }

  var body: some View {
    ChapchooSheetBody(maxWidth: ChapchooMetrics.readingMeasure) {
      VStack(alignment: .leading, spacing: ChapchooTheme.contentPadding) {
        if let error = model.error { ChapchooNotice(message: error) }
        if let connection = model.connection {
          connectionSummary(connection)
          if editing {
            editor
          } else {
            Button(connection.isConnected ? "Edit Connection" : "Connect GitHub") {
              model.startEditing()
              editing = true
              Task { await model.loadCatalog() }
            }
            .buttonStyle(ChapchooActionStyle(emphasis: .primary))
            .disabled(model.busy)
            if connection.isConnected {
              Button("Disconnect", role: .destructive) { disconnecting = true }
                .disabled(model.busy)
            }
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
    .task { await model.load() }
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
    return VStack(alignment: .leading, spacing: ChapchooMetrics.smallSpacing) {
      Picker("How this agent acts on GitHub", selection: $form.mode) {
        Text("As me with a personal access token").tag(GitHubToolsModel.Mode.token)
        Text("As me with GitHub sign-in").tag(GitHubToolsModel.Mode.user)
        Text("As a GitHub bot").tag(GitHubToolsModel.Mode.bot)
      }
      .onChange(of: model.mode) {
        model.retireDevice()
        model.clearScope()
        Task { await model.loadCatalog() }
      }
      switch model.mode {
      case .token: tokenFields
      case .user: userFields
      case .bot: botFields
      }
      if model.mode != .token { repositoryFields }
      Toggle("Use GitHub authentication on this Computer", isOn: $form.computerAuthentication)
      Text("Git, GitHub CLI, and other programs run by this agent can use the credential.")
        .font(.footnote)
        .foregroundStyle(ChapchooTheme.muted)
      Button("Save Connection") {
        Task {
          if await model.save() { editing = false }
        }
      }
      .buttonStyle(ChapchooActionStyle(emphasis: .primary))
      .disabled(!model.canSave || model.busy || model.device != nil)
      Button("Cancel", role: .cancel) {
        model.clearSecrets()
        editing = false
        model.retireDevice()
      }
      .disabled(model.busy)
    }
    .disabled(model.busy)
    .padding(ChapchooTheme.contentPadding)
    .chapchooCard(fill: ChapchooTheme.surface)
  }

  private var tokenFields: some View {
    @Bindable var form = model
    return VStack(alignment: .leading, spacing: ChapchooMetrics.smallSpacing) {
      if !model.tokens.isEmpty {
        Picker("Saved access token", selection: $form.tokenID) {
          Text("Enter a new token").tag(nil as String?)
          ForEach(model.tokens, id: \.id) { token in
            Text("@\(token.login)").tag(Optional(token.id))
          }
        }
      }
      if model.tokenID == nil {
        SecureField("Personal access token", text: $form.token)
          .textContentType(.password)
          .textInputAutocapitalization(.never)
          .autocorrectionDisabled()
        Button("Verify Access Token") { Task { await model.addToken() } }
          .disabled(model.token.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
      }
      Text("The agent uses the permissions and repositories granted by the token.")
        .font(.footnote)
        .foregroundStyle(ChapchooTheme.muted)
    }
  }

  private var userFields: some View {
    @Bindable var form = model
    return VStack(alignment: .leading, spacing: ChapchooMetrics.smallSpacing) {
      Text(
        "Permissions reflect the app’s limits. GitHub checks your own repository access when you save."
      )
      .font(.footnote)
      .foregroundStyle(ChapchooTheme.muted)
      if model.allowsTeamRegistration {
        Toggle("Use a Team GitHub App", isOn: $form.useTeamRegistration)
          .onChange(of: model.useTeamRegistration) {
            model.retireDevice()
            model.registrationID = nil
            Task {
              await model.changeRegistration()
              await model.loadCatalog()
            }
          }
      }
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
        TextField("App name", text: $form.appName)
        TextField("Client ID", text: $form.clientID)
          .textInputAutocapitalization(.never).autocorrectionDisabled()
        SecureField("Client secret", text: $form.clientSecret)
          .textInputAutocapitalization(.never).autocorrectionDisabled()
        Button("Register App") { Task { await model.registerApp() } }
          .disabled(model.appName.isEmpty || model.clientID.isEmpty || model.clientSecret.isEmpty)
      }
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
          }
          Button("Sign In with GitHub") { Task { await model.startDevice(renew: false) } }
        }
      }
      if let attempt = model.device {
        if case .pending(let challenge) = attempt.session.state,
          let url = URL(string: "https://github.com/login/device")
        {
          LabeledContent("Device code", value: challenge.userCode)
            .textSelection(.enabled)
          Button("Open GitHub") { openURL(url) }
        } else {
          ProgressView("Waiting for GitHub…")
        }
        Button("Cancel Sign-in") { model.retireDevice() }
      }
    }
  }

  private var botFields: some View {
    @Bindable var form = model
    return VStack(alignment: .leading, spacing: ChapchooMetrics.smallSpacing) {
      TextField("GitHub App ID", text: $form.botAppID)
        .keyboardType(.numberPad)
        .onChange(of: model.botAppID) { model.clearScope() }
      if showingPrivateKey {
        TextField("App private key", text: $form.botPrivateKey, axis: .vertical)
          .lineLimit(3...8)
          .textInputAutocapitalization(.never)
          .autocorrectionDisabled()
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

  private var repositoryFields: some View {
    @Bindable var form = model
    return VStack(alignment: .leading, spacing: ChapchooMetrics.smallSpacing) {
      Button("Find Available GitHub Access") { Task { await model.discoverInstallations() } }
        .disabled(!model.canDiscover || model.device != nil)
      if !model.actor.isEmpty { LabeledContent("GitHub account", value: "@\(model.actor)") }
      if !model.installations.isEmpty {
        Picker("GitHub installation", selection: $form.installationID) {
          Text("Select an installation").tag(nil as UInt64?)
          ForEach(model.installations, id: \.id) { installation in
            Text(installation.account).tag(Optional(installation.id))
          }
        }
        .onChange(of: model.installationID) { Task { await model.loadRepositories() } }
        .disabled(model.device != nil)
      }
      if model.installation != nil && !model.repositories.isEmpty {
        DisclosureGroup("Repositories") {
          ForEach(model.repositories, id: \.id) { repository in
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
        if let installation = model.installation {
          DisclosureGroup("Permissions") {
            ForEach(installation.permissions, id: \.permission) { grant in
              permissionPicker(grant)
            }
          }
          if model.permissions.values.contains(.write) {
            Text("GitHub write permissions may include deleting items or merging pull requests.")
              .font(.footnote)
              .foregroundStyle(ChapchooTheme.muted)
          }
        }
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
      }
    }
  }
}

extension GitHubToolsModel.Connection {
  fileprivate var isConnected: Bool {
    switch self {
    case .disconnected: false
    case .token, .app: true
    }
  }
}

extension Chapchoo_Computers_GitHubPermission {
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
