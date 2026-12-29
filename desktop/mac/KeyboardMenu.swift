import AppKit
import Carbon
import NaturalLanguage

// Drafts are checked locally. Only SaveWord adds a word to sync.
typealias Populate = @convention(c) (UnsafeMutableRawPointer) -> Void
typealias Action = @convention(c) (UnsafePointer<CChar>, UnsafePointer<CChar>?) -> Void
typealias DetectWord = @convention(c) (UInt64, UnsafePointer<CChar>) -> Void
typealias SaveWord = @convention(c) (UnsafePointer<CChar>, UnsafePointer<CChar>) -> Bool

private struct Node: Decodable {
    let kind: String
    let title: String?
    let id: String?
    let arg: String?
    let checked: Bool?
    let items: [Node]?
    let shortcut: String?
    let icon: String?
}

private struct Input {
    let source: TISInputSource

    static func matching(_ filter: [String: Any]) -> [Input] {
        guard
            let list = TISCreateInputSourceList(filter as CFDictionary, false)?.takeRetainedValue()
                as? [TISInputSource]
        else { return [] }
        return list.map(Input.init)
    }

    static var current: Input? {
        guard let source = TISCopyCurrentKeyboardInputSource()?.takeRetainedValue() else { return nil }
        return Input(source: source)
    }

    private func property<T>(_ key: CFString) -> T? {
        guard let raw = TISGetInputSourceProperty(source, key) else { return nil }
        return Unmanaged<AnyObject>.fromOpaque(raw).takeUnretainedValue() as? T
    }

    var id: String { property(kTISPropertyInputSourceID) ?? "" }
    var name: String {
        id.hasSuffix(".Japanese") ? "Japanese" : property(kTISPropertyLocalizedName) ?? id
    }

    // Use the first language and keep its script tag for definitions.
    var language: String? {
        let languages: [String]? = property(kTISPropertyInputSourceLanguages)
        guard let first = languages?.first, !first.isEmpty else { return nil }
        return first
    }

    var badge: String {
        switch id {
        case "com.apple.keylayout.US": return "US"
        case "com.apple.keylayout.Canadian-CSA": return "CA"
        case let key where key.hasSuffix(".ITABC"): return "拼"
        case let key where key.hasSuffix(".Japanese"): return "あ"
        case let key where key.hasSuffix(".2SetKorean"): return "한"
        default: return language?.split(separator: "-").first?.uppercased() ?? "⌨"
        }
    }

    static var enabled: [Input] {
        let order = ["US", "CA", "拼", "あ", "한"]
        func rank(_ source: Input) -> Int { order.firstIndex(of: source.badge) ?? order.count }
        return matching([
            kTISPropertyInputSourceCategory as String: kTISCategoryKeyboardInputSource as String,
            kTISPropertyInputSourceIsSelectCapable as String: true,
        ]).sorted { rank($0) < rank($1) }
    }

    func icon(outline: Bool) -> NSImage {
        let text = badge as NSString
        let font = NSFont.systemFont(ofSize: outline ? 11 : 11.5, weight: outline ? .medium : .semibold)
        let attrs: [NSAttributedString.Key: Any] = [.font: font, .foregroundColor: NSColor.black]
        let size = text.size(withAttributes: attrs)
        let box = NSSize(width: max(22, ceil(size.width) + 5), height: 16)
        let image = NSImage(size: box, flipped: false) { rect in
            NSGraphicsContext.saveGraphicsState()
            defer { NSGraphicsContext.restoreGraphicsState() }
            NSColor.black.set()
            let path = NSBezierPath(roundedRect: rect.insetBy(dx: 0.5, dy: 0.5), xRadius: 5, yRadius: 5)
            if outline {
                path.lineWidth = 1
                path.stroke()
            } else {
                path.fill()
                NSGraphicsContext.current?.compositingOperation = .destinationOut
            }
            let point = NSPoint(
                x: round((box.width - size.width) * 2) / 4, y: round((box.height - size.height) * 2) / 4)
            text.draw(at: point, withAttributes: attrs)
            return true
        }
        image.isTemplate = true
        return image
    }
}

// The system input menu's viewer controller may disappear. Use optional
// Objective-C dispatch and fall back to Keyboard Settings when unavailable.
@objc private protocol Viewer {
    @objc(isEnabled) optional func viewerEnabled() -> Bool
    @objc(toggle) optional func viewerToggle()
}

struct LearningLanguage: Decodable {
    let id: String
    let title: String
}

