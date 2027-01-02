import AVFAudio
import PhotosUI
import SwiftUI
import UniformTypeIdentifiers

struct AgentChatView: View {
  let active: ActiveClient
  let didRefreshAgent: () -> Void
  let leaveChat: () -> Void
  let openNavigation: () -> Void
  let navigationVisible: Bool
  let notification: OpenedNotification?
  let finishNotification: (UUID, Bool) -> Void
  @State private var pendingVisit: Bool
  @State private var model: ChatModel
  @State private var voice = ChatVoiceCall()
  @Environment(IOSPush.self) private var push
  @Environment(\.scenePhase) private var scenePhase
  @Environment(\.horizontalSizeClass) private var sizeClass
  @Environment(\.accessibilityReduceMotion) private var reduceMotion
  @ScaledMetric(relativeTo: .subheadline) private var readBoundarySize = 14.0
  @State private var scroll: TranscriptScroll
  @State private var displayedHead: TranscriptHead?
  @State private var headerHeight: CGFloat = 0
  @State private var viewportHeight: CGFloat = 0
  @State private var receiptFrames = ReceiptFrames()
  @State private var gestureHead: Int64?
  @State private var jumpRequested = false
  @State private var composerHeight: CGFloat = 0
  private let composerBottomSpacing: CGFloat = 6
  @State private var details = false
  @State private var taskChatReference: AgentTaskChatReference?
  @State private var taskReport: String?
  @State private var taskHistory = false
  @State private var settings = false
  @State private var activity = false
  @State private var savedReplies = false
  @State private var hasSavedReplies = false
  @State private var attachmentPicker: AttachmentPicker?
  @State private var photos: [PhotosPickerItem] = []
  @State private var question: LiveChatQuestion?
  @State private var fileError: String?
  @State private var composerFocused = false

  private var palette: AgentColors { AgentColors(model.agent.palette) }

  private var receiptBounds: Range<CGFloat>? {
    let bottom = viewportHeight - composerHeight
    guard headerHeight > 0, composerHeight > 0, bottom > headerHeight else { return nil }
    return headerHeight..<bottom
  }

  init(
    active: ActiveClient, agent: ClientAgent, session: ClientModel,
    didRefreshAgent: @escaping () -> Void,
    leaveChat: @escaping () -> Void, openNavigation: @escaping () -> Void,
    navigationVisible: Bool = false, explicitVisit: Bool = false,
    notification: OpenedNotification? = nil,
    finishNotification: @escaping (UUID, Bool) -> Void = { _, _ in }
  ) {
    self.active = active
    self.didRefreshAgent = didRefreshAgent
    self.leaveChat = leaveChat
    self.openNavigation = openNavigation
    self.navigationVisible = navigationVisible
    self.notification = notification
    self.finishNotification = finishNotification
    _pendingVisit = State(initialValue: explicitVisit)
    let chat = ChatModel(active: active, agent: agent, session: session)
    _model = State(initialValue: chat)
    _scroll = State(initialValue: TranscriptScroll(selected: chat.initialAnchor))
  }

  private func handleAudioInterruption(_ note: Notification) {
    let interruption = note.userInfo?[AVAudioSessionInterruptionTypeKey] as? UInt
    if interruption == AVAudioSession.InterruptionType.began.rawValue {
      voice.interrupt()
    }
  }

  private func revealMessage(_ visit: OpenedNotification) async {
    let id = visit.target.sourceId
    jumpRequested = false
    pendingVisit = false
    scroll.beginReading()
    model.revealNotification(visit)
    // The lazy stack may still be laying out a newly mounted conversation.
    for delay in [0, 100, 250, 500, 1_000, 2_000] {
      do { try await Task.sleep(for: .milliseconds(delay)) } catch { return }
      guard !Task.isCancelled else { return }
      if notificationIsVisible(visit) {
        finishNotification(visit.id, true)
        return
      }
      if delay < 2_000 { scroll.position.scrollTo(id: id, anchor: .top) }
    }
    finishNotification(visit.id, false)
  }

  private func notificationIsVisible(_ visit: OpenedNotification) -> Bool {
    guard scenePhase == .active, !navigationVisible, !details, !settings, !activity, !savedReplies,
      question == nil, !taskHistory, let receiptBounds, model.notificationVisit == visit.id,
      model.state.conversationID == visit.target.conversationId
    else { return false }
    return receiptFrames.visible(in: receiptBounds).contains(visit.target.sourceId)
  }

