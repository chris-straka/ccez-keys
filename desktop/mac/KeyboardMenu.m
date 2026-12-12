// Native keyboard menu. AppKit and Text Input Sources run on the main thread.
// The Rust callbacks own translation state and never pass draft text here.
#import <Cocoa/Cocoa.h>
#import <Carbon/Carbon.h>
#import <dlfcn.h>

static NSString *property(TISInputSourceRef source, CFStringRef key) {
    return source ? (__bridge NSString *)TISGetInputSourceProperty(source, key) : nil;
}

static NSArray *sources(void) {
    NSDictionary *filter = @{
        (__bridge NSString *)kTISPropertyInputSourceCategory: (__bridge NSString *)kTISCategoryKeyboardInputSource,
        (__bridge NSString *)kTISPropertyInputSourceIsSelectCapable: @YES
    };
    return CFBridgingRelease(TISCreateInputSourceList((__bridge CFDictionaryRef)filter, false));
}

// A layout can support dozens of languages. Use its primary language, keeping
// script tags such as zh-Hans. The menu badge is not a language identifier.
static NSString *primaryLanguage(TISInputSourceRef source) {
    NSArray *languages = source ? (__bridge NSArray *)TISGetInputSourceProperty(source, kTISPropertyInputSourceLanguages) : nil;
    NSString *first = languages.firstObject;
    return first.length ? first : nil;
}

static NSString *badgeText(TISInputSourceRef source) {
    NSString *key = property(source, kTISPropertyInputSourceID);
    if ([key isEqual:@"com.apple.keylayout.US"]) return @"US";
    if ([key isEqual:@"com.apple.keylayout.Canadian-CSA"]) return @"CA";
    if ([key hasSuffix:@".ITABC"]) return @"拼";
    if ([key hasSuffix:@".Japanese"]) return @"あ";
    if ([key hasSuffix:@".2SetKorean"]) return @"한";
    NSString *code = [[primaryLanguage(source) componentsSeparatedByString:@"-"] firstObject];
    return code.length ? code.uppercaseString : @"⌨";
}

static NSImage *badge(TISInputSourceRef source, BOOL outline) {
    NSString *text = badgeText(source);
    NSFont *font = outline ? [NSFont systemFontOfSize:11 weight:NSFontWeightMedium]
                           : [NSFont systemFontOfSize:11.5 weight:NSFontWeightSemibold];
    NSDictionary *attrs = @{ NSFontAttributeName: font,
                             NSForegroundColorAttributeName: NSColor.blackColor };
    NSSize size = [text sizeWithAttributes:attrs];
    NSSize box = NSMakeSize(MAX(22, ceil(size.width)+5),16);
    NSImage *image = [NSImage imageWithSize:box flipped:NO drawingHandler:^BOOL(NSRect rect) {
        [NSColor.blackColor set];
        NSBezierPath *path = [NSBezierPath bezierPathWithRoundedRect:NSInsetRect(rect,0.5,0.5) xRadius:5 yRadius:5];
        if (outline) {
            path.lineWidth = 1;
            [path stroke];
        } else {
            [path fill];
            NSGraphicsContext.currentContext.compositingOperation = NSCompositingOperationDestinationOut;
        }
        [text drawAtPoint:NSMakePoint(round((box.width-size.width)*2)/4, round((box.height-size.height)*2)/4) withAttributes:attrs];
        return YES;
    }];
    image.template = YES;
    return image;
}

// Apple no longer ships a standalone Keyboard Viewer. The controller used
// by the system Input menu is private and can disappear. Check each selector
// at runtime and keep Keyboard Settings available independently.
@protocol Viewer <NSObject>
+ (BOOL)isEnabled;
+ (void)toggle;
@end
static Class<Viewer> viewer(void) {
    static dispatch_once_t once;
    static Class<Viewer> cls;
    dispatch_once(&once, ^{
        if (dlopen("/System/Library/PrivateFrameworks/TextInputMenuUI.framework/TextInputMenuUI", RTLD_LAZY | RTLD_LOCAL)) {
            Class c = NSClassFromString(@"KeyboardViewerController");
            if ([c respondsToSelector:@selector(toggle)] && [c respondsToSelector:@selector(isEnabled)]) cls = c;
        }
    });
    return cls;
}

