import SwiftUI

struct TaskMarkdownView: View {
  let source: String

  var body: some View {
    VStack(alignment: .leading, spacing: 8) {
      ForEach(MarkdownBlock.parse(source)) { block in
        switch block.content {
        case .line(let line):
          render(line)
        case .table(let rows):
          ScrollView(.horizontal) {
            Grid(alignment: .leading, horizontalSpacing: 12, verticalSpacing: 8) {
              ForEach(rows) { row in
                GridRow {
                  ForEach(row.cells) { cell in
                    Text(cell.text)
                      .font(row.header ? .subheadline.weight(.semibold) : .subheadline)
                      .frame(maxWidth: 220, alignment: .leading)
                      .fixedSize(horizontal: false, vertical: true)
                  }
                }
              }
            }
            .padding(8)
          }
        }
      }
    }
    .textSelection(.enabled)
    .frame(maxWidth: .infinity, alignment: .leading)
  }

  @ViewBuilder
  private func render(_ line: MarkdownLine) -> some View {
    switch line.kind {
    case .header(let level):
      Text(line.text)
        .font(level == 1 ? .title3.weight(.semibold) : .headline)
        .accessibilityAddTraits(.isHeader)
    case .thematicBreak:
      Divider()
    case .codeBlock:
      ScrollView(.horizontal) { Text(line.text).font(.system(.subheadline, design: .monospaced)) }
    default:
      if let prefix = line.renderedPrefix {
        HStack(alignment: .firstTextBaseline, spacing: 8) {
          Text(prefix)
          Text(line.text)
        }
        .padding(.leading, CGFloat(max(0, line.depth - 1)) * 12)
      } else {
        Text(line.text)
      }
    }
  }
}

private struct MarkdownLine {
  var text: AttributedString
  var kind: PresentationIntent.Kind
  var ordinal: Int?
  var ordered = false
  var depth = 0

  var prefix: String? {
    guard let ordinal else { return nil }
    if String(text.characters).hasPrefix("[ ] ") { return "☐" }
    if String(text.characters).lowercased().hasPrefix("[x] ") { return "☑" }
    return ordered ? "\(ordinal)." : "•"
  }

  mutating func removeCheckboxMarker() {
    if let marker = prefix, marker == "☐" || marker == "☑" {
      text.characters.removeFirst(4)
      checkbox = marker
    }
  }

  private var checkbox: String?

  var renderedPrefix: String? { checkbox ?? prefix }

  init(text: AttributedString, kind: PresentationIntent.Kind) {
    self.text = text
    self.kind = kind
  }
}

private struct MarkdownRow: Identifiable {
  struct Cell: Identifiable {
    let id: Int
    var text: AttributedString
  }

  let id: Int
  let header: Bool
  var cells: [Cell]
}

private struct MarkdownBlock: Identifiable {
  enum Content {
    case line(MarkdownLine)
    case table([MarkdownRow])
  }

  let id: Int
  var content: Content

  static func parse(_ source: String) -> [Self] {
    guard let parsed = try? AttributedString(markdown: source) else {
      return [Self(id: 0, content: .line(.init(text: AttributedString(source), kind: .paragraph)))]
    }
    var blocks: [Self] = []
    for run in parsed.runs {
      var text = AttributedString(parsed[run.range])
      if let link = run.link,
        !["https", "http", "mailto"].contains(link.scheme?.lowercased() ?? "")
      {
        text.link = nil
      }
      let intents = run.presentationIntent?.components ?? []
      if let table = intents.first(where: { if case .table = $0.kind { true } else { false } }),
        let row = intents.first(where: {
          if case .tableRow = $0.kind { true } else { $0.kind == .tableHeaderRow }
        }),
        let cell = intents.first, case .tableCell = cell.kind
      {
        var rows: [MarkdownRow] = []
        if let previous = blocks.last, previous.id == table.identity,
          case .table(let existing) = previous.content
        {
          rows = existing
          blocks.removeLast()
        }
        if rows.last?.id != row.identity {
          rows.append(MarkdownRow(id: row.identity, header: row.kind == .tableHeaderRow, cells: []))
        }
        if var last = rows.popLast() {
          if let index = last.cells.indices.last, last.cells[index].id == cell.identity {
            last.cells[index].text += text
          } else {
            last.cells.append(.init(id: cell.identity, text: text))
          }
          rows.append(last)
        }
        blocks.append(Self(id: table.identity, content: .table(rows)))
        continue
      }
      let id = intents.first?.identity ?? 0
      if let previous = blocks.last, previous.id == id, case .line(var line) = previous.content {
        line.text += text
        blocks[blocks.count - 1].content = .line(line)
      } else {
        var line = MarkdownLine(text: text, kind: intents.first?.kind ?? .paragraph)
        for intent in intents {
          switch intent.kind {
          case .listItem(let ordinal) where line.ordinal == nil: line.ordinal = ordinal
          case .orderedList, .unorderedList:
            if line.depth == 0 { line.ordered = intent.kind == .orderedList }
            line.depth += 1
          default: break
          }
        }
        blocks.append(Self(id: id, content: .line(line)))
      }
    }
    return blocks.map { block in
      guard case .line(var line) = block.content else { return block }
      line.removeCheckboxMarker()
      return Self(id: block.id, content: .line(line))
    }
  }
}
