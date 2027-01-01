import SwiftUI

/// Content growth can move the bottom out of view without the reader scrolling.
struct TranscriptScroll {
  var position: ScrollPosition
  private(set) var following: Bool
  private(set) var unseen = false
  private(set) var measuring: String?

  init(selected: String? = nil) {
    following = selected == nil
    position =
      selected.map { ScrollPosition(id: $0, anchor: .top) }
      ?? ScrollPosition(idType: String.self, edge: .bottom)
  }

  var readingAnchor: String? {
    following ? nil : position.viewID(type: String.self)
  }

  mutating func follow(measuring id: String? = nil) {
    following = true
    unseen = false
    measuring = id
    if let id {
      position.scrollTo(id: id, anchor: .bottom)
    } else {
      position.scrollTo(edge: .bottom)
    }
  }

  mutating func beginReading() {
    measuring = nil
    following = false
  }

  mutating func updateReadingGesture(atBottom: Bool) {
    measuring = nil
    if atBottom {
      following = true
      unseen = false
    } else {
      beginReading()
    }
  }

  // A fast swipe can reach deceleration without a separate interaction callback.
  mutating func finishReadingGesture(atBottom: Bool) {
    if atBottom {
      follow()
    } else {
      beginReading()
    }
  }

  mutating func receivedLatest() {
    // Size changes already anchor the viewport. Reissuing an edge scroll during
    // layout can target the previous height of a lazy, multiline transcript.
    if !following { unseen = true }
  }
}

extension View {
  func transcriptScroll(_ scroll: Binding<TranscriptScroll>, latest: String?, tolerance: CGFloat)
    -> some View
  {
    self
      .defaultScrollAnchor(.bottom, for: .initialOffset)
      .defaultScrollAnchor(scroll.wrappedValue.following ? .bottom : nil, for: .sizeChanges)
      .scrollPosition(scroll.position, anchor: scroll.wrappedValue.following ? .bottom : .top)
      .onScrollPhaseChange { previous, current, context in
        if current == .interacting || current == .decelerating {
          let geometry = context.geometry
          scroll.wrappedValue.updateReadingGesture(
            atBottom: geometry.visibleRect.maxY + tolerance >= geometry.contentSize.height)
        } else if current == .idle, previous == .interacting || previous == .decelerating {
          let geometry = context.geometry
          scroll.wrappedValue.finishReadingGesture(
            atBottom: geometry.visibleRect.maxY + tolerance >= geometry.contentSize.height)
        }
      }
      .onScrollGeometryChange(for: Bool.self) { geometry in
        geometry.visibleRect.maxY + tolerance >= geometry.contentSize.height
      } action: { _, atBottom in
        guard scroll.wrappedValue.position.isPositionedByUser else { return }
        scroll.wrappedValue.updateReadingGesture(atBottom: atBottom)
      }
      .onChange(of: latest) { previous, current in
        if current != nil, previous != nil || scroll.wrappedValue.following {
          scroll.wrappedValue.receivedLatest()
        }
      }
  }
}
