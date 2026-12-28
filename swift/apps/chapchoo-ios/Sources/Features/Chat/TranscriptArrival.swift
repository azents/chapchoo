import SwiftUI

/// Only compare the live end. Scrolling an existing row back into view is not an arrival.
struct TranscriptHead: Equatable {
  let conversationID: String?
  let order: Int64
  let pending: Set<String>
  let questions: Set<String>

  func precedes(_ message: ChatMessage) -> Bool {
    guard message.order > order else { return false }
    if message.fromUser, let request = message.inputRequestID, pending.contains(request) {
      return false
    }
    return true
  }
}

/// Keep the child at its natural width and height while revealing the row.
private struct ArrivalLayout: Layout {
  var progress: CGFloat

  var animatableData: CGFloat {
    get { progress }
    set { progress = newValue }
  }

  func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
    guard let row = subviews.first else { return .zero }
    let size = row.sizeThatFits(ProposedViewSize(width: proposal.width, height: nil))
    return CGSize(width: size.width, height: size.height * progress)
  }

  func placeSubviews(
    in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()
  ) {
    subviews.first?.place(
      at: bounds.origin, anchor: .topLeading,
      proposal: ProposedViewSize(width: bounds.width, height: nil))
  }
}

extension View {
  func transcriptArrival(_ arriving: Bool) -> some View {
    ArrivalLayout(progress: arriving ? 0 : 1) {
      self.opacity(arriving ? 0 : 1).offset(y: arriving ? 10 : 0)
    }
    .clipped()
  }
}
