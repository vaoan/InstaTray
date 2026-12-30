// InstaTrayBar: the menu-bar item, drawn natively so it is as narrow as Apple's own: the icon plus macOS's own item
// spacing, no margin of ours. The back (back/app, Rust) starts it and drives it through stdin, one tab-separated
// command per line:
//   icon <base64 png> [template]   44×44 px (instatray_icon::TRAY_PX), shown at 22×22 pt (2x); template = macOS
//                         tints it to suit the bar
//   tip <text>            tooltip
//   menu <n>              followed by n lines, each "item <tag> <enabled 0|1> <checked -1|0|1> <label>" or "sep";
//                         checked: 1 = a check mark, 0 = a switch that is off, -1 = no switch (0 and -1 look the same:
//                         no mark)
//   open                  opens the menu as a click would, or closes it if it is open (for tests)
//   read                  answers "clipboard <base64 text> <base64 html>" (the pasteboard's plain text and the HTML of
//                         a rich copy, each "" when absent)
//   copy <base64 text>    puts the text on the pasteboard
//   notify <tag> <base64 title> <base64 text>   a notification (UserNotifications: needs this program to be its
//                         bundle's main one, Contents/Helpers/InstaTrayBar.app; macOS asks the user once)
// It writes "click <tag>" to stdout when a menu item is chosen, and "clip" when the pasteboard changes (and once at
// start): checking the change count is nearly free, so the app reads the clipboard only when there is something new.
// A notification clicked writes "notified <tag>"; one it could not show, "unnotified <tag> <why>" (the app then
// shows it another way).
// It exits when stdin closes (the app quit or died).
import AppKit
import UserNotifications

/// One line to the app, at once (stdout is a pipe: without the flush it would wait in the buffer).
func say(_ line: String) {
    print(line)
    fflush(stdout)
}

final class Bar: NSObject, NSMenuDelegate {
    /// The icon's size in points: the back's PNGs are instatray_icon::TRAY_PX (44) pixels, drawn at 2x.
    static let size: CGFloat = 22
    /// Variable length: macOS sizes the item to the image and centres it (a fixed length left it off-centre).
    let item = NSStatusBar.system.statusItem(withLength: NSStatusItem.variableLength)
    let menu = NSMenu()
    private var expected = 0
    private var incoming: [[String]] = []
    private var isOpen = false

    override init() {
        super.init()
        menu.autoenablesItems = false
        menu.delegate = self
        item.menu = menu
        item.button?.imagePosition = .imageOnly
    }

    func handle(_ line: String) {
        let parts = line.components(separatedBy: "\t")
        switch parts[0] {
        case "icon":
            guard parts.count > 1, let data = Data(base64Encoded: parts[1]), let image = NSImage(data: data) else {
                return
            }
            image.size = NSSize(width: Bar.size, height: Bar.size)
            image.isTemplate = parts.count > 2 && parts[2] == "template"
            item.button?.image = image
        case "open": // as if clicked, or closes it if open (lets tests capture the highlight and the open menu)
            if isOpen { menu.cancelTracking() } else { item.button?.performClick(nil) }
        case "read":
            let pb = NSPasteboard.general
            let text = pb.string(forType: .string) ?? ""
            let html = pb.string(forType: .html) ?? ""
            say("clipboard\t\(Data(text.utf8).base64EncodedString())\t\(Data(html.utf8).base64EncodedString())")
        case "copy":
            guard parts.count > 1, let data = Data(base64Encoded: parts[1]),
                  let text = String(data: data, encoding: .utf8) else { return }
            NSPasteboard.general.clearContents()
            NSPasteboard.general.setString(text, forType: .string)
        case "notify":
            guard parts.count > 3 else { return }
            let field = { (b: String) in String(data: Data(base64Encoded: b) ?? Data(), encoding: .utf8) ?? "" }
            notes.post(tag: parts[1], title: field(parts[2]), text: field(parts[3]))
        case "tip":
            item.button?.toolTip = parts.count > 1 ? parts[1] : nil
        case "menu":
            expected = parts.count > 1 ? Int(parts[1]) ?? 0 : 0
            incoming = []
            if expected == 0 { apply() }
        case "item", "sep":
            guard expected > 0 else { return }
            incoming.append(parts)
            if incoming.count == expected { apply() }
        default:
            break
        }
    }