typedef void (*Populate)(void *);
typedef void (*Action)(const char *, const char *);
@interface KeysKeyboardMenu : NSObject<NSMenuDelegate>
@property(nonatomic,strong) NSStatusItem *status;
@property(nonatomic) Populate populate;
@property(nonatomic) Action action;
@property(nonatomic,copy) NSString *definitionLanguage;
@end

@implementation KeysKeyboardMenu
- (void)updateBadge {
    TISInputSourceRef source = TISCopyCurrentKeyboardInputSource();
    if (!source) return;
    self.status.button.image = badge(source, YES);
    NSString *name = property(source, kTISPropertyLocalizedName);
    self.status.button.toolTip = [@"ccez-keys · " stringByAppendingString:name ?: @""];
    self.status.button.accessibilityLabel = self.status.button.toolTip;
    NSString *language = primaryLanguage(source) ?: @"en";
    if (![self.definitionLanguage isEqualToString:language]) {
        self.definitionLanguage = language;
        self.action("input_language", language.UTF8String);
    }
    CFRelease(source);
}
- (void)start {
    self.status = [NSStatusBar.systemStatusBar statusItemWithLength:NSVariableStatusItemLength];
    self.status.autosaveName = @"Keyboard";
    NSMenu *menu = [[NSMenu alloc] initWithTitle:@"ccez-keys"];
    menu.delegate = self;
    self.status.menu = menu;
    for (NSString *name in @[(__bridge NSString *)kTISNotifySelectedKeyboardInputSourceChanged,
                             (__bridge NSString *)kTISNotifyEnabledKeyboardInputSourcesChanged]) {
        [NSDistributedNotificationCenter.defaultCenter addObserverForName:name object:nil queue:NSOperationQueue.mainQueue
            usingBlock:^(__unused NSNotification *note){ [self updateBadge]; }];
    }
    [self updateBadge];
}
- (NSMenuItem *)add:(NSString *)title to:(NSMenu *)menu action:(SEL)action {
    NSMenuItem *item = [menu addItemWithTitle:title action:action keyEquivalent:@""];
    item.target = self;
    return item;
}
- (void)selectSource:(NSMenuItem *)item {
    if (TISSelectInputSource((__bridge TISInputSourceRef)item.representedObject) != noErr) NSBeep();
    [self updateBadge];
}
- (void)emoji:(id)sender {
    NSDictionary *filter = @{(__bridge NSString *)kTISPropertyInputSourceID: @"com.apple.CharacterPaletteIM"};
    NSArray *found = CFBridgingRelease(TISCreateInputSourceList((__bridge CFDictionaryRef)filter, false));
    if (!found.count || TISSelectInputSource((__bridge TISInputSourceRef)found.firstObject) != noErr)
        [NSApp orderFrontCharacterPalette:nil];
}
- (void)keyboardSettings:(id)sender {
    [NSWorkspace.sharedWorkspace openURL:[NSURL URLWithString:@"x-apple.systempreferences:com.apple.Keyboard-Settings.extension"]];
}
- (void)keyboardViewer:(id)sender {
    Class<Viewer> controller = viewer();
    if (controller) [controller toggle];
    else [self keyboardSettings:nil];
}
- (void)run:(NSMenuItem *)sender {
    NSDictionary *node = sender.representedObject;
    self.action([node[@"id"] UTF8String], [node[@"arg"] UTF8String]);
}
- (void)append:(NSArray *)nodes to:(NSMenu *)menu {
    for (NSDictionary *node in nodes) {
        if ([node[@"kind"] isEqual:@"sep"]) {
            [menu addItem:NSMenuItem.separatorItem];
            continue;
        }
        NSString *title = node[@"title"];
        SEL action = node[@"id"] ? @selector(run:) : NULL;
        if ([node[@"id"] isEqual:@"keyboard_settings"]) action = @selector(keyboardSettings:);
        NSMenuItem *item = [self add:title to:menu action:action];
        item.representedObject = node;
        if ([node[@"checked"] boolValue]) item.state = NSControlStateValueOn;
        if (node[@"items"]) {
            item.submenu = [[NSMenu alloc] initWithTitle:title];
            [self append:node[@"items"] to:item.submenu];
        }
        NSString *shortcut = node[@"shortcut"];
        if (shortcut) {
            // Visual hints only. Modifier-only events are handled by the tap.
            NSMutableParagraphStyle *p = [NSMutableParagraphStyle new];
            p.tabStops = @[[[NSTextTab alloc] initWithTextAlignment:NSTextAlignmentRight location:199 options:@{}]];
            item.attributedTitle = [[NSAttributedString alloc] initWithString:[NSString stringWithFormat:@"%@\t%@", title, shortcut]
                attributes:@{NSParagraphStyleAttributeName:p, NSFontAttributeName:[NSFont menuFontOfSize:0]}];
        }
    }
}
- (void)menuNeedsUpdate:(NSMenu *)menu {
    [menu removeAllItems];
    [self updateBadge];
    TISInputSourceRef current = TISCopyCurrentKeyboardInputSource();
    NSString *selected = property(current, kTISPropertyInputSourceID);
    if (current) CFRelease(current);
    // Keep the familiar inputs in a stable order. Include any newly enabled layouts.
    NSArray *order = @[@"US", @"CA", @"拼", @"あ", @"한"];
    NSArray *enabled = [sources() sortedArrayWithOptions:NSSortStable usingComparator:^NSComparisonResult(id a,id b) {
        NSUInteger i = [order indexOfObject:badgeText((__bridge TISInputSourceRef)a)];
        NSUInteger j = [order indexOfObject:badgeText((__bridge TISInputSourceRef)b)];
        return i == j ? NSOrderedSame : i < j ? NSOrderedAscending : NSOrderedDescending;
    }];
    for (id obj in enabled) {
        TISInputSourceRef source = (__bridge TISInputSourceRef)obj;
        NSString *key = property(source,kTISPropertyInputSourceID);
        NSString *name = [key hasSuffix:@".Japanese"] ? @"Japanese" : property(source,kTISPropertyLocalizedName);
        NSMenuItem *item = [self add:name ?: key to:menu action:@selector(selectSource:)];
        item.representedObject = obj;
        item.image = badge(source, NO);
        if ([key isEqual:selected]) item.state = NSControlStateValueOn;
    }
    [menu addItem:NSMenuItem.separatorItem];
    [self add:@"Show Emoji & Symbols" to:menu action:@selector(emoji:)].image =
        [NSImage imageWithSystemSymbolName:@"keyboard.badge.ellipsis" accessibilityDescription:nil];
    NSString *label = [viewer() isEnabled] ? @"Hide Keyboard Viewer" : @"Show Keyboard Viewer";
    [self add:label to:menu action:@selector(keyboardViewer:)].image =
        [NSImage imageWithSystemSymbolName:@"keyboard" accessibilityDescription:nil];
    [menu addItem:NSMenuItem.separatorItem];
#if __MAC_OS_X_VERSION_MAX_ALLOWED >= 270000
    // Keep input badges and viewer symbols visible on systems that suppress menu icons.
    if (@available(macOS 27.0, *)) {
        for (NSMenuItem *item in menu.itemArray)
            if (item.image) item.preferredImageVisibility = NSMenuItemImageVisibilityVisible;
    }
#endif
    self.populate((__bridge void *)menu);
}
@end

static KeysKeyboardMenu *owner;
void keys_start_menu(Populate populate, Action action) {
    owner = [KeysKeyboardMenu new];
    owner.populate = populate;
    owner.action = action;
    [owner start];
}
void keys_append_menu(void *menu, const uint8_t *bytes, size_t length) {
    NSData *data = [NSData dataWithBytes:bytes length:length];
    NSArray *nodes = [NSJSONSerialization JSONObjectWithData:data options:0 error:NULL];
    [owner append:nodes to:(__bridge NSMenu *)menu];
}
