import SwiftUI

/// Content growth can move the bottom out of view without the reader scrolling.
struct TranscriptScroll {
  var position: ScrollPosition
  private(set) var following: Bool
  private(set) var unseen = false

  init(selected: String? = nil) {
    following = selected == nil
    position =
      selected.map { ScrollPosition(id: $0, anchor: .top) }
      ?? ScrollPosition(idType: String.self, edge: .bottom)
  }

  var readingAnchor: String? {
    following ? nil : position.viewID(type: String.self)
  }

  mutating func follow() {
    following = true
    unseen = false
    position.scrollTo(edge: .bottom)
  }

  mutating func beginReading() {
    following = false
  }

  mutating func receivedLatest() {
    if following {
      follow()
    } else {
      unseen = true
    }
  }
}

extension View {
  func transcriptScroll(_ scroll: Binding<TranscriptScroll>, latest: String?, tolerance: CGFloat)
    -> some View
  {
    self
      .defaultScrollAnchor(.bottom, for: .initialOffset)
      .defaultScrollAnchor(scroll.wrappedValue.following ? .bottom : nil, for: .sizeChanges)
      .scrollPosition(scroll.position, anchor: .top)
      .onScrollPhaseChange { previous, current, context in
        if current == .interacting {
          scroll.wrappedValue.beginReading()
        } else if current == .idle, previous == .interacting || previous == .decelerating {
          let geometry = context.geometry
          if geometry.visibleRect.maxY + tolerance >= geometry.contentSize.height {
            scroll.wrappedValue.follow()
          }
        }
      }
      .onChange(of: latest) { previous, current in
        if current != nil, previous != nil || scroll.wrappedValue.following {
          scroll.wrappedValue.receivedLatest()
        }
      }
  }
}
