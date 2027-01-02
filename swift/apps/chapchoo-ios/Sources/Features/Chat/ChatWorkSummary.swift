import SwiftUI

struct ChatWorkSummary: View {
  let conversation: Chapchoo_Conversations_OwnerConversation?
  let palette: AgentColors
  let maxHeight: CGFloat
  let resizeCompleted: () -> Void
  @Environment(\.accessibilityReduceMotion) private var reduceMotion
  @State private var expanded = false
  @State private var listHeight: CGFloat = 0
  @State private var pressed = false
  @State private var loaded = false

  private var resize: Animation? {
    reduceMotion ? nil : .spring(duration: 0.35, bounce: 0)
  }

  private var work: Chapchoo_Conversations_ConversationWorkSummary? {
    guard let conversation, conversation.hasWork else { return nil }
    return conversation.work
  }

  var body: some View {
    VStack(spacing: 0) {
      if let work {
        let shape = RoundedRectangle(cornerRadius: 27)
        VStack(spacing: 0) {
          header(work)
          if !work.tasks.isEmpty {
            ScrollView {
              ChapchooStack(gap: .group) {
                ForEach(Array(work.tasks.enumerated()), id: \.offset) { _, task in
                  step(task)
                }
              }
              .padding(.vertical, ChapchooMetrics.mediumSpacing)
              .frame(maxWidth: .infinity, alignment: .leading)
              .onGeometryChange(for: CGFloat.self) {
                $0.size.height
              } action: { height in
                withAnimation(expanded ? resize : nil, completionCriteria: .removed) {
                  listHeight = height
                } completion: {
                  if expanded && listHeight == height { resizeCompleted() }
                }
              }
            }
            .scrollBounceBehavior(.basedOnSize)
            .overlay(alignment: .top) { Divider() }
            .modifier(WorkSectionHeight(.list, expanded ? min(maxHeight, listHeight) : 0))
            .clipped()
            .allowsHitTesting(expanded)
            .accessibilityHidden(!expanded)
          }
        }
        .padding(
          .horizontal, expanded ? ChapchooMetrics.extraLargeSpacing : ChapchooMetrics.largeSpacing
        )
        .frame(maxWidth: expanded ? ChapchooMetrics.readingMeasure : 352)
        .background { palette.floatingSurface(in: shape) }
        .overlay { shape.fill(palette.ink.opacity(pressed ? 0.08 : 0)).allowsHitTesting(false) }
        .clipShape(shape)
        .padding(.bottom, ChapchooMetrics.smallSpacing)
        .transition(.scale(scale: 0.04, anchor: .bottom).combined(with: .opacity))
      }
    }
    .animation(
      reduceMotion || !loaded ? nil : .spring(duration: work == nil ? 0.42 : 0.58, bounce: 0.22),
      value: work != nil
    )
    .onChange(of: conversation != nil, initial: true) { _, ready in
      if ready { loaded = true }
    }
    .onChange(of: work?.id) { _, _ in
      expanded = false
      pressed = false
    }
  }

  private func header(_ work: Chapchoo_Conversations_ConversationWorkSummary) -> some View {
    let done = work.tasks.count { $0.status == .completed }
    let count = "\(done)/\(work.tasks.count)"
    let title = String(localized: "Current work")
    let waiting = work.waitingForInput ? ", " + String(localized: "Waiting for your reply") : ""
    return Button {
      let destination = !expanded
      withAnimation(resize, completionCriteria: .removed) {
        expanded = destination
      } completion: {
        if expanded == destination { resizeCompleted() }
      }
    } label: {
      HStack(spacing: ChapchooMetrics.smallSpacing) {
        Image(systemName: work.waitingForInput ? "clock" : "circle.inset.filled")
        Text(work.title).fontWeight(.semibold).lineLimit(expanded ? 2 : 1)
          .frame(maxWidth: .infinity, alignment: .leading)
        Text(verbatim: count).font(.caption.monospacedDigit()).fixedSize()
        Image(systemName: expanded ? "chevron.down" : "chevron.up").font(.caption)
      }
      .font(.subheadline)
      .foregroundStyle(palette.ink)
      .modifier(WorkSectionHeight(.header, expanded ? 52 : ChapchooMetrics.touchTarget))
      .contentShape(.rect)
    }
    .buttonStyle(WorkPressStyle(pressed: $pressed))
    .accessibilityLabel(Text(verbatim: "\(title), \(work.title)\(waiting), \(count)"))
    .accessibilityIdentifier("current-work")
  }

  private func step(_ task: Chapchoo_Conversations_ConversationWorkTask) -> some View {
    let active = task.status == .inProgress
    let done = task.status == .completed
    let status: LocalizedStringKey = active ? "In progress" : done ? "Completed" : "Pending"
    return HStack(alignment: .firstTextBaseline, spacing: ChapchooMetrics.smallSpacing) {
      Image(systemName: active ? "circle.inset.filled" : done ? "checkmark.circle" : "circle")
        .foregroundStyle(done ? ChapchooTheme.success : active ? palette.ink : ChapchooTheme.muted)
        .accessibilityHidden(true)
      Text(task.text).fontWeight(active ? .semibold : .regular)
        .foregroundStyle(active ? ChapchooTheme.ink : ChapchooTheme.quiet)
        .fixedSize(horizontal: false, vertical: true)
        .accessibilityValue(Text(status))
    }
    .font(.subheadline)
  }
}

// Give the composer a layout height on every frame. Its geometry drives the
// transcript's bottom inset, including when the user reverses the animation.
private struct WorkSectionHeight: ViewModifier, Animatable {
  enum Section { case header, list }

  let section: Section
  var height: CGFloat

  init(_ section: Section, _ height: CGFloat) {
    self.section = section
    self.height = height
  }

  nonisolated var animatableData: CGFloat {
    get { height }
    set { height = newValue }
  }

  func body(content: Content) -> some View {
    switch section {
    case .header: content.frame(minHeight: height)
    case .list: content.frame(height: max(0, height))
    }
  }
}

private struct WorkPressStyle: ButtonStyle {
  @Binding var pressed: Bool
  func makeBody(configuration: Configuration) -> some View {
    configuration.label.onChange(of: configuration.isPressed) { _, down in pressed = down }
  }
}
