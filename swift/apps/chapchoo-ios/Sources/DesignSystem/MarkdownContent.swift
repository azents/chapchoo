import SwiftUI

struct MarkdownContent: View {
  let source: String
  var preserveLineBreaks = false

  var body: some View {
    let document = MarkdownDocument(source, preserveLineBreaks: preserveLineBreaks)
    MarkdownBlocks(blocks: document.blocks)
      .textSelection(.enabled)
      .tint(ChapchooTheme.linkText)
  }
}

private struct MarkdownBlocks: View {
  let blocks: [MarkdownDocument.Block]

  var body: some View {
    VStack(alignment: .leading, spacing: ChapchooMetrics.mediumSpacing) {
      ForEach(blocks.indices, id: \.self) { index in
        content(blocks[index])
      }
    }
  }

  @ViewBuilder
  private func content(_ block: MarkdownDocument.Block) -> some View {
    switch block {
    case .paragraph(let text):
      Text(text)
    case .heading(let level, let text):
      Text(text)
        .font(headingFont(level))
        .accessibilityAddTraits(.isHeader)
    case .code(let source):
      Text(verbatim: source)
        .font(.footnote.monospaced())
        .fixedSize(horizontal: false, vertical: true)
    case .divider:
      Divider()
    case .quote(let body):
      MarkdownBlocks(blocks: body)
        .padding(.leading, ChapchooMetrics.mediumSpacing)
        .overlay(alignment: .leading) {
          Rectangle().fill(ChapchooTheme.border).frame(width: 3)
            .accessibilityHidden(true).allowsHitTesting(false)
        }
    case .list(let items):
      VStack(alignment: .leading, spacing: ChapchooMetrics.smallSpacing) {
        ForEach(items.indices, id: \.self) { index in
          HStack(alignment: .firstTextBaseline, spacing: ChapchooMetrics.smallSpacing) {
            Text(verbatim: items[index].marker)
            MarkdownBlocks(blocks: items[index].blocks)
          }
        }
      }
    case .table(let columns, let rows):
      ScrollView(.horizontal) {
        Grid(
          alignment: .leading, horizontalSpacing: ChapchooMetrics.mediumSpacing,
          verticalSpacing: ChapchooMetrics.smallSpacing
        ) {
          ForEach(rows.indices, id: \.self) { row in
            GridRow(alignment: .top) {
              ForEach(rows[row].indices, id: \.self) { column in
                TableCell {
                  Text(rows[row][column])
                    .fontWeight(row == 0 ? .semibold : .regular)
                    .fixedSize(horizontal: false, vertical: true)
                }
                .gridColumnAlignment(alignment(columns[column]))
              }
            }
          }
        }
        .padding(.vertical, ChapchooMetrics.smallSpacing)
      }
      .fixedSize(horizontal: false, vertical: true)
    }
  }

  private func alignment(_ column: MarkdownDocument.Column) -> HorizontalAlignment {
    switch column {
    case .leading: .leading
    case .center: .center
    case .trailing: .trailing
    }
  }

  private func headingFont(_ level: Int) -> Font {
    switch level {
    case 1: .title2.bold()
    case 2: .title3.bold()
    case 3: .headline
    case 4: .body.bold()
    case 5: .subheadline.bold()
    default: .footnote.bold()
    }
  }
}

// Grid measures ideal cell sizes before placing columns. Use the same wrap
// width in both passes so a multiline cell contributes its full height.
private struct TableCell: Layout {
  private let wrapping = ProposedViewSize(width: 220, height: nil)

  func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
    subviews.first?.sizeThatFits(wrapping) ?? .zero
  }

  func placeSubviews(
    in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()
  ) {
    subviews.first?.place(at: bounds.origin, anchor: .topLeading, proposal: wrapping)
  }
}
