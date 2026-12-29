import AppKit

// Build a real NSMenu offscreen without installing a status item, changing
// keyboards or starting the translation worker.
@main
struct MenuChecks {
    private static var actions = [(String, String?)]()
    private static var populated = 0

    @MainActor static func main() {
        _ = NSApplication.shared
        let controller = KeyboardMenu(
            populate: { _ in MenuChecks.populated += 1 },
            action: { id, argument in
                MenuChecks.actions.append((String(cString: id), argument.map { String(cString: $0) }))
            })
        let menu = NSMenu()
        controller.menuNeedsUpdate(menu)
        let inputs = menu.items.prefix { !$0.isSeparatorItem }
        precondition(!inputs.isEmpty && inputs.contains { $0.state == .on })
        precondition(inputs.allSatisfy { $0.image?.isTemplate == true && !$0.title.isEmpty })
        precondition(menu.items.contains { $0.title.hasSuffix("Keyboard Viewer") })
        let size = menu.items.count
        controller.menuNeedsUpdate(menu)
        precondition(populated == 2 && size == menu.items.count)
        precondition(actions.count == 1 && actions[0].0 == "input_language" && actions[0].1 != nil)
        let nodes = """
            [{"kind":"check","id":"translate","title":"翻訳","checked":true,"shortcut":"⌘⌘","icon":"translate"},
             {"kind":"sep"},
             {"kind":"submenu","title":"言語","items":[{"kind":"action","id":"choose","title":"日本語","arg":"日本語"}]}]
            """
        controller.append(Data(nodes.utf8), to: menu)
        let item = menu.item(at: size)!
        precondition(item.image != nil && menu.item(at: size + 2)!.image == nil)
        precondition(item.state == .on && item.attributedTitle?.string == "翻訳\t⌘⌘")
        precondition(menu.item(at: size + 1)!.isSeparatorItem)
        menu.performActionForItem(at: size)
        let sub = menu.item(at: size + 2)!.submenu!
        sub.performActionForItem(at: 0)
        precondition(actions.count == 3 && actions[1].0 == "translate" && actions[1].1 == nil)
        precondition(actions[2].0 == "choose" && actions[2].1 == "日本語")
        precondition(menu.items.contains { $0.title == "Add Copied Word to Learning" })
        let selection = NSPasteboard.withUniqueName()
        defer { selection.releaseGlobally() }
        var error: NSString?
        controller.learnWord(selection, userData: nil, error: &error)
        precondition(error != nil && actions.count == 3)
        error = nil
        selection.setString("épingle", forType: .string)
        controller.learnWord(selection, userData: nil, error: &error)
        precondition(error == nil && actions.count == 4)
        precondition(actions.last?.0 == "selected_word" && actions.last?.1 == "épingle")
        precondition(selection.string(forType: .string) == "épingle")
        precondition(controller.responds(to: NSSelectorFromString("learnWord:userData:error:")))
        let add = menu.indexOfItem(withTitle: "Add Word to Learning…")
        precondition(add >= 0)
        menu.performActionForItem(at: add)
        precondition(actions.count == 5 && actions.last?.0 == "add_word" && actions.last?.1 == nil)
        precondition(menu.items.prefix(size).allSatisfy { $0.isSeparatorItem || $0.image != nil })
        controller.learnWord("fr\nenvergure")
        precondition(actions.count == 6 && actions[5].0 == "learn_word" && actions[5].1 == "fr\nenvergure")
        // AppKit filters Services before it hands the selection to Keys.
        let plist = URL(fileURLWithPath: #filePath).deletingLastPathComponent()
            .deletingLastPathComponent().appendingPathComponent("Info.plist")
        let info = try! PropertyListSerialization.propertyList(from: Data(contentsOf: plist), format: nil) as! [String: Any]
        let services = info["NSServices"] as! [[String: Any]]
        let service = services.first { $0["NSMessage"] as? String == "learnWord" }
        let context = service?["NSRequiredContext"] as? [String: Any]
        precondition(context?["NSWordLimit"] as? Int == 6)
        let phrase = "régimes de retraite"
        selection.clearContents()
        selection.setString(phrase, forType: .string)
        controller.learnWord(selection, userData: nil, error: &error)
        precondition(error == nil && actions.count == 7)
        precondition(actions.last?.0 == "selected_word" && actions.last?.1 == phrase)
        precondition(selection.string(forType: .string) == phrase)
        checkWordEntry()
        print("PASS · input sources, badge, menu refresh, shortcuts, word entry and callbacks")
    }

    @MainActor private static func checkWordEntry() {
        precondition(WordMatches(word: "étouffé", matches: ["fr"], unchecked: []).suggestion() == "fr")
        precondition(WordMatches(word: "gracias", matches: ["fr", "es"], unchecked: []).suggestion() == "es")
        precondition(WordMatches(word: "ありがとう", matches: [], unchecked: ["ja", "es"]).suggestion() == "ja")
        precondition(WordMatches(word: "ありがとう", matches: [], unchecked: ["de", "fr"]).suggestion() == nil)
        precondition(WordMatches(word: "danke", matches: [], unchecked: []).suggestion() == nil)
        var lookups = [(UInt64, String)]()
        var attempts = [(String, String)]()
        var closed = 0
        let entry = WordEntry(
            languages: [.init(id: "de", title: "🇩🇪 German"), .init(id: "fr", title: "🇫🇷 French")],
            detect: { lookups.append(($0, $1)) },
            submit: { lang, word in
                attempts.append((lang, word))
                return word == "étouffé"
            },
            close: { closed += 1 })
        _ = entry.view
        func type(_ text: String) {
            entry.field.stringValue = text
            entry.controlTextDidChange(Notification(name: NSControl.textDidChangeNotification, object: entry.field))
        }
        func nextLookup() -> UInt64 {
            let count = lookups.count
            let deadline = Date().addingTimeInterval(1)
            while count == lookups.count && Date() < deadline {
                RunLoop.main.run(until: Date().addingTimeInterval(0.02))
            }
            precondition(lookups.count == count + 1)
            return lookups[count].0
        }
        func choose(_ title: String) {
            entry.language.selectItem(withTitle: title)
            entry.language.sendAction(entry.language.action, to: entry.language.target)
        }
        precondition(entry.field.stringValue.isEmpty && !entry.save.isEnabled && entry.language.title == "Automatic")
        type("  ")
        precondition(!entry.save.isEnabled)
        for invalid in ["mot\0clé", String(repeating: "é", count: 257)] {
            type(invalid)
            entry.save.performClick(nil)
        }
        precondition(attempts.isEmpty && closed == 0)
        type("Hä")
        type("Häuser")
        let first = nextLookup()
        precondition(lookups.count == 1 && lookups[0].1 == "Häuser")
        entry.detected(first, "de")
        precondition(entry.language.title == "🇩🇪 German · Auto")
        type("bonjour")
        let late = nextLookup()
        entry.field.sendAction(entry.field.action, to: entry.field.target)
        choose("🇩🇪 German")
        entry.detected(late, "fr")
        type("zwei Wörter")
        precondition(entry.language.title == "🇩🇪 German" && attempts.isEmpty)
        entry.save.performClick(nil)
        precondition(attempts.count == 1 && attempts[0] == ("de", "zwei Wörter"))
        precondition(closed == 0 && entry.field.stringValue == "zwei Wörter")
        choose("Automatic")
        entry.detected(nextLookup(), nil)
        precondition(!entry.save.isEnabled && entry.language.title == "Choose language")
        choose("🇩🇪 German")
        type("")
        precondition(entry.language.title == "Automatic" && !entry.save.isEnabled)
        type("danke")
        let stale = nextLookup()
        type("étouffé")
        precondition(entry.save.isEnabled && entry.save.keyEquivalent == "\r")
        entry.field.sendAction(entry.field.action, to: entry.field.target)
        entry.detected(stale, "de")
        precondition(attempts.count == 1)
        entry.detected(nextLookup(), "fr")
        precondition(attempts.count == 2 && attempts[1] == ("fr", "étouffé") && closed == 1)
        type("bonjour")
        let cancelled = nextLookup()
        entry.field.sendAction(entry.field.action, to: entry.field.target)
        entry.cancelOperation(nil)
        entry.detected(cancelled, "fr")
        precondition(closed == 2 && attempts.count == 2)
    }
}