  private func locateTaskReport() {
    guard let taskReport else { return }
    if model.visibleMessages.contains(where: { $0.id == taskReport }) {
      scroll.position.scrollTo(id: taskReport, anchor: .top)
      self.taskReport = nil
    } else if model.hasOlder, !model.loadingOlder {
      model.readOlder()
    }
  }

  private func positionOpeningMessage() {
    guard let id = model.scrollingTo, !jumpRequested,
      !scroll.following || id == model.unreadMarker
    else { return }
    if id == model.visibleMessages.last?.id, id == model.unreadMarker,
      model.pending.isEmpty, model.questions.isEmpty
    {
      // Keep the latest row onscreen until SwiftUI measures it.
      guard let frame = receiptFrames.items[id], let receiptBounds else {
        if !scroll.following { scroll.follow() }
        return
      }
      if frame.height + ChapchooTheme.contentPadding <= receiptBounds.upperBound
        - receiptBounds.lowerBound
      {
        model.scrollingTo = nil
        scroll.follow()
        return
      }
    }
    model.scrollingTo = nil
    scroll.beginReading()
    scroll.position.scrollTo(id: id, anchor: .top)
  }

  private func observeReadableMessages() {
    guard scenePhase == .active, model.notificationState != nil,
      !navigationVisible, !details, !settings, !activity, !savedReplies,
      question == nil, taskReport == nil, !taskHistory, let receiptBounds,
      let head = jumpRequested
        ? model.verifiedJumpTail?.order
        : (pendingVisit ? model.visibleMessages.last?.order : gestureHead)
    else { return }
    let visible = receiptFrames.visible(in: receiptBounds)
    guard !visible.isEmpty else { return }
    if pendingVisit, let marker = model.unreadMarker, !visible.contains(marker) { return }
    if jumpRequested {
      guard let latest = model.verifiedJumpTail, visible.contains(latest.id) else { return }
    }
    model.acknowledge(visibleIDs: visible, endingAt: head, jump: jumpRequested) {
      conversation, orders, through in
      push.noteRead(active.scope, conversation: conversation, orders: orders, through: through)
    }
    jumpRequested = false
    pendingVisit = false
  }

  private func acknowledgeFromComposer() {
    guard scroll.following else { return }
    pendingVisit = false
    gestureHead = model.visibleMessages.last?.order
    observeReadableMessages()
    gestureHead = nil
  }

  private func openTaskChatAfterDismissal() {
    guard let reference = taskChatReference else { return }
    taskChatReference = nil
    switch reference {
    case .conversation:
      break
    case .history:
      taskHistory = true
    case .report(let id):
      scroll.beginReading()
      taskReport = id
      locateTaskReport()
    }
  }

  private func refreshSavedReplies() {
    guard let conversation = model.state.conversationID else {
      hasSavedReplies = false
      return
    }
    hasSavedReplies =
      (try? PendingNotificationReply.saved(in: active.scope).contains {
        $0.agentID == model.agent.id && $0.conversationID == conversation
      }) == true
  }

