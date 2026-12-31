import Foundation
import SwiftUI
import cmark_gfm
import cmark_gfm_extensions

struct MarkdownDocument {
  struct Item {
    let marker: String
    let blocks: [Block]
  }

  enum Column { case leading, center, trailing }

  enum Block {
    case paragraph(AttributedString)
    case heading(Int, AttributedString)
    case code(String)
    case quote([Block])
    case list([Item])
    case table([Column], [[AttributedString]])
    case divider

    var plainText: String {
      switch self {
      case .paragraph(let text), .heading(_, let text): String(text.characters)
      case .code(let code): code
      case .quote(let blocks): blocks.map(\.plainText).joined(separator: " ")
      case .list(let items): items.flatMap(\.blocks).map(\.plainText).joined(separator: " ")
      case .table(_, let rows): rows.joined().map { String($0.characters) }.joined(separator: " ")
      case .divider: ""
      }
    }
  }

  let blocks: [Block]

  init(_ source: String, preserveLineBreaks: Bool = false) {
    blocks = Parser(preserveLineBreaks: preserveLineBreaks).parse(source)
  }

  var plainText: String { blocks.map(\.plainText).joined(separator: " ") }
}

// The C tree and parser stay within one synchronous parse. Only Swift values
// cross the rendering boundary, and no source HTML or image URL is rendered.
private struct Parser {
  typealias Node = UnsafeMutablePointer<cmark_node>
  typealias Block = MarkdownDocument.Block
  let preserveLineBreaks: Bool

  func parse(_ source: String) -> [Block] {
    cmark_gfm_core_extensions_ensure_registered()
    guard let parser = cmark_parser_new(CMARK_OPT_FOOTNOTES | CMARK_OPT_VALIDATE_UTF8) else {
      return [.paragraph(AttributedString(source))]
    }
    defer { cmark_parser_free(parser) }
    for name in ["table", "strikethrough", "tasklist", "autolink"] {
      guard let ext = cmark_find_syntax_extension(name) else {
        return [.paragraph(AttributedString(source))]
      }
      cmark_parser_attach_syntax_extension(parser, ext)
    }
    cmark_parser_feed(parser, source, source.utf8.count)
    guard let root = cmark_parser_finish(parser) else {
      return [.paragraph(AttributedString(source))]
    }
    defer { cmark_node_free(root) }
    return blocks(root, depth: 0)
  }

  private func children(_ node: Node) -> some Sequence<Node> {
    sequence(state: cmark_node_first_child(node)) { current in
      guard let child = current else { return nil }
      current = cmark_node_next(child)
      return child
    }
  }

  private func kind(_ node: Node) -> String {
    String(cString: cmark_node_get_type_string(node))
  }

  private func literal(_ node: Node) -> String {
    guard let value = cmark_node_get_literal(node) else { return "" }
    return String(cString: value)
  }

  private func blocks(_ parent: Node, depth: Int) -> [Block] {
    // Bound recursive layout even for adversarially nested remote messages.
    if depth >= 32 { return [.paragraph(inline(parent))] }
    var output: [Block] = []
    var notes: [MarkdownDocument.Item] = []
    for node in children(parent) {
      if cmark_node_get_type(node) == CMARK_NODE_FOOTNOTE_DEFINITION {
        notes.append(.init(marker: "[\(notes.count + 1)]", blocks: blocks(node, depth: depth + 1)))
        continue
      }
      switch kind(node) {
      case "paragraph":
        let text = inline(node)
        if !text.characters.isEmpty { output.append(.paragraph(text)) }
      case "heading":
        output.append(.heading(Int(cmark_node_get_heading_level(node)), inline(node)))
      case "code_block":
        let source = literal(node)
        output.append(.code(source.hasSuffix("\n") ? String(source.dropLast()) : source))
      case "thematic_break":
        output.append(.divider)
      case "block_quote":
        output.append(.quote(blocks(node, depth: depth + 1)))
      case "list":
        let ordered = cmark_node_get_list_type(node) == CMARK_ORDERED_LIST
        let start = Int(cmark_node_get_list_start(node))
        let items = children(node).enumerated().map { index, item -> MarkdownDocument.Item in
          let marker: String
          if kind(item) == "tasklist" {
            marker = cmark_gfm_extensions_get_tasklist_item_checked(item) ? "☑" : "☐"
          } else {
            marker = ordered ? "\(start + index)." : "•"
          }
          return .init(marker: marker, blocks: blocks(item, depth: depth + 1))
        }
        output.append(.list(items))
      case "table":
        let columnCount = Int(cmark_gfm_extensions_get_table_columns(node))
        let alignments = cmark_gfm_extensions_get_table_alignments(node)
        let columns = (0..<columnCount).map { index -> MarkdownDocument.Column in
          switch alignments?[index] {
          case UInt8(ascii: "c"): .center
          case UInt8(ascii: "r"): .trailing
          default: .leading
          }
        }
        output.append(
          .table(columns, children(node).map { children($0).prefix(columnCount).map(inline) }))
      default: continue
      }
    }
    if !notes.isEmpty { output.append(.list(notes)) }
    return output
  }

  private func inline(_ parent: Node) -> AttributedString {
    var result = AttributedString()
    guard let iterator = cmark_iter_new(parent) else { return result }
    defer { cmark_iter_free(iterator) }
    var styles: [AttributeContainer] = []
    var attributes = AttributeContainer()
    while true {
      let event = cmark_iter_next(iterator)
      guard event != CMARK_EVENT_DONE, let node = cmark_iter_get_node(iterator) else { break }
      if node == parent { continue }
      if event == CMARK_EVENT_EXIT {
        if let previous = styles.popLast() { attributes = previous }
        continue
      }
      let name = kind(node)
      let text: String
      if cmark_node_get_type(node) == CMARK_NODE_FOOTNOTE_REFERENCE {
        styles.append(attributes)
        text = "[\(literal(node))]"
      } else {
        switch name {
        case "text", "code", "code_block": text = literal(node)
        case "softbreak": text = preserveLineBreaks ? "\n" : " "
        case "linebreak": text = "\n"
        case "html_inline", "html_block": continue
        default:
          styles.append(attributes)
          var intent = attributes.inlinePresentationIntent ?? []
          switch name {
          case "emph": intent.insert(.emphasized)
          case "strong": intent.insert(.stronglyEmphasized)
          case "strikethrough": intent.insert(.strikethrough)
          case "link":
            if let value = cmark_node_get_url(node), let url = URL(string: String(cString: value)),
              let scheme = url.scheme?.lowercased(), ["https", "http", "mailto"].contains(scheme)
            {
              attributes.link = url
              attributes.underlineStyle = Text.LineStyle(
                pattern: .solid, color: ChapchooTheme.linkUnderline)
            }
          default: break
          }
          attributes.inlinePresentationIntent = intent
          continue
        }
      }
      var span = attributes
      if name == "code" {
        span.inlinePresentationIntent = (span.inlinePresentationIntent ?? []).union(.code)
      }
      result += AttributedString(text, attributes: span)
    }
    return result
  }
}
