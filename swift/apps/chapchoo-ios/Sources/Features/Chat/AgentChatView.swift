import PhotosUI
import SwiftUI
import UniformTypeIdentifiers

struct AgentChatView: View {
  let active: ActiveClient
  let didRefreshAgent: () -> Void
  let leaveChat: () -> Void
  let chooseAgent: (ClientAgent) -> Void
  let agents: [ClientAgent]
  @State private var model: ChatModel
  @Environment(\.scenePhase) private var scenePhase
  @Environment(\.horizontalSizeClass) private var sizeClass
  @Environment(\.accessibilityReduceMotion) private var reduceMotion
  @State private var atLatest = true
  @State private var hasNewMessages = false
  @State private var navigation = false
  @State private var details = false
  @State private var settings = false
  @State private var activity = false
  @State private var importing = false
  @State private var photo: PhotosPickerItem?
  @State private var question: LiveChatQuestion?
  @State private var visibleID: String?
  @State private var fileError: String?
  @FocusState private var composerFocused: Bool

  private var palette: AgentColors { AgentColors(model.agent.palette) }

  init(
    active: ActiveClient, agent: ClientAgent, session: ClientModel,
    didRefreshAgent: @escaping () -> Void,
    leaveChat: @escaping () -> Void, agents: [ClientAgent],
    chooseAgent: @escaping (ClientAgent) -> Void
  ) {
    self.active = active
    self.didRefreshAgent = didRefreshAgent
    self.leaveChat = leaveChat
    self.agents = agents
    self.chooseAgent = chooseAgent
    _model = State(initialValue: ChatModel(active: active, agent: agent, session: session))
  }

  var body: some View {
    VStack(spacing: 0) {
      if isCompact { compactHeader }
      if showsEmptyConversation {
        emptyConversation
      } else {
        transcript
      }
      composer
    }
    .chapchooCanvas()
    .navigationBarTitleDisplayMode(.inline)
    .toolbar(isCompact ? .hidden : .visible, for: .navigationBar)
    .toolbar {
      if !isCompact {
        ToolbarItem(placement: .principal) { presence }
        ToolbarItem(placement: .topBarTrailing) { agentActions }
      }
    }
    .sheet(isPresented: $navigation) {
      navigationSheet
        .chapchooSheet()
    }
    .task(id: scenePhase) {
      if scenePhase == .active { await model.showWhileActive() }
    }
    .onChange(of: scenePhase) {
      if scenePhase != .active { model.stopForeground() }
    }
    .onChange(of: model.lostAccess) { if model.lostAccess { leaveChat() } }
    .onAppear { visibleID = model.initialAnchor }
    .onDisappear { model.stopForeground() }
    .sheet(isPresented: $details) {
      Group {
        if let snapshot = model.current {
          AgentDetailsView(active: active, initial: snapshot) {
            didRefreshAgent()
            Task { await model.refreshStatus() }
          }
        }
      }
      .chapchooSheet()
    }
    .sheet(isPresented: $settings) {
      Group {
        if let snapshot = model.current { ChatSettingsView(active: active, snapshot: snapshot) }
      }
      .chapchooSheet()
    }
    .sheet(isPresented: $activity) {
      Group {
        if let snapshot = model.current {
          ChatWorkView(
            active: active, snapshot: snapshot,
            stop: model.canStop ? { model.stop() } : nil
          ) {
            didRefreshAgent()
            Task { await model.refreshStatus() }
          }
          .id(snapshot.capture.snapshotID)
        }
      }
      .presentationDetents([.fraction(0.78)])
      .chapchooSheet()
    }
    .sheet(item: $question) { request in
      ChatQuestionView(
        question: request, busy: model.working, failure: model.operationError,
        canRespond: model.connected && !model.activityReadFailed
          && model.questions.contains { $0.id == request.id }
      ) { answer in
        model.answer(answer, to: request) { question = nil }
      }
    }
    .sheet(item: $model.original) { file in ChatOriginalView(original: file) }
    .fileImporter(isPresented: $importing, allowedContentTypes: [.item]) { result in
      do {
        let url = try result.get()
        fileError = nil
        model.upload(url, name: url.lastPathComponent)
      } catch {
        fileError = ClientModel.message(error)
      }
    }
    .task(id: photo) { await uploadPhoto() }
  }

  private var isCompact: Bool { sizeClass == .compact }

  private var presence: some View {
    ChatPresenceView(
      agent: model.agent, presentation: model.activityPresentation, compact: isCompact,
      open: { activity = true },
      start: model.showsStart ? { model.startComputer() } : nil,
      canStart: model.canStart, enabled: model.current != nil
    )
  }

