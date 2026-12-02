// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

// The tethered iPhone's UI runner (#1400), a persistent server as Appium's
// WebDriverAgent is: one long test listens on the phone's TCP port
// VOLYA_PORT (tools/iphone passes TEST_RUNNER_VOLYA_PORT; the Mac reaches it
// through usbmuxd) and plays each line it receives as one command, answering
// one line, `ok [RESULT]` or `error MESSAGE`. Coordinates are fractions of the
// foreground app's frame (0 0 top left, 1 1 bottom right):
//   home [NAME]                the Home Screen, and its icon NAME tapped
//   app BUNDLE_ID              that app activated; answers its state and frame
//   button LABEL               the button labelled LABEL tapped
//   tap X Y
//   press X Y SECONDS          a touch held SECONDS
//   drag X1 Y1 X2 Y2 V HOLD    pressed at X1 Y1, moved to X2 Y2 at V points a
//                              second, held there HOLD seconds, lifted
//   rotate left|right|portrait the device turned (simulated by the runner; the
//                              phone's settings are untouched)
//   kill BUNDLE_ID             that app terminated
//   type TEXT                  TEXT typed into the focused field, then Return
//   typeslow SECONDS TEXT      the same, a character every SECONDS
//   wait SECONDS
//   shot                       a PNG screenshot, base64
//   tree                       the app's accessibility tree, base64
//   quit                       the server stops

import Network
import XCTest

final class Steps: XCTestCase {
    private let springboard = XCUIApplication(bundleIdentifier: "com.apple.springboard")
    private lazy var app = springboard

    /// The last failure a command met, answered as its error instead of
    /// ending the test (and the server).
    private var issue: String?

    override func record(_ issue: XCTIssue) {
        self.issue = issue.compactDescription
    }

    func testServe() throws {
        continueAfterFailure = true
        let port = UInt16(ProcessInfo.processInfo.environment["VOLYA_PORT"] ?? "") ?? 8100
        let inbox = Inbox()
        let listener = try NWListener(using: .tcp, on: NWEndpoint.Port(rawValue: port)!)
        listener.newConnectionHandler = { connection in
            connection.start(queue: .global())
            Self.receive(connection, inbox: inbox, pending: Data())
        }
        listener.start(queue: .global())
        print("volya-serve listening on \(port)")
        while true {
            guard let (line, connection) = inbox.take() else {
                RunLoop.current.run(until: Date(timeIntervalSinceNow: 0.02))
                continue
            }
            issue = nil
            var reply = perform(line)
            if let issue { reply = "error \(issue)" }
            connection.send(content: Data((reply + "\n").utf8), completion: .contentProcessed { _ in })
            if line == "quit" { break }
        }
        listener.cancel()
    }

    /// Reads `connection`'s lines into `inbox`.
    private static func receive(_ connection: NWConnection, inbox: Inbox, pending: Data) {
        connection.receive(minimumIncompleteLength: 1, maximumLength: 65536) { data, _, done, error in
            var pending = pending + (data ?? Data())
            while let end = pending.firstIndex(of: 10) {
                let line = String(decoding: pending[pending.startIndex..<end], as: UTF8.self)
                pending = Data(pending[(end + 1)...])
                inbox.put(line.trimmingCharacters(in: .whitespacesAndNewlines), connection)
            }
            if done || error != nil {
                connection.cancel()
            } else {
                receive(connection, inbox: inbox, pending: pending)
            }
        }
    }

    /// Plays one command line; its answer.
    private func perform(_ line: String) -> String {
        let words = line.split(separator: " ").map(String.init)
        guard let verb = words.first else { return "error empty command" }
        let args = Array(words.dropFirst())
        let number = { (i: Int) -> Double in i < args.count ? Double(args[i]) ?? 0 : 0 }
        let rest = { (from: Int) -> String in args.dropFirst(from).joined(separator: " ") }
        switch verb {
        case "home":
            XCUIDevice.shared.press(.home)
            if args.isEmpty { return "ok" }
            let icon = springboard.icons[rest(0)]
            guard hittable(icon) else { return "error no Home Screen icon \(rest(0))" }
            icon.tap()
        case "app":
            guard let id = args.first else { return "error app: expected a bundle identifier" }
            app = XCUIApplication(bundleIdentifier: id)
            app.activate()
            return "ok state \(app.state.rawValue) frame \(app.frame)"
        case "button":
            let button = app.buttons[rest(0)]
            guard hittable(button) else { return "error no button \(rest(0))" }
            button.tap()
        case "tap":
            point(number(0), number(1)).tap()
        case "press":
            point(number(0), number(1)).press(forDuration: number(2))
        case "drag":
            point(number(0), number(1)).press(
                forDuration: 0.05,
                thenDragTo: point(number(2), number(3)),
                withVelocity: XCUIGestureVelocity(CGFloat(number(4))),
                thenHoldForDuration: number(5))
        case "rotate":
            XCUIDevice.shared.orientation =
                args.first == "left" ? .landscapeLeft : args.first == "right" ? .landscapeRight : .portrait
        case "kill":
            guard let id = args.first else { return "error kill: expected a bundle identifier" }
            XCUIApplication(bundleIdentifier: id).terminate()
        case "type":
            app.typeText(rest(0) + "\n")
        case "typeslow":
            for character in rest(1) {
                app.typeText(String(character))
                Thread.sleep(forTimeInterval: number(0))
            }
            app.typeText("\n")
        case "wait":
            Thread.sleep(forTimeInterval: number(0))
        case "shot":
            return "ok " + XCUIScreen.main.screenshot().pngRepresentation.base64EncodedString()
        case "tree":
            return "ok " + Data(app.debugDescription.utf8).base64EncodedString()
        case "quit":
            break
        default:
            return "error unknown command \(verb)"
        }
        return "ok"
    }

    /// Whether `element` becomes hittable within 10 s.
    private func hittable(_ element: XCUIElement) -> Bool {
        let deadline = Date(timeIntervalSinceNow: 10)
        while Date() < deadline {
            if element.exists && element.isHittable { return true }
            RunLoop.current.run(until: Date(timeIntervalSinceNow: 0.25))
        }
        return false
    }

    /// The point at fractions X, Y of the app's frame.
    private func point(_ x: Double, _ y: Double) -> XCUICoordinate {
        app.coordinate(withNormalizedOffset: CGVector(dx: x, dy: y))
    }
}

/// Command lines waiting for the test's thread, with their connections.
private final class Inbox: @unchecked Sendable {
    private let lock = NSLock()
    private var lines: [(String, NWConnection)] = []

    func put(_ line: String, _ connection: NWConnection) {
        lock.lock()
        lines.append((line, connection))
        lock.unlock()
    }

    func take() -> (String, NWConnection)? {
        lock.lock()
        defer { lock.unlock() }
        return lines.isEmpty ? nil : lines.removeFirst()
    }
}
