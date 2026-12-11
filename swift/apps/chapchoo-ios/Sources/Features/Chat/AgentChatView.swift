import PhotosUI
import SwiftUI
import UniformTypeIdentifiers

struct AgentChatView: View {
  let active: ActiveClient
  let didRefreshAgent: () -> Void
  let leaveChat: () -> Void
  @State private var model: ChatModel
  @Environment(\.scenePhase) private var scenePhase
  @State private var details = false
  @State private var settings = false
  @State private var activity = false
  @State private var importing = false
  @State private var photo: PhotosPickerItem?
  @State private var question: LiveChatQuestion?
  @State private var visibleID: String?
  @State private var fileError: String?

  init(
    active: ActiveClient, agent: ClientAgent, session: ClientModel,
    didRefreshAgent: @escaping () -> Void,
    leaveChat: @escaping () -> Void
  ) {
    self.active = active
    self.didRefreshAgent = didRefreshAgent
    self.leaveChat = leaveChat
    _model = State(initialValue: ChatModel(active: active, agent: agent, session: session))
  }

  var body: some View {
    VStack(spacing: 0) {
      status
      transcript
      composer
    }
    .chapchooCanvas()
    .navigationTitle(model.agent.name)
    .navigationBarTitleDisplayMode(.inline)
    .toolbar {
      Menu("Agent Actions", systemImage: "ellipsis.circle") {
        Button("Agent Details", systemImage: "person.crop.circle") { details = true }
        Button("Execution Settings", systemImage: "slider.horizontal.3") { settings = true }
        Button("Work Status", systemImage: "list.bullet.rectangle") { activity = true }
        if model.current?.conversation.observedNative.hasWorkID == true {
          Button("Stop Agent Work", systemImage: "stop.circle", role: .destructive) { model.stop() }
            .disabled(model.working || !model.connected)
        }
      }
      .disabled(model.current == nil)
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
      if let snapshot = model.current {
        AgentDetailsView(active: active, initial: snapshot) {
          didRefreshAgent()
          Task { await model.refreshStatus() }
        }
      }
    }
    .sheet(isPresented: $settings) {
      if let snapshot = model.current { ChatSettingsView(active: active, snapshot: snapshot) }
    }
    .sheet(isPresented: $activity) {
      if let snapshot = model.current {
        ChatWorkView(active: active, snapshot: snapshot)
          .id(snapshot.capture.snapshotID)
      }
    }
    .sheet(item: $question) { request in
      ChatQuestionView(
        question: request, busy: model.working, failure: model.operationError,
        canRespond: model.connected && model.questions.contains { $0.id == request.id }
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

  private var status: some View {
    HStack(spacing: 8) {
      if let active = model.current, model.connected {
        AgentMascot(assetKey: active.record.agent.mascot, size: 32)
        Text(activityLabel(active))
          .font(.subheadline.weight(.medium))
          .foregroundStyle(ChapchooTheme.quiet)
        if [.starting, .retiring, .accepted].contains(active.record.computer.phase)
          || active.conversation.observedNative.foreground == .running
        {
          ProgressView().controlSize(.small).accessibilityHidden(true)
        }
      } else if !model.completedStart {
        ProgressView("Loading Agent…").controlSize(.small)
      } else {
        Label("Connection unavailable", systemImage: "wifi.exclamationmark")
          .foregroundStyle(.secondary)
      }
      Spacer()
    }
    .padding(.horizontal, 16)
    .padding(.vertical, 9)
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
        } else if model.state.loaded && model.visibleMessages.isEmpty {
          Text("Start a conversation").font(.subheadline).foregroundStyle(.secondary)
        }
        ForEach(model.pending) { item in
          PendingInputRow(
            input: item, canRetry: model.canSend && !model.working,
            retry: { model.retryPending(item) }, remove: { model.deletePending(item) }
          )
        }
        ForEach(model.questions) { item in
          Button("Respond to Request", systemImage: "questionmark.bubble") { question = item }
            .disabled(!model.connected || model.working)
        }
      }
      .scrollTargetLayout()
      .padding(16)
    }
    .defaultScrollAnchor(.bottom)
    .scrollPosition(id: $visibleID, anchor: .top)
    .onChange(of: visibleID) { model.visibleAnchorChanged(visibleID) }
    .onChange(of: model.scrollingTo) {
      if let id = model.scrollingTo { visibleID = id }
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
      HStack(alignment: .bottom, spacing: 10) {
        Menu("Attach", systemImage: "paperclip") {
          Button("Choose File", systemImage: "folder") { importing = true }
          PhotosPicker(selection: $photo, matching: .images) {
            Label("Choose Photo", systemImage: "photo")
          }
        }
        .labelStyle(.iconOnly)
        .disabled(!model.canUpload || model.working)
        TextField(
          "Message \(model.agent.name)",
          text: Binding(
            get: { model.draft }, set: { model.draft = $0 }
          ), axis: .vertical
        )
        .lineLimit(1...6)
        .textFieldStyle(.roundedBorder)
        .accessibilityIdentifier("message-composer")
        Button("Send", systemImage: "arrow.up.circle.fill", action: model.send)
          .labelStyle(.iconOnly)
          .tint(ChapchooTheme.accent)
          .font(.title2)
          .disabled(
            !model.canSend || model.working || model.unconfirmed != nil
              || model.draftMatchesUnconfirmed
              || (model.draft.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
                && model.uploads.isEmpty)
          )
      }
    }
    .padding(12)
    .background(ChapchooTheme.surfaceWarm.ignoresSafeArea(edges: .bottom))
    .overlay(alignment: .top) {
      Rectangle().fill(ChapchooTheme.border).frame(height: 1)
    }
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
          .textSelection(.enabled)
          .padding(message.fromUser ? 10 : 0)
          .background {
            if message.fromUser { RoundedRectangle(cornerRadius: 16).fill(ChapchooTheme.selected) }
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
    .buttonStyle(.bordered)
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
  let retry: () -> Void
  let remove: () -> Void

  var body: some View {
    HStack {
      if input.failed {
        Label("Delivery failed", systemImage: "exclamationmark.circle")
        Button("Retry", action: retry).disabled(!canRetry)
      } else {
        Label("Waiting to deliver", systemImage: "clock")
      }
      Spacer()
      Button("Remove", role: .destructive, action: remove)
    }
    .font(.footnote)
  }
}

private func activityLabel(_ snapshot: ChatSnapshot) -> String {
  let computer = snapshot.record.computer
  let observed = snapshot.conversation.observedNative
  if snapshot.conversation.codexLaunchFailure != .unspecified {
    return String(localized: "Codex failed to start")
  }
  if observed.foreground == .requiresAction {
    return String(localized: "Waiting for your response")
  }
  guard observed.foreground == .running, computer.connector == .connected else {
    return computerStatus(computer)
  }
  switch observed.progress.kind {
  case .thinking: return String(localized: "Thinking")
  case .computer: return String(localized: "Using the Computer")
  case .writing: return String(localized: "Writing")
  case .external:
    return observed.progress.hasDisplayName
      ? observed.progress.displayName : String(localized: "Using an external tool")
  case .otherBuiltin: return String(localized: "Using a tool")
  default: return String(localized: "Working")
  }
}
