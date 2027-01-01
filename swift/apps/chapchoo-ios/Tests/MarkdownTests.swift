import Foundation
import SwiftUI
import Testing

@testable import Chapchoo

@Test func markdownSeparatesQuotedBlocksAndPreservesInlineFormatting() throws {
  let document = MarkdownDocument(
    """
    ## Summary

    > **First** `send`
    > second
    >
    > > Inner

    Outside

    ---

    ```swift
    > code
    ```
    """)
  let blocks = document.blocks
  try #require(blocks.count == 5)
  guard case .heading(2, _) = blocks[0], case .quote(let quoted) = blocks[1],
    case .paragraph(let outside) = blocks[2], case .divider = blocks[3],
    case .code(let code) = blocks[4], quoted.count == 2,
    case .paragraph(let text) = quoted[0], case .quote = quoted[1]
  else {
    Issue.record("Markdown block boundaries changed")
    return
  }
  #expect(String(text.characters) == "First send second")
  #expect(text.runs.contains { $0.inlinePresentationIntent?.contains(.stronglyEmphasized) == true })
  #expect(text.runs.contains { $0.inlinePresentationIntent?.contains(.code) == true })
  #expect(String(outside.characters) == "Outside")
  #expect(code == "> code")
}

@Test func markdownPreservesExplicitAndUserLineBreaks() {
  let source = "one\ntwo  \nthree"
  #expect(MarkdownDocument(source).plainText == "one two\nthree")
  #expect(MarkdownDocument(source, preserveLineBreaks: true).plainText == "one\ntwo\nthree")
}

@Test func markdownRendersGitHubExtensions() throws {
  let document = MarkdownDocument(
    """
    3. first
       - [x] yes
       - [ ] no

    | A | B | C |
    | - | :-: | -: |
    | 1 | | 3 |

    ~~old~~ www.example.org [^note]

    [^note]: Details
    """)
  try #require(document.blocks.count == 4)
  guard case .list(let list) = document.blocks[0],
    let item = list.first, case .list(let tasks) = item.blocks.last,
    case .table(let columns, let rows) = document.blocks[1],
    case .paragraph(let text) = document.blocks[2],
    case .list(let notes) = document.blocks[3]
  else {
    Issue.record("Expected a nested task list, table and footnotes")
    return
  }
  #expect(item.marker == "3.")
  #expect(tasks.map(\.marker) == ["☑", "☐"])
  #expect(columns == [.leading, .center, .trailing])
  #expect(rows.last?.map { String($0.characters) } == ["1", "", "3"])
  #expect(text.runs.contains { $0.inlinePresentationIntent?.contains(.strikethrough) == true })
  #expect(text.runs.contains { $0.link?.host == "www.example.org" })
  #expect(String(text.characters).hasSuffix("[1]"))
  #expect(notes.first?.marker == "[1]")
}

@Test func markdownDropsHTMLAndRemoteImagesAndRestrictsLinkSchemes() throws {
  let document = MarkdownDocument(
    """
    <script>ignored()</script>

    <b>hello</b> ![alt](https://example.org/pixel) [bad](javascript:run) [ok](https://example.org)
    """)
  #expect(document.plainText == "hello alt bad ok")
  guard case .paragraph(let text) = document.blocks.first else {
    Issue.record("Missing paragraph")
    return
  }
  #expect(text.runs.compactMap { $0.link?.absoluteString } == ["https://example.org"])
  #expect(text.runs.allSatisfy { $0.imageURL == nil })
}

@Test @MainActor
func markdownUnderlinesOnlyActiveLinksAndPreservesEmphasis() throws {
  let source =
    "Read [the guide](https://example.org) or **[send mail](mailto:test@example.org)**. [Invalid](javascript:run)"
  guard case .paragraph(let text) = MarkdownDocument(source).blocks.first else {
    Issue.record("Missing paragraph")
    return
  }
  let links = text.runs.filter { $0.link != nil }
  #expect(links.count == 2)
  #expect(links.last?.inlinePresentationIntent?.contains(.stronglyEmphasized) == true)
  let line = Text.LineStyle(pattern: .solid, color: ChapchooTheme.linkUnderline)
  for run in text.runs {
    #expect(run.underlineStyle == (run.link == nil ? nil : line))
  }
  for appearance in [ColorScheme.light, .dark] {
    let content = MarkdownContent(source: source)
      .foregroundStyle(ChapchooTheme.ink)
      .frame(width: 330, alignment: .leading)
      .padding()
      .background(ChapchooTheme.canvas)
      .environment(\.colorScheme, appearance)
    let renderer = ImageRenderer(content: content)
    renderer.scale = 3
    let data = try #require(renderer.uiImage?.pngData())
    Attachment.record(data, named: appearance == .light ? "Links-light.png" : "Links-dark.png")
  }
}

@Test @MainActor
func multilineTableReservesHeightForWrappedKoreanText() {
  func height(_ note: String, size: DynamicTypeSize) -> CGFloat {
    let table = MarkdownContent(
      source: """
        | 항공편 | 확인한 가격 |
        | --- | --- |
        | 델타 DL197 | 편도 가격 미확인 |
        | 알래스카 AS119 | \(note) |
        | 다음 항공편 | 확인 중 |
        """
    ).dynamicTypeSize(size)
    let host = UIHostingController(rootView: table)
    return host.sizeThatFits(in: CGSize(width: 350, height: 2000)).height
  }
  for size in [DynamicTypeSize.large, .accessibility1] {
    let long = height("공식 사이트에 해당 날짜 편도 **$839부터** 표시. 항공편별 적용 여부는 추가 확인이 필요해.", size: size)
    #expect(long > height("가격 미확인", size: size) + 20)
  }
}
