import SwiftUI

enum WorkspaceDrawerPage: Equatable {
  case navigation, connections
}

enum WorkspaceConnectionAction {
  case select(SavedServer, ConnectedAccount)
  case addAccount(SavedServer)
  case addServer
}

extension View {
  /// Observe the screen edge without installing a hit target over scrollable content.
  func drawerEdgeSwipe(enabled: Bool, open: @escaping () -> Void) -> some View {
    simultaneousGesture(
      DragGesture(minimumDistance: 16, coordinateSpace: .local)
        .onEnded { value in
          let delta = value.translation
          guard enabled, value.startLocation.x >= 0,
            value.startLocation.x <= ChapchooMetrics.extraLargeSpacing,
            delta.width >= ChapchooMetrics.touchTarget,
            delta.width > abs(delta.height) * 1.5
          else { return }
          open()
        }, isEnabled: enabled)
  }
}

struct ClientDrawerFrame<Content: View>: View {
  let close: () -> Void
  @ViewBuilder let content: Content

  var body: some View {
    GeometryReader { geometry in
      ZStack(alignment: .leading) {
        Button(action: close) {
          Color.black.opacity(0.45)
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .accessibilityHidden(true)
        .ignoresSafeArea(.container, edges: .vertical)

        content
          .frame(width: min(290, max(0, geometry.size.width - ChapchooMetrics.touchTarget)))
          .frame(maxHeight: .infinity, alignment: .topLeading)
          .background {
            ChapchooTheme.canvas
              .ignoresSafeArea(.container, edges: .vertical)
              .shadow(color: .black.opacity(0.16), radius: 16, x: 6)
          }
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
  var notifications: [String: AgentNotificationState] = [:]
  var unreadTotals: [SessionScope: Int64] = [:]
  let currentAgentID: String?
  let showHome: () -> Void
  let openAgent: (ClientAgent) -> Void
  let connectionAction: (WorkspaceConnectionAction) -> Void
  let manageServers: () -> Void
  let reloadAgents: () -> Void
  var body: some View {
    ConnectionDrawer(
      page: $page, destination: scope.destination, account: account, servers: servers,
      unreadTotals: unreadTotals,
      connectionAction: connectionAction, manageServers: manageServers
    ) {
      destinations
    }
  }

  private var destinations: some View {
    List {
      Button {
        page = nil
        showHome()
      } label: {
        Label {
          Text("Home").fontWeight(currentAgentID == nil ? .semibold : .regular)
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
        ChapchooLoading("Loading Agents…").drawerListRow()
      case .failed(let message):
        ChapchooRetryNotice(message: message, retry: reloadAgents).drawerListRow()
      case .loaded(let agents):
        ForEach(agents) { agent in
          let selected = agent.id == currentAgentID
          Button {
            page = nil
            if !selected { openAgent(agent) }
          } label: {
            HStack(spacing: ChapchooMetrics.smallSpacing) {
              Label {
                Text(agent.name).fontWeight(selected ? .semibold : .regular)
              } icon: {
                AgentMascot(assetKey: agent.mascot, size: 28)
              }
              Spacer(minLength: 0)
              ChapchooUnreadBadge(
                count: notifications[agent.id]?.unreadCount ?? 0,
                muted: notifications[agent.id]?.muted ?? false)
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

}

struct ConnectionDrawer<Destinations: View>: View {
  @Binding var page: WorkspaceDrawerPage?
  let destination: VerifiedServer
  let account: ConnectedAccount?
  let servers: [SavedServer]
  var unreadTotals: [SessionScope: Int64] = [:]
  let connectionAction: (WorkspaceConnectionAction) -> Void
  let manageServers: () -> Void
  @ViewBuilder let destinations: Destinations
  @AccessibilityFocusState private var closeFocused: Bool

  private var currentServerName: String {
    servers.first { $0.destination == destination }?.name
      ?? destination.address.host() ?? destination.address.absoluteString
  }

  var body: some View {
    ClientDrawerFrame(close: close) {
      VStack(spacing: 0) {
        header
        destinations
      }
      .foregroundStyle(ChapchooTheme.ink)
      .task { closeFocused = true }
    }
  }

  private var connectionPicker: Binding<Bool> {
    Binding(
      get: { page == .connections },
      set: { presented in
        if page != nil { page = presented ? .connections : .navigation }
      })
  }

  private var header: some View {
    HStack(spacing: ChapchooMetrics.smallSpacing) {
      Button {
        page = .connections
      } label: {
        HStack(spacing: ChapchooMetrics.smallSpacing) {
          Image(systemName: destination.mac != nil ? "desktopcomputer" : "server.rack")
            .frame(width: 28)
            .foregroundStyle(ChapchooTheme.quiet)
            .accessibilityHidden(true)
          VStack(alignment: .leading, spacing: 3) {
            Text(currentServerName).font(.headline)
            if let account {
              Text(account.email).font(.caption).foregroundStyle(ChapchooTheme.quiet)
            }
          }
          .lineLimit(2)
          .frame(maxWidth: .infinity, alignment: .leading)
          Image(systemName: "chevron.down").font(.callout.weight(.medium))
            .foregroundStyle(ChapchooTheme.quiet)
            .accessibilityHidden(true)
        }
        .frame(minHeight: ChapchooMetrics.touchTarget)
        .contentShape(.rect)
      }
      .buttonStyle(.plain)
      .accessibilityLabel("Switch Connection")
      .accessibilityValue(
        [currentServerName, account?.email].compactMap { $0 }.joined(separator: ", ")
      )
      .popover(isPresented: connectionPicker, arrowEdge: .top) {
        VStack(spacing: 0) {
          connections
          addServer
        }
        .frame(
          width: 300,
          height: min(
            460,
            CGFloat(
              servers.reduce(0) {
                $0 + $1.accounts.count + ($1.isMac ? 0 : 1)
              }) * 56 + CGFloat(servers.count) * 88 + 88)
        )
        .foregroundStyle(ChapchooTheme.ink)
        .presentationCompactAdaptation(.popover)
      }
      DrawerIconButton(title: "Close Navigation", symbol: "xmark", action: close)
        .keyboardShortcut(.cancelAction)
        .accessibilityFocused($closeFocused)
    }
    .padding(.horizontal, ChapchooTheme.contentPadding)
    .padding(.vertical, ChapchooMetrics.smallSpacing)
  }

  private var connections: some View {
    List {
      ForEach(servers) { server in
        Section {
          ForEach(server.accounts) { entry in
            let selected =
              server.destination == destination && entry.id == account?.id
            Button {
              connectionAction(.select(server, entry))
            } label: {
              HStack(spacing: ChapchooMetrics.smallSpacing) {
                Label(entry.email, systemImage: "person")
                  .font(.subheadline.weight(selected ? .semibold : .regular))
                  .lineLimit(1)
                  .truncationMode(.middle)
                Spacer(minLength: 0)
                ChapchooUnreadBadge(
                  count: unreadTotals[
                    SessionScope(destination: server.destination, accountID: entry.id)] ?? 0)
              }
              .drawerRow(selected: selected)
            }
            .accessibilityLabel("\(entry.email), \(server.name)")
            .accessibilityHint(server.displayAddress)
            .accessibilityAddTraits(selected ? .isSelected : [])
            .drawerListRow()
          }
          if !server.isMac {
            Button {
              connectionAction(.addAccount(server))
            } label: {
              Label("Add Account", systemImage: "plus")
                .foregroundStyle(ChapchooTheme.quiet)
                .drawerRow()
            }
            .accessibilityLabel("Add Account to \(server.name)")
            .drawerListRow()
          }
        } header: {
          Label {
            VStack(alignment: .leading, spacing: 3) {
              Text(server.name).font(.subheadline.weight(.semibold))
                .foregroundStyle(ChapchooTheme.ink)
              Text(server.displayAddress).lineLimit(2)
                .font(.caption).foregroundStyle(ChapchooTheme.quiet)
            }
            .textCase(nil)
          } icon: {
            Image(systemName: server.isMac ? "desktopcomputer" : "server.rack")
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
      Rectangle()
        .fill(ChapchooTheme.border)
        .frame(height: 1)
        .accessibilityHidden(true)
      HStack(spacing: ChapchooMetrics.smallSpacing) {
        Button {
          connectionAction(.addServer)
        } label: {
          Label("Add Server", systemImage: "plus")
            .frame(maxWidth: .infinity)
        }
        .buttonStyle(ChapchooActionStyle(emphasis: .secondary))
        DrawerIconButton(title: "Manage Servers", symbol: "ellipsis", action: manageServers)
      }
    }
    .padding(.horizontal, ChapchooTheme.contentPadding)
    .padding(.bottom, ChapchooMetrics.mediumSpacing)
  }

  private func close() {
    page = nil
  }
}

struct DrawerIconButton: View {
  let title: LocalizedStringKey
  let symbol: String
  let action: () -> Void

  var body: some View {
    Button(action: action) {
      Label(title, systemImage: symbol)
        .labelStyle(.iconOnly)
        .font(.body)
        .frame(width: ChapchooMetrics.touchTarget, height: ChapchooMetrics.touchTarget)
        .contentShape(.rect)
    }
    .buttonStyle(.plain)
    .foregroundStyle(ChapchooTheme.ink)
  }
}

extension View {
  fileprivate func drawerList() -> some View {
    listStyle(.plain)
      .scrollContentBackground(.hidden)
      .environment(\.defaultMinListRowHeight, 0)
      .contentMargins(.horizontal, ChapchooTheme.contentPadding, for: .scrollContent)
      .contentMargins(.top, ChapchooTheme.contentSpacing, for: .scrollContent)
  }

  fileprivate func drawerListRow() -> some View {
    listRowInsets(EdgeInsets(top: 4, leading: 0, bottom: 4, trailing: 0))
      .listRowSeparator(.hidden)
      .listRowBackground(Color.clear)
      .buttonStyle(.plain)
  }

  fileprivate func drawerRow(selected: Bool = false) -> some View {
    padding(.horizontal, ChapchooMetrics.mediumSpacing)
      .padding(.vertical, ChapchooMetrics.smallSpacing)
      .frame(maxWidth: .infinity, minHeight: ChapchooMetrics.touchTarget, alignment: .leading)
      .background(
        selected ? ChapchooTheme.selected : .clear,
        in: .rect(cornerRadius: ChapchooMetrics.controlRadius)
      )
      .contentShape(.rect)
  }
}
