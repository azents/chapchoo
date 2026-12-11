import SwiftUI

enum WorkspaceDrawerPage: Equatable {
  case navigation, connections
}

enum WorkspaceConnectionAction {
  case select(SavedServer, ConnectedAccount)
  case addAccount(SavedServer)
  case addServer
}

struct ClientDrawerFrame<Content: View>: View {
  let close: () -> Void
  @ViewBuilder let content: Content

  var body: some View {
    GeometryReader { geometry in
      ZStack(alignment: .leading) {
        Button(action: close) {
          Color.black.opacity(0.27)
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .accessibilityHidden(true)
        .ignoresSafeArea(.container, edges: .bottom)

        content
          .frame(width: min(324, max(0, geometry.size.width - 56)))
          .frame(maxHeight: .infinity, alignment: .topLeading)
          .background(ChapchooTheme.navigation)
          .clipShape(
            .rect(
              bottomTrailingRadius: ChapchooTheme.contentSpacing,
              topTrailingRadius: ChapchooTheme.contentSpacing)
          )
          .shadow(color: .black.opacity(0.16), radius: 16, x: 6)
          .accessibilityAddTraits(.isModal)
          .accessibilityAction(.escape, close)
      }
    }
    .transition(.move(edge: .leading).combined(with: .opacity))
  }
}

struct WorkspaceNavigationDrawer: View {
  @Binding var page: WorkspaceDrawerPage?
  let scope: SessionScope
  let account: ConnectedAccount
  let servers: [SavedServer]
  let state: WorkspaceAgentRead.State
  let currentAgentID: String?
  let showHome: () -> Void
  let openAgent: (ClientAgent) -> Void
  let connectionAction: (WorkspaceConnectionAction) -> Void
  let manageServers: () -> Void
  let reloadAgents: () -> Void
  @AccessibilityFocusState private var closeFocused: Bool

  private var currentServerName: String {
    servers.first { $0.destination == scope.destination }?.name
      ?? scope.destination.address.host() ?? scope.destination.address.absoluteString
  }

  var body: some View {
    ClientDrawerFrame(close: close) {
      VStack(spacing: 0) {
        header
        switch page {
        case .connections:
          connections
          addServer
        case .navigation, nil:
          destinations
        }
      }
      .foregroundStyle(ChapchooTheme.ink)
      .task { closeFocused = true }
    }
  }

  private var header: some View {
    HStack(spacing: ChapchooMetrics.smallSpacing) {
      if page == .connections {
        Button("Back to Navigation", systemImage: "chevron.backward") { page = .navigation }
          .labelStyle(.iconOnly)
          .buttonStyle(.borderless)
          .frame(width: ChapchooMetrics.touchTarget, height: ChapchooMetrics.touchTarget)
        Text("Connections").font(.headline)
          .accessibilityAddTraits(.isHeader)
          .frame(maxWidth: .infinity, alignment: .leading)
      } else {
        Button {
          page = .connections
        } label: {
          HStack(spacing: ChapchooMetrics.smallSpacing) {
            Image(systemName: "server.rack")
              .frame(width: 28)
              .accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 3) {
              Text(currentServerName).font(.headline)
              Text(account.email).font(.caption).foregroundStyle(ChapchooTheme.quiet)
            }
            .lineLimit(2)
            .frame(maxWidth: .infinity, alignment: .leading)
            Image(systemName: "chevron.down").font(.caption.weight(.semibold))
              .foregroundStyle(ChapchooTheme.quiet)
              .accessibilityHidden(true)
          }
          .frame(minHeight: ChapchooMetrics.touchTarget)
          .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .accessibilityLabel("Switch Connection")
        .accessibilityValue("\(currentServerName), \(account.email)")
      }
      Button("Close Navigation", systemImage: "xmark", action: close)
        .labelStyle(.iconOnly)
        .buttonStyle(.bordered)
        .buttonBorderShape(.circle)
        .frame(width: ChapchooMetrics.touchTarget, height: ChapchooMetrics.touchTarget)
        .keyboardShortcut(.cancelAction)
        .accessibilityFocused($closeFocused)
    }
    .padding(.horizontal, ChapchooTheme.contentPadding)
    .padding(.top, ChapchooMetrics.smallSpacing)
    .padding(.bottom, ChapchooTheme.contentSpacing)
  }