  private var compactHeader: some View {
    ZStack(alignment: .top) {
      presence
        .padding(.horizontal, 4)
      HStack {
        Button {
          navigation = true
        } label: {
          Image(systemName: "line.3.horizontal")
            .frame(width: 44, height: 44)
            .chapchooCard(fill: palette.surface.opacity(0.34), border: palette.border, radius: 22)
        }
        .buttonStyle(.plain)
        .foregroundStyle(palette.ink)
        .accessibilityLabel("Agents and conversations")
        Spacer()
        agentActions
          .frame(width: 44, height: 44)
          .chapchooCard(fill: palette.surface.opacity(0.34), border: palette.border, radius: 22)
      }
    }
    .padding(.horizontal, 16)
    .padding(.top, 8)
  }

  private var agentActions: some View {
    Menu {
      Button("Agent Details", systemImage: "person.crop.circle") { details = true }
      Button("Execution Settings", systemImage: "slider.horizontal.3") { settings = true }
      Button("Work Status", systemImage: "list.bullet.rectangle") { activity = true }
      if model.canStop {
        Button("Stop Agent Work", systemImage: "stop.circle", role: .destructive) { model.stop() }
      }
    } label: {
      Image(systemName: "person")
        .frame(width: 44, height: 44)
        .contentShape(.circle)
    }
    .foregroundStyle(palette.ink)
    .accessibilityLabel("Agent Actions")
    .disabled(model.current == nil)
  }

  private var navigationSheet: some View {
    NavigationStack {
      ScrollView {
        VStack(spacing: 4) {
          Button {
            navigation = false
            leaveChat()
          } label: {
            Label("All Agents", systemImage: "square.grid.2x2")
              .frame(maxWidth: .infinity, minHeight: 44, alignment: .leading)
              .padding(.horizontal, 8)
          }
          ForEach(agents) { agent in
            Button {
              navigation = false
              chooseAgent(agent)
            } label: {
              HStack(spacing: 8) {
                AgentMascot(assetKey: agent.mascot, size: 28)
                Text(agent.name).lineLimit(1)
              }
              .frame(maxWidth: .infinity, minHeight: 44, alignment: .leading)
              .padding(.horizontal, 8)
              .background(
                agent.id == model.agent.id ? ChapchooTheme.selected : .clear,
                in: .rect(cornerRadius: ChapchooMetrics.controlRadius))
            }
            .accessibilityAddTraits(agent.id == model.agent.id ? .isSelected : [])
          }
        }
        .buttonStyle(.plain)
        .padding(ChapchooTheme.contentPadding)
      }
      .chapchooCanvas()
      .navigationTitle("Agents")
      .navigationBarTitleDisplayMode(.inline)
      .toolbar { Button("Close") { navigation = false } }
    }
  }

  private var showsEmptyConversation: Bool {
    model.state.loaded && model.visibleMessages.isEmpty && model.headlineError == nil
      && model.pending.isEmpty && model.questions.isEmpty && !model.activityReadFailed
  }

  private var emptyConversation: some View {
    VStack(spacing: 16) {
      AgentMascot(assetKey: model.agent.mascot, size: 112)
      Text(model.agent.name).font(.title2.weight(.semibold))
      Text("What shall we work on today?")
        .font(.subheadline)
        .foregroundStyle(ChapchooTheme.quiet)
    }
    .multilineTextAlignment(.center)
    .padding(16)
    .frame(maxWidth: .infinity, maxHeight: .infinity)
  }