struct WordMatches: Decodable {
    let word: String
    let matches: [String]
    let unchecked: [String]

    // A dictionary match includes inflections. Use macOS to break ties between
    // matches, keeping learning order when a short word is inconclusive.
    func suggestion() -> String? {
        if matches.count == 1 { return matches.first }
        guard !matches.isEmpty || !unchecked.isEmpty else { return nil }
        let recognizer = NLLanguageRecognizer()
        if !matches.isEmpty {
            recognizer.languageConstraints = matches.map {
                $0 == "zh" ? .simplifiedChinese : NLLanguage(rawValue: $0 == "no" ? "nb" : $0)
            }
        }
        recognizer.processString(word)
        let scores = recognizer.languageHypotheses(withMaximum: 2)
        if let best = scores.max(by: { $0.value < $1.value }), best.value >= 0.65 {
            let code = best.key.rawValue
            let id = code.hasPrefix("zh-") ? "zh" : (code == "nb" ? "no" : code)
            if (matches.isEmpty ? unchecked : matches).contains(id) { return id }
        }
        return matches.first
    }
}

// Match the core's selection limit and never truncate at a C string terminator.
private func canPassWord(_ text: String) -> Bool {
    !text.isEmpty && text.utf8.count <= 512 && !text.utf8.contains(0)
}

// An accessory app has no Edit menu to route these shortcuts to the field editor.
private final class WordField: NSTextField {
    override func performKeyEquivalent(with event: NSEvent) -> Bool {
        guard event.modifierFlags.intersection(.deviceIndependentFlagsMask) == .command,
            let editor = currentEditor()
        else { return super.performKeyEquivalent(with: event) }
        switch event.charactersIgnoringModifiers {
        case "a": editor.selectAll(nil)
        case "x": editor.cut(nil)
        case "c": editor.copy(nil)
        case "v": editor.paste(nil)
        default: return super.performKeyEquivalent(with: event)
        }
        return true
    }
}

@MainActor
final class WordEntry: NSViewController, NSTextFieldDelegate {
    let field: NSTextField = WordField()
    let language = NSPopUpButton()
    let save = NSButton(title: "Save", target: nil, action: nil)
    private let heading = NSTextField(labelWithString: "Add to Learning")
    private let automatic = NSMenuItem(title: "Automatic", action: nil, keyEquivalent: "")
    private let detect: (UInt64, String) -> Void
    private static var nextRequest: UInt64 = 0
    private var pending: UInt64?
    private var saveWhenReady = false
    private let submit: (String, String) -> Bool
    private let close: () -> Void

    init(languages: [LearningLanguage], detect: @escaping (UInt64, String) -> Void,
         submit: @escaping (String, String) -> Bool,
         close: @escaping () -> Void) {
        self.detect = detect
        self.submit = submit
        self.close = close
        super.init(nibName: nil, bundle: nil)
        language.menu?.addItem(automatic)
        language.menu?.addItem(.separator())
        for item in languages {
            language.addItem(withTitle: item.title)
            language.lastItem?.representedObject = item.id
        }
        language.select(automatic)
    }

    required init?(coder: NSCoder) { fatalError() }

    override func loadView() {
        view = NSView(frame: NSRect(x: 0, y: 0, width: 304, height: 124))
        heading.frame = NSRect(x: 14, y: 91, width: 276, height: 19)
        heading.font = .systemFont(ofSize: 13, weight: .semibold)
        field.frame = NSRect(x: 14, y: 51, width: 276, height: 30)
        field.bezelStyle = .roundedBezel
        field.font = .systemFont(ofSize: 15)
        field.placeholderString = "Word"
        field.setAccessibilityLabel("Word")
        field.delegate = self
        field.target = self
        field.action = #selector(saveWord)
        language.frame = NSRect(x: 11, y: 10, width: 189, height: 30)
        language.setAccessibilityLabel("Language")
        language.target = self
        language.action = #selector(refresh)
        save.frame = NSRect(x: 208, y: 10, width: 85, height: 30)
        save.keyEquivalent = "\r"
        save.target = self
        save.action = #selector(saveWord)
        for control in [heading, field, language, save] { view.addSubview(control) }
        refresh()
    }

    override func viewDidAppear() {
        super.viewDidAppear()
        view.window?.makeFirstResponder(field)
    }

