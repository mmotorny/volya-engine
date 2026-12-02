// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

// The UI runner's target application, as Xcode's UI-testing template has one:
// an empty app. The steps drive other apps (the Home Screen's).

import SwiftUI

@main
struct Host: App {
    var body: some Scene {
        WindowGroup { Text("Volya Engine UI runner") }
    }
}
