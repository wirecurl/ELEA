import XCTest

/// Signs in to a real server and out again: `TEST_RUNNER_ELEA_TEST_SERVER`, `_USERNAME` and `_PASSWORD` name one that
/// may be written to.
@MainActor
final class SignInUITests: XCTestCase {
    private let app = XCUIApplication()

    override func setUp() async throws {
        continueAfterFailure = false
        app.launchArguments = ["-AppleLanguages", "(en)", "-AppleLocale", "en_US"]
    }

    func testSigningInAndOut() throws {
        let environment = ProcessInfo.processInfo.environment
        guard let server = environment["ELEA_TEST_SERVER"], let username = environment["ELEA_TEST_USERNAME"],
            let password = environment["ELEA_TEST_PASSWORD"]
        else { throw XCTSkip("no server to test with") }
        app.launch()

        let address = app.textFields["Server address"]
        XCTAssertTrue(address.waitForExistence(timeout: 10))
        address.tap()
        address.typeText("http://photos.example.com\n")
        XCTAssertTrue(text("Without https").waitForExistence(timeout: 5))
        address.typeText(String(repeating: XCUIKeyboardKey.delete.rawValue, count: 30) + server + "\n")

        let name = app.textFields["Username"]
        XCTAssertTrue(name.waitForExistence(timeout: 10))
        name.tap()
        name.typeText(username + "\n")
        app.secureTextFields["Password"].typeText("not the password\n")
        XCTAssertTrue(text("The username or password is wrong").waitForExistence(timeout: 10))
        app.secureTextFields["Password"].typeText(String(repeating: XCUIKeyboardKey.delete.rawValue, count: 30) + password + "\n")

        XCTAssertTrue(text("photos and videos").waitForExistence(timeout: 20))
        app.terminate()
        app.launch()
        XCTAssertTrue(text("photos and videos").waitForExistence(timeout: 10))

        for tab in ["Albums", "Search", "Library"] { app.buttons[tab].tap() }
        app.buttons.containing(NSPredicate(format: "label CONTAINS 'Account and settings'")).firstMatch.tap()
        let signOut = app.buttons["Sign out"]
        XCTAssertTrue(signOut.waitForExistence(timeout: 5))
        signOut.tap()
        app.alerts.buttons["Sign out"].tap()
        XCTAssertTrue(address.waitForExistence(timeout: 10))
    }

    private func text(_ part: String) -> XCUIElement {
        app.staticTexts.containing(NSPredicate(format: "label CONTAINS %@", part)).firstMatch
    }
}