  private func conversationContent(
    approvals: [WorkSessionApproval], select: @escaping (WorkSessionApproval) -> Void
  ) -> some View {
    Group {
      if showsEmptyConversation && approvals.isEmpty {
        emptyConversation
          .padding(.top, headerHeight)
          .padding(.bottom, composerHeight)
      } else {
        // End the scroll view above the safe-area boundary. Otherwise SwiftUI
        // can extend the scroll view under the keyboard and add a second inset.
        transcript(
          bottomInset: max(0, composerHeight - composerBottomSpacing),
          approvals: approvals, select: select
        )
        .padding(.bottom, composerBottomSpacing)
      }
    }
    .simultaneousGesture(TapGesture().onEnded { composerFocused = false })
    .overlay(alignment: .bottom) {
      if let issue = voice.issue {
        VoiceFeedback(
          issue: issue, canStart: canStartVoice, retry: startVoice, dismiss: voice.dismissIssue
        )
        .frame(maxWidth: ChapchooMetrics.readingMeasure)
        .padding(.horizontal, ChapchooTheme.contentPadding)
        .padding(.bottom, composerHeight + ChapchooMetrics.mediumSpacing)
      }
    }
    .overlay(alignment: .top) {
      Group {
        if isCompact { compactHeader } else { presence.padding(.top, 8) }
      }
      .onGeometryChange(for: CGFloat.self) {
        $0.size.height
      } action: {
        headerHeight = $0
      }
    }
    .overlay(alignment: .bottom) {
      composer
        .onGeometryChange(for: CGFloat.self) {
          $0.size.height
        } action: {
          composerHeight = $0
        }
    }
    .onGeometryChange(for: CGFloat.self) {
      $0.size.height
    } action: {
      viewportHeight = $0
    }
    .onChange(of: receiptBounds) {
      positionOpeningMessage()
      observeReadableMessages()
    }
    .chapchooCanvas()
    .navigationBarTitleDisplayMode(.inline)
    .toolbar(isCompact ? .hidden : .visible, for: .navigationBar)
    .toolbar {
      if !isCompact {
        ToolbarItem(placement: .topBarTrailing) { agentActions }
      }
    }
    .task(id: scenePhase) {
      if scenePhase == .active { await model.showWhileActive() }
    }
    .task(id: model.notificationVisit) {
      if model.notificationVisit != nil { await model.refreshMessages() }
    }
    .task(id: scenePhase == .active ? notification?.id : nil) {
      guard scenePhase == .active, let visit = notification else { return }
      let notification = visit.target
      if notification.kind == .message {
        await revealMessage(visit)
      } else if notification.stillDeliverable {
        do {
          let snapshot = try await active.chatSnapshot(model.agent)
          guard snapshot.capture.conversationID == notification.conversationId else { return }
          guard !notification.sourceId.hasPrefix("work-") else { return }
          let current = try await active.liveQuestions(snapshot)
          try Task.checkCancellation()
          if let request = current.first(where: { $0.occurrenceID == notification.sourceId }),
            case .permission = request.content
          {
            question = request
          } else {
            fileError = String(localized: "This permission request is no longer open.")
          }
        } catch is CancellationError {
          return
        } catch {
          fileError = ClientModel.message(error)
        }
      }
    }
    .task(id: scenePhase == .active && model.recoveryActive) {
      if scenePhase == .active { await model.recoverReads() }
    }
    .task(id: scenePhase == .active && model.notificationRecoveryActive) {
      if scenePhase == .active { await model.recoverNotifications() }
    }
    .onChange(of: scenePhase) {
      if scenePhase != .active {
        gestureHead = nil
        jumpRequested = false
        pendingVisit = false
        model.stopForeground()
      }
    }
    .onChange(of: transcriptHead, initial: true) { _, head in
      let animate = previousHead != nil
      withAnimation(animate ? .timingCurve(0.4, 0, 0.4, 1, duration: 0.32) : nil) {
        displayedHead = head
      }
    }
    .onChange(of: model.visibleMessages.count) { locateTaskReport() }
    .onChange(of: model.lostAccess) { if model.lostAccess { leaveChat() } }
    .onChange(of: model.current?.capture.nativeSessionID) { voice.end() }
    .onChange(of: model.current?.capture.conversationID) { voice.end() }
    .onChange(of: !model.draft.isEmpty || !model.uploads.isEmpty) { _, composing in
      if composing { voice.dismissIssue() }
    }
    .onReceive(
      NotificationCenter.default.publisher(for: AVAudioSession.interruptionNotification),
      perform: handleAudioInterruption
    )
    .onDisappear {
      voice.end()
      model.stopForeground()
    }
  }

  var body: some View {
    let pending = notification.flatMap { visit -> OpenedNotification? in
      let target = visit.target
      guard target.stillDeliverable, target.sourceId.hasPrefix("work-") else { return nil }
      return visit
    }
    return WorkSessionApprovals(
      active: active, agentID: model.agent.id,
      notificationID: pending?.target.sourceId,
      notificationResolved: { opened in
        if let pending { finishNotification(pending.id, opened) }
      },
      content: { approvals, select in
        presentedConversation(approvals: approvals, select: select)
      }
    )
  }