  private var destinations: some View {
    List {
      Button {
        close()
        showHome()
      } label: {
        Label {
          Text("Home")
        } icon: {
          Image(systemName: "house")
            .frame(width: 28)
        }
        .drawerRow(selected: currentAgentID == nil)
      }
      .accessibilityAddTraits(currentAgentID == nil ? .isSelected : [])
      .drawerListRow()

      switch state {
      case .loading:
        ProgressView("Loading Agents…").drawerListRow()
      case .failed(let message):
        ChapchooNotice(message: message).drawerListRow()
        Button("Try Again", action: reloadAgents).drawerListRow()
      case .loaded(let agents):
        ForEach(agents) { agent in
          let selected = agent.id == currentAgentID
          Button {
            close()
            if !selected { openAgent(agent) }
          } label: {
            Label {
              Text(agent.name)
            } icon: {
              AgentMascot(assetKey: agent.mascot, size: 28)
            }
            .drawerRow(selected: selected)
          }
          .accessibilityAddTraits(selected ? .isSelected : [])
          .drawerListRow()
        }
        if agents.isEmpty {
          Text("No Agents").foregroundStyle(ChapchooTheme.quiet).drawerListRow()
        }
      }
    }
    .drawerList()
  }

  private var connections: some View {
    List {
      ForEach(servers) { server in
        Section {
          ForEach(server.accounts) { entry in
            let selected =
              SessionScope(destination: server.destination, accountID: entry.id) == scope
            Button {
              if selected { page = .navigation } else { connectionAction(.select(server, entry)) }
            } label: {
              HStack {
                Label(entry.email, systemImage: "person")
                Spacer(minLength: ChapchooMetrics.smallSpacing)
                if selected {
                  Image(systemName: "checkmark")
                    .font(.subheadline.weight(.semibold))
                    .foregroundStyle(ChapchooTheme.quiet)
                    .accessibilityHidden(true)
                }
              }
              .drawerRow(selected: selected)
            }
            .accessibilityLabel("\(entry.email), \(server.name)")
            .accessibilityHint(server.id.absoluteString)
            .accessibilityAddTraits(selected ? .isSelected : [])
            .drawerListRow()
          }
          Button {
            connectionAction(.addAccount(server))
          } label: {
            Label("Add Account", systemImage: "plus")
              .foregroundStyle(ChapchooTheme.quiet)
              .drawerRow()
          }
          .accessibilityLabel("Add Account to \(server.name)")
          .drawerListRow()
        } header: {
          Label {
            VStack(alignment: .leading, spacing: 3) {
              Text(server.name).font(.subheadline.weight(.semibold))
                .foregroundStyle(ChapchooTheme.ink)
              Text(server.id.absoluteString).lineLimit(2)
                .font(.caption).foregroundStyle(ChapchooTheme.quiet)
            }
            .textCase(nil)
          } icon: {
            Image(systemName: "server.rack")
              .foregroundStyle(ChapchooTheme.quiet)
          }
          .padding(.vertical, ChapchooMetrics.smallSpacing)
          .accessibilityAddTraits(.isHeader)
        }
      }
    }
    .drawerList()
    .listSectionSpacing(ChapchooTheme.contentSpacing)
  }

  private var addServer: some View {
    VStack(spacing: ChapchooMetrics.mediumSpacing) {
      Divider()
      HStack(spacing: ChapchooMetrics.smallSpacing) {
        Button {
          connectionAction(.addServer)
        } label: {
          Label("Add Server", systemImage: "plus")
            .frame(maxWidth: .infinity, minHeight: ChapchooMetrics.touchTarget)
            .contentShape(.rect)
        }
        .buttonStyle(.bordered)
        Button("Manage Servers", systemImage: "ellipsis", action: manageServers)
          .labelStyle(.iconOnly)
          .buttonStyle(.bordered)
          .buttonBorderShape(.circle)
          .frame(width: ChapchooMetrics.touchTarget, height: ChapchooMetrics.touchTarget)
      }
    }
    .padding(.horizontal, ChapchooTheme.contentPadding)
    .padding(.bottom, ChapchooMetrics.smallSpacing)
  }

  private func close() {
    page = nil
  }
}

extension View {
  fileprivate func drawerList() -> some View {
    listStyle(.plain)
      .scrollContentBackground(.hidden)
      .environment(\.defaultMinListRowHeight, 0)
      .contentMargins(.horizontal, ChapchooTheme.contentPadding, for: .scrollContent)
  }

  fileprivate func drawerListRow() -> some View {
    listRowInsets(EdgeInsets(top: 2, leading: 0, bottom: 2, trailing: 0))
      .listRowSeparator(.hidden)
      .listRowBackground(Color.clear)
      .buttonStyle(.plain)
  }

  fileprivate func drawerRow(selected: Bool = false) -> some View {
    padding(.horizontal, ChapchooMetrics.mediumSpacing)
      .padding(.vertical, ChapchooMetrics.smallSpacing)
      .frame(maxWidth: .infinity, minHeight: ChapchooMetrics.touchTarget + 4, alignment: .leading)
      .background(
        selected ? ChapchooTheme.selected : .clear,
        in: .rect(cornerRadius: ChapchooMetrics.controlRadius)
      )
      .contentShape(.rect)
  }
}