    func controlTextDidChange(_ obj: Notification) {
        if field.stringValue.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            language.select(automatic)
        }
        refresh()
    }

    @objc private func refresh() {
        pending = nil
        saveWhenReady = false
        heading.stringValue = "Add to Learning"
        automatic.title = "Automatic"
        automatic.representedObject = nil
        let text = field.stringValue
        save.isEnabled = canPassWord(text) && !text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
        guard save.isEnabled, language.selectedItem === automatic else { return }

        // Request IDs span popovers, so a late result can't replace an override
        // or finish a save in a different field.
        Self.nextRequest &+= 1
        let request = Self.nextRequest
        pending = request
        DispatchQueue.main.asyncAfter(deadline: .now() + .milliseconds(110)) { [weak self] in
            guard let self, pending == request else { return }
            detect(request, text)
        }
    }

    func detected(_ request: UInt64, _ id: String?) {
        guard pending == request, language.selectedItem === automatic else { return }
        pending = nil
        guard let id, let item = language.itemArray.first(where: { $0.representedObject as? String == id }) else {
            automatic.title = "Choose language"
            save.isEnabled = false
            return
        }
        automatic.title = item.title + " · Auto"
        automatic.representedObject = id
        if saveWhenReady { saveWord() }
    }

    @objc private func saveWord() {
        guard save.isEnabled else { return }
        if pending != nil {
            saveWhenReady = true
            return
        }
        guard let lang = language.selectedItem?.representedObject as? String else { return }
        let word = field.stringValue
        guard canPassWord(word), submit(lang, word) else {
            heading.stringValue = "Check the word and language"
            view.window?.makeFirstResponder(field)
            return
        }
        close()
    }

    override func cancelOperation(_ sender: Any?) {
        pending = nil
        close()
    }
}

@MainActor
final class KeyboardMenu: NSObject, NSMenuDelegate, NSPopoverDelegate {
    private let populate: Populate
    private let action: Action
    private var status: NSStatusItem?
    private let wordPopover = NSPopover()
    private var savedNote = 0
    private var definitionLanguage: String?
    private static let viewer: AnyObject? = {
        let path = "/System/Library/PrivateFrameworks/TextInputMenuUI.framework/TextInputMenuUI"
        guard dlopen(path, RTLD_LAZY | RTLD_LOCAL) != nil,
            let cls = NSClassFromString("KeyboardViewerController"),
            class_getClassMethod(cls, NSSelectorFromString("isEnabled")) != nil,
            class_getClassMethod(cls, NSSelectorFromString("toggle")) != nil
        else { return nil }
        return cls as AnyObject
    }()

    init(populate: @escaping Populate, action: @escaping Action) {
        self.populate = populate
        self.action = action
    }

    func start(visible: Bool) {
        let item = NSStatusBar.system.statusItem(withLength: NSStatusItem.variableLength)
        NSApp.servicesProvider = self
        item.autosaveName = "Keyboard"
        let menu = NSMenu(title: "Keys Translate")
        menu.delegate = self
        item.menu = menu
        status = item
        item.isVisible = visible
        for name in [
            kTISNotifySelectedKeyboardInputSourceChanged, kTISNotifyEnabledKeyboardInputSourcesChanged,
        ] {
            guard let name else { continue }
            DistributedNotificationCenter.default().addObserver(
                self, selector: #selector(inputChanged(_:)), name: Notification.Name(name as String),
                object: nil)
        }
        updateBadge()
    }

    // A Service receives a private pasteboard. Never read the general one
    // unless the user specifically chooses the menu bar fallback.
    @objc func learnWord(
        _ pasteboard: NSPasteboard, userData: String?,
        error: AutoreleasingUnsafeMutablePointer<NSString?>
    ) {
        guard let word = pasteboard.string(forType: .string), canPassWord(word) else {
            error.pointee = "Select a word or short phrase"
            return
        }
        action("selected_word", word)
    }

    @objc private func addWord() { action("add_word", nil) }

    func showWordEntry(_ languages: [LearningLanguage], detect: @escaping DetectWord, save: @escaping SaveWord) {
        guard let button = status?.button else { return }
        guard !languages.isEmpty else {
            showWords(nil, "No learning languages")
            return
        }
        wordPopover.delegate = self
        wordPopover.behavior = .transient
        wordPopover.animates = false
        wordPopover.contentViewController = WordEntry(
            languages: languages, detect: { detect($0, $1) }, submit: { save($0, $1) },
            close: { [weak self] in self?.wordPopover.close() })
        NSApp.activate()
        wordPopover.show(relativeTo: button.bounds, of: button, preferredEdge: .minY)
    }