  private func presentedConversation(
    approvals: [WorkSessionApproval], select: @escaping (WorkSessionApproval) -> Void
  ) -> some View {
    conversationContent(approvals: approvals, select: select)
      .sheet(isPresented: $details) {
        Group {
          if let snapshot = model.current {
            AgentDetailsView(
              active: active, initial: snapshot
            ) {
              didRefreshAgent()
              Task { await model.refreshStatus() }
            }
          }
        }
        .chapchooSheet()
      }
      .sheet(isPresented: $taskHistory) {
        if let snapshot = model.current {
          ChatFullHistoryView(active: active, snapshot: snapshot)
            .chapchooSheet()
        }
      }
      .sheet(isPresented: $settings) {
        Group {
          if let snapshot = model.current { ChatSettingsView(active: active, snapshot: snapshot) }
        }
        .chapchooSheet()
      }
      .sheet(isPresented: $activity, onDismiss: openTaskChatAfterDismissal) {
        Group {
          if let snapshot = model.current {
            ChatWorkView(
              active: active, snapshot: snapshot,
              stop: model.canStop ? { model.stop() } : nil,
              openTaskChat: { taskChatReference = $0 }
            ) {
              didRefreshAgent()
              Task { await model.refreshStatus() }
            }
            .id(snapshot.capture.snapshotID)
          }
        }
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
        .chapchooSheet()
      }
      .sheet(item: $model.original) { file in ChatOriginalView(original: file) }
      .fileImporter(
        isPresented: presents(.file), allowedContentTypes: [.item], allowsMultipleSelection: true
      ) { result in
        importFiles(result)
      }
      .photosPicker(
        isPresented: presents(.photo), selection: $photos,
        maxSelectionCount: max(1, ChatUpload.selectionLimit - model.uploads.count),
        selectionBehavior: .ordered, matching: .images
      )
      .onChange(of: photos) { _, selection in
        guard !selection.isEmpty else { return }
        photos = []
        fileError = nil
        model.upload(selection.map(AttachmentSelection.photo))
      }
  }

  private func importFiles(_ result: Result<[URL], any Error>) {
    switch result {
    case .success(let urls):
      fileError = nil
      model.upload(urls.map(AttachmentSelection.file))
    case .failure(let error):
      fileError = ClientModel.message(error)
    }
  }

  private enum AttachmentPicker {
    case file, photo
  }

