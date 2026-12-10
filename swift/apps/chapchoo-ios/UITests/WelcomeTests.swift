import XCTest

final class WelcomeTests: XCTestCase {
  @MainActor
  func testShowsWelcomeOnLaunch() {
    let app = XCUIApplication()
    app.launch()

    let welcome = app.staticTexts["welcome-title"]
    XCTAssertTrue(welcome.waitForExistence(timeout: 10))
    XCTAssertEqual(welcome.label, "Hello, world!")
    XCTAssertTrue(app.navigationBars["Chapchoo"].exists)

    let attachment = XCTAttachment(screenshot: app.screenshot())
    attachment.name = "Chapchoo welcome"
    attachment.lifetime = .keepAlways
    add(attachment)
  }
}