    func detected(_ request: UInt64, _ id: String?) {
        (wordPopover.contentViewController as? WordEntry)?.detected(request, id)
    }

    func popoverDidClose(_ notification: Notification) {
        wordPopover.contentViewController = nil
    }

    @objc private func learnCopiedWord() {
        var error: NSString?
        learnWord(.general, userData: nil, error: &error)
        if let error { showWords(nil, error as String) }
    }

    func showWords(_ data: Data?, _ message: String = "") {
        let menu = NSMenu()
        if let data {
            append(data, to: menu)
        } else {
            menu.addItem(withTitle: message, action: nil, keyEquivalent: "")
        }
        menu.popUp(positioning: nil, at: NSEvent.mouseLocation, in: nil)
    }

    func learnWord(_ choice: String) { action("learn_word", choice) }

    // The word beside the badge for a moment: saving without a question
    // would otherwise show nothing.
    func wordSaved(_ note: String) {
        guard let button = status?.button else { return }
        savedNote += 1
        let shown = savedNote
        button.imagePosition = .imageLeading
        button.title = " " + note
        DispatchQueue.main.asyncAfter(deadline: .now() + 2) { [weak self] in
            guard self?.savedNote == shown else { return }
            button.title = ""
            button.imagePosition = .imageOnly
        }
    }

    func setMenuBarVisible(_ visible: Bool) {
        status?.isVisible = visible
    }

    @objc private func inputChanged(_ note: Notification) { updateBadge() }

    private func updateBadge() {
        guard let source = Input.current else { return }
        if let button = status?.button {
            button.image = source.icon(outline: true)
            let label = "Keys Translate · " + source.name
            button.toolTip = label
            button.setAccessibilityLabel(label)
        }
        let language = source.language ?? "en"
        if language != definitionLanguage {
            definitionLanguage = language
            action("input_language", language)
        }
    }

    @objc private func selectSource(_ sender: NSMenuItem) {
        guard let input = sender.representedObject as? Input else { return }
        if TISSelectInputSource(input.source) != noErr { NSSound.beep() }
        updateBadge()
    }

    @objc private func emoji() {
        let matches = Input.matching([
            kTISPropertyInputSourceID as String: "com.apple.CharacterPaletteIM"
        ])
        guard let input = matches.first, TISSelectInputSource(input.source) == noErr else {
            NSApp.orderFrontCharacterPalette(nil)
            return
        }
    }

    @objc private func keyboardSettings() {
        if let url = URL(string: "x-apple.systempreferences:com.apple.Keyboard-Settings.extension") {
            NSWorkspace.shared.open(url)
        }
    }

    @objc private func keyboardViewer() {
        guard let viewer = Self.viewer else {
            keyboardSettings()
            return
        }
        viewer.viewerToggle?()
    }

    @objc private func run(_ sender: NSMenuItem) {
        guard let node = sender.representedObject as? Node, let id = node.id else { return }
        if let arg = node.arg {
            action(id, arg)
        } else {
            action(id, nil)
        }
    }

    private func add(_ title: String, to menu: NSMenu, action: Selector?) -> NSMenuItem {
        let item = menu.addItem(withTitle: title, action: action, keyEquivalent: "")
        item.target = self
        return item
    }

    private func symbol(_ name: String) -> NSImage? {
        NSImage(systemSymbolName: name, accessibilityDescription: nil)
    }

    func append(_ data: Data, to menu: NSMenu) {
        do {
            append(try JSONDecoder().decode([Node].self, from: data), to: menu)
        } catch {
            NSLog("Keys Translate could not read the menu")
        }
    }

    private func append(_ nodes: [Node], to menu: NSMenu) {
        for node in nodes {
            if node.kind == "sep" {
                menu.addItem(.separator())
                continue
            }
            guard let title = node.title else { continue }
            let selector =
                node.id == "keyboard_settings" ? #selector(keyboardSettings) : #selector(run(_:))
            let item = add(title, to: menu, action: node.id == nil ? nil : selector)
            item.representedObject = node
            if node.checked == true { item.state = .on }
            if let icon = node.icon { item.image = symbol(icon) }
            if let children = node.items {
                let submenu = NSMenu(title: title)
                append(children, to: submenu)
                item.submenu = submenu
            }
            if let shortcut = node.shortcut {
                // Visual hints only. Rust handles modifier-only shortcuts.
                let paragraph = NSMutableParagraphStyle()
                paragraph.tabStops = [NSTextTab(textAlignment: .right, location: 199)]
                item.attributedTitle = NSAttributedString(
                    string: title + "\t" + shortcut,
                    attributes: [.paragraphStyle: paragraph, .font: NSFont.menuFont(ofSize: 0)])
            }
        }
    }