  private func presents(_ picker: AttachmentPicker) -> Binding<Bool> {
    Binding(
      get: { attachmentPicker == picker },
      set: { presented in
        if presented {
          attachmentPicker = picker
        } else if attachmentPicker == picker {
          attachmentPicker = nil
        }
      })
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
          composerFocused = false
          openNavigation()
        } label: {
          Image(systemName: "line.3.horizontal")
            .frame(width: ChapchooMetrics.touchTarget, height: ChapchooMetrics.touchTarget)
            .background { palette.floatingSurface(in: Circle()) }
            .contentShape(.circle)
        }
        .buttonStyle(.plain)
        .foregroundStyle(palette.ink)
        .accessibilityLabel("Open Navigation")
        Spacer()
        agentActions
          .frame(width: 44, height: 44)
          .background { palette.floatingSurface(in: Circle()) }
      }
    }
    .padding(.horizontal, 16)
    .padding(.top, 8)
  }

  private var agentActions: some View {
    Menu {
      if model.completedStart && !model.connected {
        Button("Reconnect", systemImage: "arrow.clockwise", action: model.reconnect)
      }
      if model.headlineError != nil {
        Button("Try Again") { Task { await model.refreshMessages() } }
      }
      if hasSavedReplies {
        Button("Saved replies", systemImage: "arrowshape.turn.up.left") { savedReplies = true }
      }
      if model.current != nil {
        Button("Agent Details", systemImage: "person.crop.circle") { details = true }
        Button("Execution Settings", systemImage: "slider.horizontal.3") { settings = true }
        Button("Work Status", systemImage: "list.bullet.rectangle") { activity = true }
      }
      if let state = model.notificationState {
        Button {
          model.toggleNotifications()
        } label: {
          if state.muted {
            Label("Unmute notifications", systemImage: "bell")
          } else {
            Label("Mute notifications", systemImage: "bell.slash")
          }
        }
        .disabled(model.mutingNotifications)
      }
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
    .disabled(model.current == nil && !model.completedStart)
  }

  private var showsEmptyConversation: Bool {
    model.state.loaded && model.visibleMessages.isEmpty
      && model.pending.isEmpty && model.questions.isEmpty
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

  private var transcriptHead: TranscriptHead? {
    guard scenePhase == .active, model.state.loaded else { return nil }
    return TranscriptHead(
      conversationID: model.state.conversationID, order: model.visibleMessages.last?.order ?? 0,
      pending: Set(model.pending.map(\.id)), questions: Set(model.questions.map(\.id)))
  }

  private var previousHead: TranscriptHead? {
    guard !reduceMotion, scroll.following, scenePhase == .active, let displayedHead,
      displayedHead.conversationID == nil
        || displayedHead.conversationID == model.state.conversationID
    else { return nil }
    // A batch of zero-height arrivals leaves the lazy stack without a visible
    // row to anchor when the keyboard changes the available height.
    if let penultimate = model.visibleMessages.dropLast().last,
      penultimate.order > displayedHead.order
    {
      return nil
    }
    return displayedHead
  }

  private var readBoundaryLine: some View {
    Rectangle()
      .fill(ChapchooTheme.accentText.opacity(0.32))
      .background(ChapchooTheme.border)
      .frame(height: 1)
      .accessibilityHidden(true)
  }

  private func transcript(
    bottomInset: CGFloat, approvals: [WorkSessionApproval],
    select: @escaping (WorkSessionApproval) -> Void
  ) -> some View {
    let previous = previousHead
    return ScrollView {
      // Keep scroll targets full width. The inset belongs inside each target.
      LazyVStack(spacing: ChapchooMetrics.largeSpacing) {
        ForEach(model.visibleMessages) { message in
          VStack(alignment: .leading, spacing: ChapchooMetrics.smallSpacing) {
            if model.unreadMarker == message.id {
              HStack(spacing: ChapchooMetrics.mediumSpacing) {
                readBoundaryLine
                Text("Read up to here")
                  .font(.system(size: readBoundarySize, weight: .medium))
                  .foregroundStyle(ChapchooTheme.accentText)
                  .multilineTextAlignment(.center)
                  .layoutPriority(1)
                readBoundaryLine
              }
              .padding(.bottom, ChapchooMetrics.smallSpacing)
            }
            MessageRow(
              agent: model.agent, message: message,
              preview: { attachment in
                guard let conversation = model.state.conversationID else { return nil }
                return try? await active.chatPreview(
                  attachment, message: message, agent: model.agent, conversationID: conversation)
              },
              open: { attachment in model.openOriginal(attachment, message: message) }
            )
          }
          .chatColumn()
          .transcriptArrival(previous?.precedes(message) == true)
          .id(message.id)
          .background {
            GeometryReader { geometry in
              Color.clear.preference(
                key: ReceiptFramePreference.self,
                value: [message.id: geometry.frame(in: .scrollView(axis: .vertical))])
            }
          }
        }
        if !model.state.loaded, model.headlineError == nil {
          ChapchooLoading("Loading conversation…")
            .chatColumn()
            .accessibilityIdentifier("conversation-loading")
        }
        ForEach(model.pending) { item in
          OutgoingRow(item: item, model: model)
            .chatColumn()
            .transcriptArrival(previous?.pending.contains(item.id) == false && item.input == nil)
            .id(item.id)
        }
        ForEach(model.questions) { item in
          Button("Respond to Request", systemImage: "questionmark.bubble") { question = item }
            .disabled(!model.connected || model.activityReadFailed || model.working)
            .chatColumn(alignment: .leading)
            .transcriptArrival(previous?.questions.contains(item.id) == false)
        }
        ForEach(approvals) { request in
          WorkSessionApprovalButton(request: request) { select(request) }
            .chatColumn(alignment: .leading)
        }
      }
      .scrollTargetLayout()
      .overlay(alignment: .top) {
        // Mount after deceleration so a prepend keeps the current row anchored.
        if gestureHead == nil, model.hasOlder, let first = model.visibleMessages.first {
          Color.clear.frame(height: 1)
            .onScrollVisibilityChange { visible in
              if visible { model.readOlder() }
            }
            .id(first.id)
        }
      }
      .padding(.top, ChapchooTheme.contentPadding)
      .padding(.bottom, bottomInset + ChapchooTheme.contentPadding)
      .onPreferenceChange(ReceiptFramePreference.self) { frames in
        receiptFrames.items = frames
        if let id = scroll.measuring, let frame = frames[id], frame.height > 0 {
          withAnimation(reduceMotion ? nil : .easeInOut) { scroll.follow() }
        }
        positionOpeningMessage()
        if let notification, notificationIsVisible(notification) {
          finishNotification(notification.id, true)
        }
        observeReadableMessages()
      }
    }
    // Lazy rows must stay inside the scroll viewport until they leave the
    // fade. Keep the top anchor clear of the header and include the composer
    // in content height so bottom tracking uses the same edge as the reader.
    .contentMargins(.top, headerHeight, for: .scrollContent)
    .contentMargins(.top, headerHeight, for: .scrollIndicators)
    .contentMargins(.bottom, bottomInset, for: .scrollIndicators)
    .scrollDismissesKeyboard(.interactively)
    .accessibilityIdentifier("chat-transcript")
    .defaultScrollAnchor(.bottom, for: .alignment)
    .transcriptScroll($scroll, latest: model.visibleMessages.last?.id, tolerance: 1)
    .overlay(alignment: .top) {
      if model.loadingOlder {
        ProgressView()
          .padding(8)
          .background(.regularMaterial, in: Circle())
          .padding(.top, headerHeight)
          .allowsHitTesting(false)
      }
    }
    .onScrollPhaseChange { _, phase, _ in
      if phase == .interacting
        || (phase == .decelerating && gestureHead == nil && !jumpRequested)
      {
        pendingVisit = false
        jumpRequested = false
        gestureHead = model.visibleMessages.last?.order
        observeReadableMessages()
      } else if phase == .idle {
        observeReadableMessages()
        gestureHead = nil
      }
    }
    .simultaneousGesture(
      TapGesture().onEnded {
        pendingVisit = false
        gestureHead = model.visibleMessages.last?.order
        observeReadableMessages()
        gestureHead = nil
      }
    )
    .onChange(of: scroll.readingAnchor) { model.visibleAnchorChanged(scroll.readingAnchor) }
    .onChange(of: model.scrollingTo, initial: true) { positionOpeningMessage() }
    .onChange(of: model.verifiedJumpTail?.id) { observeReadableMessages() }
    .onChange(of: model.notificationState) { observeReadableMessages() }
    .onChange(of: model.state.conversationID, initial: true) { refreshSavedReplies() }
    .onReceive(NotificationCenter.default.publisher(for: PendingNotificationReply.didChange)) { _ in
      refreshSavedReplies()
    }
    .sheet(isPresented: $savedReplies) {
      if let conversation = model.state.conversationID {
        SavedNotificationReplies(
          active: active, agentID: model.agent.id, conversationID: conversation)
      }
    }
    .task(id: model.notificationState?.muted) {
      if model.notificationState?.muted == true {
        await push.removeMutedAlerts(active.scope, agent: model.agent.id)
      }
    }
    .onChange(of: Set(model.questions.map(\.id))) { previous, current in
      if !current.isSubset(of: previous) { scroll.receivedLatest() }
    }
    .mask {
      GeometryReader { geometry in
        let height = max(1, geometry.size.height)
        let bottom = max(0, height - bottomInset)
        LinearGradient(
          stops: [
            .init(color: .clear, location: headerHeight * 0.35 / height),
            .init(
              color: .black,
              location: min(headerHeight + ChapchooTheme.contentPadding, bottom) / height),
            .init(color: .black, location: bottom / height),
            .init(
              color: .clear,
              location: max(bottom, height - ChapchooMetrics.extraLargeSpacing) / height),
          ], startPoint: .top, endPoint: .bottom)
      }
    }
    .overlay(alignment: .bottom) {
      if !scroll.following && voice.issue == nil {
        Button {
          pendingVisit = false
          gestureHead = nil
          jumpRequested = true
          // Resolve the lazy stack against an actual row before following
          // the trailing padding that keeps it above the composer.
          let unmeasured = model.visibleMessages.last.flatMap {
            receiptFrames.items[$0.id] == nil ? $0.id : nil
          }
          withAnimation(reduceMotion ? nil : .easeInOut) {
            scroll.follow(measuring: unmeasured)
          }
          observeReadableMessages()
        } label: {
          HStack(spacing: 6) {
            Image(systemName: "arrow.down").font(.body).accessibilityHidden(true)
            Group {
              if let count = model.notificationState?.unreadCount, count > 0 {
                Text("\(count) unread messages")
              } else {
                Text(scroll.unseen ? "View new messages" : "Scroll down")
              }
            }
            .font(.footnote)
            .contentTransition(.opacity)
          }
          .foregroundStyle(palette.ink)
          .padding(.horizontal, 14)
          .frame(minHeight: 44)
          .background { palette.floatingSurface(in: Capsule()) }
          .contentShape(Capsule())
        }
        .buttonStyle(.plain)
        .animation(reduceMotion ? nil : .easeInOut(duration: 0.26), value: scroll.unseen)
        .padding(.bottom, bottomInset + 12)
      }
    }
  }

  private var composer: some View {
    VStack(spacing: 0) {
      ChatWorkSummary(
        conversation: model.current?.conversation, palette: palette,
        maxHeight: min(336, viewportHeight * 0.42)
      ) {
        // The inset follows the animation. Resolve the lazy stack's final edge only
        // after its size settles and only while the reader is following new messages.
        if scroll.following && gestureHead == nil && !jumpRequested { scroll.follow() }
      }

      switch voice.phase {
      case .idle, .failed: textComposer
      case .connecting, .listening, .muted: voiceComposer
      }
    }
    .chatColumn()
    .padding(.bottom, composerBottomSpacing)
  }

  private var canStartVoice: Bool {
    guard model.canSend, !model.working, model.uploads.isEmpty,
      model.draft.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty,
      let snapshot = model.current
    else { return false }
    return snapshot.capture.status == .ready && snapshot.capture.hasNativeSessionID
      && !snapshot.capture.conversationID.isEmpty
      && snapshot.record.computer.connector == .connected
  }

  private func startVoice() {
    guard canStartVoice, let snapshot = model.current else { return }
    composerFocused = false
    voice.start(
      on: active, agentID: model.agent.id,
      conversationID: snapshot.capture.conversationID,
      refresh: { await model.refreshMessages() })
  }

  private var voiceComposer: some View {
    HStack(spacing: 8) {
      if voice.phase == .connecting {
        ProgressView().tint(palette.ink).accessibilityHidden(true)
      } else {
        Image(systemName: voice.phase == .muted ? "ellipsis" : "waveform")
          .font(.title3).foregroundStyle(palette.ink).accessibilityHidden(true)
      }
      VStack(alignment: .leading, spacing: 3) {
        if voice.phase == .connecting {
          Text("Connecting…").font(.subheadline.weight(.semibold))
        } else {
          Text(voice.phase == .muted ? "Microphone off" : "Voice conversation")
            .font(.subheadline.weight(.semibold))
          if let started = voice.started {
            Text(started, style: .timer).font(.caption.monospacedDigit())
              .foregroundStyle(ChapchooTheme.muted).accessibilityHidden(true)
          }
        }
      }
      Spacer()
      if voice.phase != .connecting {
        Button {
          voice.toggleMute()
        } label: {
          Image(systemName: voice.phase == .muted ? "mic.slash" : "mic")
            .frame(width: 20)
        }
        .buttonStyle(
          ChapchooActionStyle(
            emphasis: voice.phase == .muted ? .primary : .secondary, palette: palette)
        )
        .accessibilityLabel(voice.phase == .muted ? "Turn microphone on" : "Mute microphone")
      }
      Button {
        voice.end()
      } label: {
        Image(systemName: "xmark").frame(width: 20)
      }
      .buttonStyle(ChapchooActionStyle(palette: palette))
      .accessibilityLabel("End voice conversation")
    }
    .frame(minHeight: 68)
    .padding(8)
    .chapchooCard(
      fill: ChapchooTheme.surfaceWarm, border: ChapchooTheme.border,
      radius: ChapchooMetrics.controlRadius)
  }

  private var textComposer: some View {
    VStack(alignment: .leading, spacing: 8) {
      if let error = model.operationError ?? fileError {
        Text(error).font(.footnote).foregroundStyle(.secondary)
      }
      DraftAttachments(model: model)
      VStack(alignment: .leading, spacing: 4) {
        let placeholder = String(localized: "\(model.agent.name) · Message")
        ChatEditor(
          text: Binding(
            get: { model.draft },
            set: {
              guard model.draft != $0 else { return }
              model.draft = $0
              acknowledgeFromComposer()
            }
          ),
          focused: $composerFocused, label: placeholder, attach: model.upload
        )
        .overlay(alignment: .topLeading) {
          if model.draft.isEmpty {
            Text(placeholder).foregroundStyle(.placeholder).lineLimit(1)
              .allowsHitTesting(false).accessibilityHidden(true)
          }
        }
        .padding(.horizontal, 6)
        .padding(.top, 5)
        HStack(spacing: 8) {
          Menu("Attach", systemImage: "paperclip") {
            Button("Choose File", systemImage: "folder") { attachmentPicker = .file }
            Button("Choose Photo", systemImage: "photo") { attachmentPicker = .photo }
          }
          .labelStyle(.iconOnly)
          .frame(minWidth: ChapchooMetrics.touchTarget, minHeight: ChapchooMetrics.touchTarget)
          .tint(palette.ink)
          .disabled(!model.canUpload || model.uploadProgress != nil)
          Spacer()
          Text("Codex").font(.caption).foregroundStyle(ChapchooTheme.muted)
          if canStartVoice {
            Button(action: startVoice) {
              Image(systemName: "waveform").frame(width: 20)
            }
            .buttonStyle(ChapchooActionStyle(palette: palette))
            .accessibilityLabel("Start voice conversation")
            .accessibilityIdentifier("voice-start")
          } else {
            Button {
              acknowledgeFromComposer()
              let conversationID = model.current?.capture.conversationID
              if model.send(waitForCallEnd: {
                await voice.waitForEnd(conversationID: conversationID)
              }),
                !scroll.following
              {
                scroll.follow()
              }
            } label: {
              Image(systemName: "arrow.up").frame(width: 20)
            }
            .buttonStyle(ChapchooActionStyle(palette: palette))
            .accessibilityLabel("Send")
            .disabled(!model.canSubmitDraft)
          }
        }
      }
      .padding(8)
      .chapchooCard(
        fill: ChapchooTheme.surfaceWarm,
        border: composerFocused ? palette.ink : ChapchooTheme.border,
        radius: ChapchooMetrics.controlRadius
      )
      .background(KeyboardInputRegion())
    }
  }

}

extension View {
  fileprivate func chatColumn(alignment: Alignment = .center) -> some View {
    frame(maxWidth: ChapchooMetrics.readingMeasure, alignment: alignment)
      .padding(.horizontal, ChapchooTheme.contentPadding)
      .frame(maxWidth: .infinity)
  }
}

@MainActor
private final class ReceiptFrames {
  var items: [String: CGRect] = [:]

  func visible(in bounds: Range<CGFloat>) -> Set<String> {
    Set(
      items.compactMap { id, frame in
        let height = min(frame.maxY, bounds.upperBound) - max(frame.minY, bounds.lowerBound)
        return frame.height > 0 && height >= min(frame.height, 24) ? id : nil
      })
  }
}

private struct ReceiptFramePreference: PreferenceKey {
  static let defaultValue: [String: CGRect] = [:]

  static func reduce(
    value: inout [String: CGRect], nextValue: () -> [String: CGRect]
  ) {
    value.merge(nextValue()) { _, newest in newest }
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
        MessageBody(
          text: message.body, fromUser: message.fromUser, literal: message.voiceCaption == true)
      }
      if !message.attachments.isEmpty {
        ReceivedAttachments(files: message.attachments, preview: preview, open: open)
      }
    }
    .frame(maxWidth: .infinity, alignment: message.fromUser ? .trailing : .leading)
  }

}

