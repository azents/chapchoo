import SwiftUI
import UIKit

struct ClientRootView: View {
  @State private var model = ClientModel()

  var body: some View {
    Group {
      switch model.screen {
      case .workspace(let active):
        ClientWorkspaceView(model: model, active: active)
          .id(WorkspaceIdentity(scope: active.scope, workspaceID: active.workspace.id))
      case .launching, .addServer, .serverList, .loading, .signIn, .unavailable, .changed:
        NavigationStack {
          switch model.screen {
          case .launching:
            ProgressView().accessibilityLabel("Restoring connection")
          case .addServer:
            AddServerView(model: model)
          case .serverList:
            ServerListView(model: model, selected: nil)
          case .signIn(let target):
            ServerSignInView(model: model, target: target)
              .id(target.destination)
          case .loading(let name):
            ProgressView("Connecting to \(name)…")
              .navigationTitle("Chapchoo")
              .toolbar { Button("Servers", action: model.showServers) }
          case .unavailable(let attempt, let message):
            ContentUnavailableView {
              Label("Connection unavailable", systemImage: "wifi.exclamationmark")
            } description: {
              Text(message)
            } actions: {
              if let attempt {
                Button("Try Again") { model.connect(attempt) }
                if attempt.server.id.scheme == "http" { LocalNetworkSettingsLink() }
              }
              Button("Servers", action: model.showServers)
            }
          case .changed(let server):
            ServerChangedView(model: model, server: server)
          case .workspace:
            EmptyView()
          }
        }
      }
    }
    .task { model.start() }
    .tint(ChapchooTheme.accentText)
  }
}

private struct WorkspaceIdentity: Hashable {
  let scope: SessionScope
  let workspaceID: String
}

private struct AddServerView: View {
  let model: ClientModel
  @State private var address = ""

  var body: some View {
    Form {
      Section {
        TextField("https://chapchoo.example.com", text: $address)
          .textContentType(.URL)
          .keyboardType(.URL)
          .autocorrectionDisabled()
          .textInputAutocapitalization(.never)
          .accessibilityLabel("Server address")
          .accessibilityIdentifier("server-address")
          .onSubmit(verify)
      } header: {
        Text("Server address")
      } footer: {
        if address.trimmingCharacters(in: .whitespaces).lowercased().hasPrefix("http://") {
          Label("HTTP connections are not recommended.", systemImage: "exclamationmark.triangle")
            .font(.footnote)
            .accessibilityIdentifier("http-warning")
        }
      }

      if let notice = model.notice {
        Text(notice).foregroundStyle(.secondary)
        if address.trimmingCharacters(in: .whitespaces).lowercased().hasPrefix("http://") {
          LocalNetworkSettingsLink()
        }
      }
      Button(action: verify) {
        if model.isWorking { ProgressView() } else { Text("Verify Server") }
      }
      .disabled(model.isWorking || address.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
    }
    .chapchooCanvas()
    .navigationTitle("Add Server")
    .toolbar {
      if !model.registry.servers.isEmpty { Button("Servers", action: model.showServers) }
    }
  }

  private func verify() {
    guard !address.isEmpty else { return }
    model.verify(address)
  }
}

private struct ServerSignInView: View {
  let model: ClientModel
  let target: ClientModel.SignIn
  @State private var email = ""
  @State private var password = ""

  var body: some View {
    Form {
      Section {
        Label(target.destination.address.absoluteString, systemImage: "checkmark.circle")
          .foregroundStyle(.secondary)
        TextField("Email", text: $email)
          .textContentType(.username)
          .keyboardType(.emailAddress)
          .textInputAutocapitalization(.never)
          .autocorrectionDisabled()
          .disabled(target.expectedAccount != nil)
        SecureField("Password", text: $password)
          .textContentType(.password)
          .onSubmit(signIn)
      }
      if let notice = model.notice { Text(notice).foregroundStyle(.secondary) }
      Button(action: signIn) {
        if model.isWorking { ProgressView() } else { Text("Sign In") }
      }
      .disabled(model.isWorking || email.isEmpty || password.isEmpty)
    }
    .onAppear {
      if let expected = target.expectedAccount { email = expected.email }
    }
    .chapchooCanvas()
    .navigationTitle("Sign In")
    .toolbar { Button("Cancel", action: model.showServers) }
  }

  private func signIn() {
    guard !email.isEmpty, !password.isEmpty, !model.isWorking else { return }
    let submitted = password
    password = ""
    model.signIn(target, email: email, password: submitted)
  }
}

private struct ServerChangedView: View {
  let model: ClientModel
  let server: SavedServer
  @State private var confirm = false