    func menuNeedsUpdate(_ menu: NSMenu) {
        menu.removeAllItems()
        updateBadge()
        let selected = Input.current?.id
        for input in Input.enabled {
            let item = add(input.name, to: menu, action: #selector(selectSource(_:)))
            item.representedObject = input
            item.image = input.icon(outline: false)
            if input.id == selected { item.state = .on }
        }
        menu.addItem(.separator())
        add("Show Emoji & Symbols", to: menu, action: #selector(emoji)).image =
            symbol("keyboard.badge.ellipsis")
        let enabled = Self.viewer?.viewerEnabled?() ?? false
        add(
            enabled ? "Hide Keyboard Viewer" : "Show Keyboard Viewer", to: menu,
            action: #selector(keyboardViewer)
        ).image = symbol("keyboard")
        menu.addItem(.separator())
        add("Add Word to Learning…", to: menu, action: #selector(addWord)).image = symbol("text.badge.plus")
        add("Add Copied Word to Learning", to: menu, action: #selector(learnCopiedWord)).image =
            symbol("doc.on.clipboard")
        menu.addItem(.separator())
        populate(Unmanaged.passUnretained(menu).toOpaque())
        #if compiler(>=6.4)
            if #available(macOS 27, *) {
                for item in menu.items where item.image != nil { item.preferredImageVisibility = .visible }
            }
        #endif
    }
}

@MainActor private var owner: KeyboardMenu?

@MainActor @_cdecl("keys_start_menu")
func startMenu(_ populate: @escaping Populate, _ action: @escaping Action, _ visible: UInt8) {
    let controller = KeyboardMenu(populate: populate, action: action)
    owner = controller
    controller.start(visible: visible != 0)
}

@MainActor @_cdecl("keys_set_menu_bar_visible")
func setMenuBarVisible(_ visible: UInt8) {
    owner?.setMenuBarVisible(visible != 0)
}

@MainActor @_cdecl("keys_append_menu")
func appendMenu(_ menu: UnsafeMutableRawPointer, _ bytes: UnsafePointer<UInt8>, _ length: Int) {
    let target = Unmanaged<NSMenu>.fromOpaque(menu).takeUnretainedValue()
    owner?.append(Data(bytes: bytes, count: length), to: target)
}

@MainActor @_cdecl("keys_show_word_entry")
func showWordEntry(_ bytes: UnsafePointer<UInt8>, _ length: Int, _ detect: @escaping DetectWord, _ save: @escaping SaveWord) {
    let data = Data(bytes: bytes, count: length)
    guard let languages = try? JSONDecoder().decode([LearningLanguage].self, from: data) else { return }
    owner?.showWordEntry(languages, detect: detect, save: save)
}

// This runs on the dictionary worker. Update AppKit only on the main queue.
@_cdecl("keys_word_matches")
func wordMatches(_ request: UInt64, _ bytes: UnsafePointer<UInt8>, _ length: Int) {
    let result = autoreleasepool {
        let data = Data(bytes: bytes, count: length)
        return try? JSONDecoder().decode(WordMatches.self, from: data).suggestion()
    }
    DispatchQueue.main.async { owner?.detected(request, result) }
}

// Called on the dictionary worker for a word with one possible language.
@_cdecl("keys_learn_word")
func learnWord(_ bytes: UnsafePointer<UInt8>, _ length: Int) {
    let choice = String(decoding: UnsafeBufferPointer(start: bytes, count: length), as: UTF8.self)
    DispatchQueue.main.async { owner?.learnWord(choice) }
}

@MainActor @_cdecl("keys_word_saved")
func wordSaved(_ bytes: UnsafePointer<UInt8>, _ length: Int) {
    owner?.wordSaved(String(decoding: UnsafeBufferPointer(start: bytes, count: length), as: UTF8.self))
}

// Dictionary lookups happen on a worker. Copy the bytes before it returns.
@_cdecl("keys_show_words")
func showWords(_ bytes: UnsafePointer<UInt8>, _ length: Int) {
    let data = Data(bytes: bytes, count: length)
    DispatchQueue.main.async { owner?.showWords(data) }
}