private struct MessageBody: View {
  let text: String
  let fromUser: Bool
  var literal = false

  var body: some View {
    Group {
      if literal {
        Text(verbatim: text)
      } else {
        MarkdownContent(source: text, preserveLineBreaks: fromUser)
      }
    }
    .foregroundStyle(ChapchooTheme.ink)
    .textSelection(.enabled)
    .padding(fromUser ? 10 : 0)
    .background {
      if fromUser {
        RoundedRectangle(cornerRadius: ChapchooMetrics.surfaceRadius).fill(ChapchooTheme.selected)
      }
    }
  }

}

private struct OutgoingRow: View {
  let item: OutgoingMessage
  let model: ChatModel

  var body: some View {
    VStack(alignment: .trailing, spacing: 1) {
      Text("You").padding(.bottom, 5).font(.caption).foregroundStyle(.secondary)
      VStack(alignment: .trailing, spacing: 7) {
        if !item.text.isEmpty { MessageBody(text: item.text, fromUser: true) }
        if !item.attachments.isEmpty {
          let files =
            item.fileDetails.isEmpty
            ? item.attachments.map { AttachmentInfo(name: $0) } : item.fileDetails
          AttachmentCards(files: files, title: "Attachments") { file, _ in
            AttachmentCard(info: file) { EmptyView() }
          }
        }
        if let issue = item.attachmentIssue {
          Text(issue.message).font(.footnote).foregroundStyle(ChapchooTheme.danger)
        }
      }
      .opacity(0.6)
      .accessibilityElement(children: .contain)
      .accessibilityValue(item.failed ? Text("Delivery failed") : Text("Queued"))
      MessageRecovery(item: item, model: model)
    }
    .frame(maxWidth: .infinity, alignment: .trailing)
  }
}