  private var transcript: some View {
    ScrollView {
      LazyVStack(alignment: .leading, spacing: 16) {
        if model.hasOlder {
          Button("Load Earlier Messages") { model.readOlder() }
            .disabled(model.loadingOlder)
            .frame(maxWidth: .infinity)
        }
        ForEach(model.visibleMessages) { message in
          MessageRow(
            agent: model.agent, message: message,
            preview: { attachment in
              guard let conversation = model.state.conversationID else { return nil }
              return try? await active.chatPreview(
                attachment, message: message, agent: model.agent, conversationID: conversation)
            },
            open: { attachment in model.openOriginal(attachment, message: message) }
          )
          .id(message.id)
        }
        if !model.state.loaded, model.headlineError == nil {
          ProgressView("Loading conversation…").accessibilityIdentifier("conversation-loading")
        }
        if let failure = model.headlineError {
          VStack(alignment: .leading, spacing: 8) {
            Text(failure).foregroundStyle(.secondary)
            Button("Try Again") { Task { await model.refreshMessages() } }
            if model.visibleMessages.isEmpty { Button("Agents", action: leaveChat) }
          }
        }
        if model.connected && model.activityReadFailed {
          HStack {
            Text("Could not refresh work status.").font(.footnote)
              .foregroundStyle(ChapchooTheme.quiet)
            Spacer()
            Button("Try Again") { Task { await model.refreshStatus() } }
              .buttonStyle(ChapchooActionStyle(emphasis: .quiet, palette: palette))
          }
        }
        ForEach(model.pending) { item in
          PendingInputRow(
            input: item, canRetry: model.canSend && !model.activityReadFailed && !model.working,
            canRemove: model.connected && !model.activityReadFailed && !model.working,
            retry: { model.retryPending(item) },
            remove: { model.deletePending(item) }
          )
        }
        ForEach(model.questions) { item in
          Button("Respond to Request", systemImage: "questionmark.bubble") { question = item }
            .disabled(!model.connected || model.activityReadFailed || model.working)
        }
      }
      .scrollTargetLayout()
      .padding(16)
      .frame(maxWidth: ChapchooMetrics.readingMeasure)
      .frame(maxWidth: .infinity)
    }
    .defaultScrollAnchor(.bottom)
    .scrollPosition(id: $visibleID, anchor: .top)
    .onChange(of: visibleID) { model.visibleAnchorChanged(visibleID) }
    .onChange(of: model.scrollingTo) {
      if let id = model.scrollingTo { visibleID = id }
    }
    .onScrollGeometryChange(for: Bool.self) { geometry in
      geometry.visibleRect.maxY + 16 >= geometry.contentSize.height
    } action: { _, atBottom in
      atLatest = atBottom
      if atBottom { hasNewMessages = false }
    }
    .onChange(of: model.visibleMessages.last?.id) { previous, current in
      if previous != nil, current != nil, !atLatest { hasNewMessages = true }
    }
    .overlay(alignment: .bottomTrailing) {
      if !atLatest, let latest = model.visibleMessages.last {
        Button(hasNewMessages ? "View new messages" : "Scroll down", systemImage: "arrow.down") {
          withAnimation(reduceMotion ? nil : .easeInOut) { visibleID = latest.id }
        }
        .buttonStyle(ChapchooActionStyle(emphasis: .secondary, palette: palette))
        .padding(12)
      }
    }
  }

  private var composer: some View {
    VStack(alignment: .leading, spacing: 8) {
      if let error = model.operationError ?? fileError {
        Text(error).font(.footnote).foregroundStyle(.secondary)
      }
      if let percent = model.uploadProgress {
        ProgressView("Uploading attachment…", value: Double(percent), total: 100)
      }
      if let unconfirmed = model.unconfirmed {
        HStack {
          Button("Check Message Delivery") { model.confirmDelivery(unconfirmed) }
            .disabled(model.working || !model.connected)
          Button("Set Aside", action: model.setAsideUnconfirmed).disabled(model.working)
        }
      }
      if let last = model.setAside.last {
        HStack {
          Text("Unconfirmed message retained").font(.footnote)
          Button("Check Delivery") { model.confirmDelivery(last) }
            .disabled(model.working || !model.connected)
        }
      }
      if model.draftMatchesUnconfirmed {
        Text("Edit the draft to send a new message.").font(.footnote).foregroundStyle(.secondary)
      }
      ForEach(model.uploads) { item in
        HStack {
          Label(item.name, systemImage: "paperclip").lineLimit(1)
          Spacer()
          Button("Remove Attachment", systemImage: "xmark.circle") { model.removeUpload(item) }
            .labelStyle(.iconOnly)
            .disabled(model.working)
        }
        .font(.footnote)
      }
      if model.completedStart && !model.canSend {
        HStack {
          Text(model.connected ? "This Computer is offline." : "The server is disconnected.")
            .font(.footnote)
            .foregroundStyle(.secondary)
          if !model.connected { Button("Reconnect", action: model.reconnect) }
        }
      }
      VStack(alignment: .leading, spacing: 4) {
        TextField(
          "\(model.agent.name) · Message",
          text: Binding(
            get: { model.draft }, set: { model.draft = $0 }
          ), axis: .vertical
        )
        .textFieldStyle(.plain)
        .lineLimit(1...6)
        .padding(.horizontal, 6)
        .padding(.top, 5)
        .focused($composerFocused)
        .accessibilityIdentifier("message-composer")
        HStack(spacing: 8) {
          Menu("Attach", systemImage: "paperclip") {
            Button("Choose File", systemImage: "folder") { importing = true }
            PhotosPicker(selection: $photo, matching: .images) {
              Label("Choose Photo", systemImage: "photo")
            }
          }
          .labelStyle(.iconOnly)
          .frame(minWidth: ChapchooMetrics.touchTarget, minHeight: ChapchooMetrics.touchTarget)
          .tint(palette.ink)
          .disabled(!model.canUpload || model.working)
          Spacer()
          Text("Codex").font(.caption).foregroundStyle(ChapchooTheme.muted)
          Button(action: model.send) {
            Image(systemName: "arrow.up")
              .frame(width: 20)
          }
          .buttonStyle(ChapchooActionStyle(palette: palette))
          .accessibilityLabel("Send")
          .disabled(!model.canSubmitDraft)
        }
      }
      .padding(8)
      .chapchooCard(
        fill: ChapchooTheme.surfaceWarm,
        border: composerFocused ? palette.ink : ChapchooTheme.border,
        radius: ChapchooMetrics.controlRadius
      )
    }
    .frame(maxWidth: ChapchooMetrics.readingMeasure)
    .padding(.horizontal, ChapchooTheme.contentPadding)
    .padding(.bottom, 6)
    .frame(maxWidth: .infinity)
  }

