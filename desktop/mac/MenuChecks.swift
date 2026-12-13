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
            [{"kind":"check","id":"translate","title":"翻訳","checked":true,"shortcut":"⌘⌘"},
             {"kind":"sep"},
             {"kind":"submenu","title":"言語","items":[{"kind":"action","id":"choose","title":"日本語","arg":"日本語"}]}]
            """
        controller.append(Data(nodes.utf8), to: menu)
        let item = menu.item(at: size)!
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
        print("PASS · input sources, badge, menu refresh, shortcuts and callbacks")
    }
}