  var body: some View {
    ContentUnavailableView {
      Label("Server changed", systemImage: "exclamationmark.shield")
    } description: {
      Text("Verify the replacement and sign in again to continue.")
    } actions: {
      if let notice = model.notice { Text(notice).foregroundStyle(.secondary) }
      Button("Replace Connection") { confirm = true }.disabled(model.isWorking)
      Button("Servers", action: model.showServers)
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
    List {
      if let notice = model.notice { Text(notice).foregroundStyle(.secondary) }
      ForEach(model.registry.servers) { server in
        HStack {
          Button {
            onSelect()
            model.select(server)
          } label: {
            VStack(alignment: .leading) {
              Text(server.name)
              Text(server.id.absoluteString).font(.caption).foregroundStyle(.secondary)
            }
          }
          Spacer()
          if server.destination == selected { Image(systemName: "checkmark") }
          Button("Manage", systemImage: "ellipsis.circle") { editing = server }
            .labelStyle(.iconOnly)
            .buttonStyle(.borderless)
        }
      }
    }
    .sheet(item: $editing) { server in
      NavigationStack {
        ServerEditor(model: model, initial: server, onSelect: onSelect)
      }
    }
    .chapchooCanvas()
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
    Form {
      Section("Connection") {
        TextField("Name", text: $name)
        Text(server.id.absoluteString).font(.footnote).foregroundStyle(.secondary)
        Button("Rename") { model.rename(server, to: name) }
          .disabled(
            name.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty || name == server.name)
      }
      Section("Accounts") {
        ForEach(server.accounts) { account in
          Button(account.email) {
            dismiss()
            onSelect()
            model.select(server, account: account)
          }
          .contextMenu {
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
        Button("Add Account", systemImage: "person.badge.plus") {
          dismiss()
          onSelect()
          model.select(server, addAccount: true)
        }
      }
      Button("Remove Server", role: .destructive) { removeServer = true }
    }
    .onAppear { name = server.name }
    .chapchooCanvas()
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
  let model: ClientModel
  let active: ActiveClient
  @State private var agentList: WorkspaceAgentRead
  @State private var selected: ClientAgent?
  @State private var restoring: String?
  @State private var compactColumn = NavigationSplitViewColumn.sidebar
  @State private var servers = false
  @State private var creating = false

  init(model: ClientModel, active: ActiveClient) {
    self.model = model
    self.active = active
    _agentList = State(initialValue: WorkspaceAgentRead(active: active, session: model))
    let saved = model.registry.selection?.conversationAgentID
    _restoring = State(initialValue: saved)
    if saved != nil { _compactColumn = State(initialValue: .detail) }
  }

  var body: some View {
    NavigationSplitView(preferredCompactColumn: $compactColumn) {
      Group {
        switch agentList.state {
        case .failed(let failure):
          ContentUnavailableView {
            Label("Agents unavailable", systemImage: "exclamationmark.circle")
          } description: {
            Text(failure)
          } actions: {
            Button("Try Again") { Task { await load() } }
          }
        case .loaded(let agents):
          if agents.isEmpty {
            ContentUnavailableView("No Agents", systemImage: "person.crop.circle.badge.plus")
          } else {
            List(agents, selection: $selected) { agent in
              NavigationLink(value: agent) {
                Label {
                  Text(agent.name)
                } icon: {
                  AgentMascot(assetKey: agent.mascot, size: 32)
                }
              }
            }
            .refreshable { await load() }
          }
        case .loading:
          ProgressView("Loading Agents…")
        }
      }
      .chapchooCanvas()
      .navigationTitle("Agents")
      .toolbar {
        ToolbarItem(placement: .topBarLeading) {
          Button("Servers", systemImage: "server.rack") { servers = true }
        }
        ToolbarItem(placement: .topBarTrailing) {
          Button("New Agent", systemImage: "plus") { creating = true }
        }
        ToolbarItem(placement: .topBarTrailing) {
          Menu("Workspace", systemImage: "person.2") {
            Text(active.account.email)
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
      }
    } detail: {
      if let selected {
        AgentChatView(
          active: active, agent: selected, session: model,
          didRefreshAgent: { Task { await load() } }, leaveChat: closeChat
        )
        .id(selected.id)
      } else if let restoring {
        if case .failed(let message) = agentList.restoration {
          ContentUnavailableView {
            Label("Conversation unavailable", systemImage: "exclamationmark.circle")
          } description: {
            Text(message)
          } actions: {
            Button("Try Again") { Task { await restore(restoring) } }
            Button("Agents", action: closeChat)
          }
        } else {
          ProgressView("Opening conversation…")
        }
      } else {
        ContentUnavailableView("Select an Agent", systemImage: "person.crop.circle")
      }
    }
    .sheet(isPresented: $servers) {
      NavigationStack {
        ServerListView(model: model, selected: active.scope.destination) { servers = false }
          .toolbar { Button("Done") { servers = false } }
      }
    }
    .sheet(isPresented: $creating) {
      CreateAgentView(active: active) { id in
        Task { await load(selecting: id) }
      }
    }
    .onChange(of: selected?.id) {
      if let selected, restoring != selected.id { restoring = nil }
      if selected != nil || restoring == nil {
        model.rememberChat(selected?.id, in: active)
      }
    }
    .task { await load() }
    .task {
      if let restoring { await restore(restoring) }
    }
  }

  private func load(selecting selectedID: String? = nil) async {
    guard let results = await agentList.refresh() else { return }
    if let id = selectedID ?? selected?.id, let agent = results.first(where: { $0.id == id }) {
      selected = agent
      if selectedID != nil { restoring = nil }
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

  private func closeChat() {
    restoring = nil
    selected = nil
    compactColumn = .sidebar
    model.rememberChat(nil, in: active)
  }
}

private struct LocalNetworkSettingsLink: View {
  @Environment(\.openURL) private var openURL

  var body: some View {
    VStack(alignment: .leading, spacing: 8) {
      Text("If local network access is disabled, allow it for Chapchoo in Settings.")
        .font(.footnote)
        .foregroundStyle(.secondary)
      Button("Open Settings") {
        if let settings = URL(string: UIApplication.openSettingsURLString) { openURL(settings) }
      }
    }
  }
}