  private func uploadPhoto() async {
    guard let photo else { return }
    do {
      guard let bytes = try await photo.loadTransferable(type: Data.self),
        bytes.count <= 25 * 1024 * 1024
      else { throw ClientFailure.invalidResponse }
      try Task.checkCancellation()
      let ext = photo.supportedContentTypes.first?.preferredFilenameExtension ?? "image"
      model.uploadPhoto(bytes, extension: ext)
      fileError = nil
    } catch {
      if !Task.isCancelled { fileError = ClientModel.message(error) }
    }
  }
}

private struct MessageRow: View {
  let agent: ClientAgent
  let message: ChatMessage
  let preview: (ChatAttachment) async -> Data?
  let open: (ChatAttachment) -> Void

  var body: some View {
    VStack(alignment: message.fromUser ? .trailing : .leading, spacing: 7) {
      if message.fromUser {
        Text("You").font(.caption).foregroundStyle(.secondary)
      } else {
        Label {
          Text(agent.name).font(.subheadline.weight(.semibold))
        } icon: {
          AgentMascot(assetKey: agent.mascot, size: 24)
        }
      }
      if !message.body.isEmpty {
        Text(renderedText)
          .foregroundStyle(ChapchooTheme.ink)
          .textSelection(.enabled)
          .padding(message.fromUser ? 10 : 0)
          .background {
            if message.fromUser {
              RoundedRectangle(cornerRadius: ChapchooMetrics.surfaceRadius)
                .fill(ChapchooTheme.selected)
            }
          }
      }
      ForEach(message.attachments) { attachment in
        AttachmentTile(attachment: attachment, preview: preview) { open(attachment) }
      }
    }
    .frame(maxWidth: .infinity, alignment: message.fromUser ? .trailing : .leading)
  }

  private var renderedText: AttributedString {
    do {
      return try AttributedString(
        markdown: message.body, options: .init(interpretedSyntax: .inlineOnlyPreservingWhitespace))
    } catch {
      return AttributedString(message.body)
    }
  }
}

private struct AttachmentTile: View {
  let attachment: ChatAttachment
  let preview: (ChatAttachment) async -> Data?
  let open: () -> Void
  @State private var thumbnail: UIImage?

  var body: some View {
    Button(action: open) {
      VStack(alignment: .leading, spacing: 8) {
        if let thumbnail {
          Image(uiImage: thumbnail)
            .resizable()
            .scaledToFit()
            .frame(maxWidth: 200, maxHeight: 120)
            .clipShape(.rect(cornerRadius: 8))
        }
        Label(attachment.name, systemImage: attachment.hasPreview ? "photo" : "doc")
      }
    }
    .buttonStyle(ChapchooActionStyle(emphasis: .secondary))
    .task(id: attachment.id) {
      if attachment.hasPreview, let bytes = await preview(attachment), !Task.isCancelled {
        thumbnail = UIImage(data: bytes)
      }
    }
  }
}

private struct PendingInputRow: View {
  let input: PendingChatInput
  let canRetry: Bool
  let canRemove: Bool
  let retry: () -> Void
  let remove: () -> Void

  var body: some View {
    HStack {
      if input.failed {
        Label("Delivery failed", systemImage: "exclamationmark.circle")
        Button("Retry", action: retry).disabled(!canRetry)
        Spacer()
        Button("Remove", role: .destructive, action: remove).disabled(!canRemove)
      } else {
        Label("Waiting to deliver", systemImage: "clock")
      }
    }
    .font(.footnote)
  }
}