    /// Same shape as the open menu: update in place (safe while it is showing); otherwise rebuild.
    private func apply() {
        let sameShape = menu.items.count == incoming.count
            && zip(menu.items, incoming).allSatisfy { $0.isSeparatorItem == ($1[0] == "sep") }
        if !sameShape {
            menu.removeAllItems()
            for p in incoming {
                menu.addItem(p[0] == "sep"
                    ? .separator() : NSMenuItem(title: "", action: #selector(pick(_:)), keyEquivalent: ""))
            }
        }
        for (mi, p) in zip(menu.items, incoming) where p[0] == "item" && p.count >= 5 {
            mi.target = self
            mi.tag = Int(p[1]) ?? -1
            mi.isEnabled = p[2] == "1"
            mi.state = p[3] == "1" ? .on : .off // "0" and "-1" (no switch) both show no mark
            mi.title = p[4]
        }
        expected = 0
    }

    func menuWillOpen(_ menu: NSMenu) { isOpen = true }
    func menuDidClose(_ menu: NSMenu) { isOpen = false }

    @objc func pick(_ sender: NSMenuItem) {
        say("click\t\(sender.tag)")
    }
}

/// The app's notifications: shown even while it is "in front", their clicks told to the app.
final class Notes: NSObject, UNUserNotificationCenterDelegate {
    /// Nil outside an app bundle (a cargo run): UserNotifications would stop the program.
    let center: UNUserNotificationCenter? = Bundle.main.bundleIdentifier == nil ? nil : .current()

    override init() {
        super.init()
        center?.delegate = self
        // asked at start, while this long-lived program waits for the answer (asked only when a download had ended,
        // the question could outlive nothing and an unanswered one counted as "no"); macOS asks only once
        center?.requestAuthorization(options: [.alert, .sound]) { _, _ in }
    }

    func post(tag: String, title: String, text: String) {
        guard let center else {
            say("unnotified\t\(tag)\tnot in an app bundle")
            return
        }
        center.requestAuthorization(options: [.alert, .sound]) { granted, error in
            guard granted else {
                say("unnotified\t\(tag)\tnot allowed: \(error.map { "\($0)" } ?? "the user said no")")
                return
            }
            let content = UNMutableNotificationContent()
            content.title = title
            content.body = text
            content.sound = .default
            content.userInfo = ["tag": tag]
            center.add(UNNotificationRequest(identifier: "instatray-\(tag)", content: content, trigger: nil)) { error in
                if let error { say("unnotified\t\(tag)\t\(error)") }
            }
        }
    }

    func userNotificationCenter(_ center: UNUserNotificationCenter, willPresent notification: UNNotification,
                                withCompletionHandler done: @escaping (UNNotificationPresentationOptions) -> Void) {
        done([.banner, .sound])
    }

    func userNotificationCenter(_ center: UNUserNotificationCenter, didReceive response: UNNotificationResponse,
                                withCompletionHandler done: @escaping () -> Void) {
        if response.actionIdentifier == UNNotificationDefaultActionIdentifier,
           let tag = response.notification.request.content.userInfo["tag"] as? String {
            say("notified\t\(tag)")
        }
        done()
    }
}

let notes = Notes()

let app = NSApplication.shared
app.setActivationPolicy(.accessory)
let bar = Bar()

var clipCount = NSPasteboard.general.changeCount
say("clip")
let clipTimer = Timer(timeInterval: 1.0, repeats: true) { _ in
    let n = NSPasteboard.general.changeCount
    if n != clipCount {
        clipCount = n
        say("clip")
    }
}
clipTimer.tolerance = 0.3 // lets macOS group the wakeup with others
RunLoop.main.add(clipTimer, forMode: .common)
/// Runs `work` on the main thread. Not DispatchQueue.main: it waits while the menu is open; these modes also run
/// during menu tracking.
func onMain(_ work: @escaping () -> Void) {
    RunLoop.main.perform(inModes: [.common, .eventTracking], block: work)
    CFRunLoopWakeUp(CFRunLoopGetMain())
}

Thread {
    while let line = readLine() {
        onMain { bar.handle(line) }
    }
    onMain { exit(0) } // stdin closed: the app quit or died (also with the menu open)
}.start()
app.run()
