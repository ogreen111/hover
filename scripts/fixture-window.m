// A tiny macOS window with four buttons, for checking real desktop control
// against something that is safe to click. Each click is printed as one JSON
// line and removes the button, so a controller can verify its own effect.
//
// Also supports `--overlay=passthrough x y w h` and `--overlay=opaque x y w h`
// to spawn a separate-process window at layer > 25 (above the status bar level)
// over the fixture, matching a screen recorder's capture frame or an opaque
// floating window.
//
//   clang -fobjc-arc -framework Cocoa scripts/fixture-window.m -o /tmp/hover-fixture
//   /tmp/hover-fixture
#import <Cocoa/Cocoa.h>
#import <fcntl.h>
#import <unistd.h>

// Run "Hover Peer" --peer UUID and "Hover Source" --source UUID with
// the same fresh uuidgen value. No caller-supplied filesystem paths.
static NSString *syncPath(const char *token) {
    NSUUID *key = [[NSUUID alloc] initWithUUIDString:@(token)];
    return key ? [NSTemporaryDirectory() stringByAppendingPathComponent:
        [@"hover-fixture-" stringByAppendingString:key.UUIDString]] : nil;
}

// --icons supplies one match, two ambiguous siblings and a close non-sibling.
static void addIcons(NSView *view) {
    NSImage *image = [NSImage imageWithSize:NSMakeSize(16, 16) flipped:NO drawingHandler:^BOOL(NSRect rect) {
        [NSColor.controlAccentColor setFill];
        [[NSBezierPath bezierPathWithOvalInRect:rect] fill];
        return YES;
    }];
    void (^icon)(NSView *, CGFloat, CGFloat) = ^(NSView *parent, CGFloat x, CGFloat y) {
        NSButton *button = [NSButton buttonWithImage:image target:nil action:nil];
        button.title = @"";
        button.frame = NSMakeRect(x, y, 32, 28);
        [parent addSubview:button];
    };
    void (^label)(NSString *, CGFloat, CGFloat) = ^(NSString *text, CGFloat x, CGFloat y) {
        NSTextField *field = [NSTextField labelWithString:text];
        field.frame = NSMakeRect(x, y + 4, 100, 20);
        [view addSubview:field];
    };
    label(@"Downloads", 40, 150);
    icon(view, 154, 150);
    label(@"Total", 130, 70);
    icon(view, 45, 70);
    icon(view, 85, 70);
    label(@"Status", 540, 175);
    NSBox *pane = [[NSBox alloc] initWithFrame:NSMakeRect(530, 95, 120, 70)];
    pane.titlePosition = NSNoTitle;
    [view addSubview:pane];
    icon(pane.contentView, 34, 18);
}


@interface Board : NSObject <NSApplicationDelegate>
@property(strong) NSWindow *window;
@property(assign) BOOL icons;
@property(assign) double driftDelay;
@property(strong) NSButton *downloads;
@property(copy) NSString *signalPath;
@property(assign) BOOL peer;
@property(assign) BOOL chain;
@property(strong) NSTextField *status;

@property(copy) NSString *overlayMode;
@property(assign) NSRect overlayRect;
@end

@implementation Board
- (void)addButtons:(NSView *)root {
    NSArray<NSString *> *titles = @[ self.driftDelay > 0 ? @"Downloads" : @"Refresh", @"Export", @"Archive", @"Preview" ];
    for (NSUInteger i = 0; !self.chain && !self.signalPath && !self.icons && i < titles.count; i++) {
        NSButton *button = [NSButton buttonWithTitle:titles[i] target:self action:@selector(press:)];
        if (i == 0 && self.driftDelay > 0) self.downloads = button;
        button.frame = NSMakeRect(40 + i * 170, 90, 140, 36);
        [root addSubview:button];
    }
}
- (void)applicationDidResignActive:(NSNotification *)notification {
    if (!self.downloads) return;
    NSButton *button = self.downloads;
    self.downloads = nil;
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, (int64_t)(self.driftDelay * NSEC_PER_SEC)),
                   dispatch_get_main_queue(), ^{
        [button removeFromSuperview];
        puts("{\"drift\":true}");
        fflush(stdout);
    });
}

- (void)addSyncControls:(NSView *)root {
    if (self.peer) {
        self.status = [NSTextField labelWithString:@"Waiting"];
        self.status.frame = NSMakeRect(40, 90, 200, 30);
        [root addSubview:self.status];
        [NSTimer scheduledTimerWithTimeInterval:0.05 repeats:YES block:^(NSTimer *timer) {
            if (access(self.signalPath.fileSystemRepresentation, F_OK) != 0) return;
            [timer invalidate];
            dispatch_after(dispatch_time(DISPATCH_TIME_NOW, NSEC_PER_SEC), dispatch_get_main_queue(), ^{
                self.status.stringValue = @"Synced";
                printf("{\"synced\":true}\n");
                fflush(stdout);
            });
        }];
    } else {
        NSButton *refresh = [NSButton buttonWithTitle:@"Refresh Metrics" target:self action:@selector(press:)];
        refresh.frame = NSMakeRect(40, 90, 180, 36);
        [root addSubview:refresh];
    }
}
// --chain changes only an in-memory status label. Export never touches disk.
- (void)addChainControls:(NSView *)root {
    self.status = [NSTextField labelWithString:@"Waiting"];
    self.status.frame = NSMakeRect(430, 90, 180, 36);
    [root addSubview:self.status];
    for (NSString *title in @[@"Refresh", @"Export"]) {
        NSButton *button = [NSButton buttonWithTitle:title target:self action:@selector(press:)];
        button.frame = NSMakeRect([title isEqual:@"Refresh"] ? 40 : 240, 90, 150, 36);
        [root addSubview:button];
    }
}
- (void)press:(NSButton *)sender {
    if (self.chain) {
        self.status.stringValue = [sender.title isEqual:@"Refresh"] ? @"Synced" : @"Saved";
        return;
    }
    if (self.signalPath) {
        int fd = open(self.signalPath.fileSystemRepresentation, O_CREAT | O_EXCL | O_WRONLY, 0600);
        if (fd < 0) return;
        close(fd);
    }
    printf("{\"clicked\":\"%s\"}\n", sender.title.UTF8String);
    fflush(stdout);
    [sender removeFromSuperview];
}
- (void)applicationDidFinishLaunching:(NSNotification *)note {
    if (self.overlayMode.length > 0) {
        BOOL passthrough = [self.overlayMode isEqualToString:@"passthrough"];
        self.window = [[NSWindow alloc] initWithContentRect:self.overlayRect
                                                  styleMask:NSWindowStyleMaskBorderless
                                                    backing:NSBackingStoreBuffered
                                                      defer:NO];
        self.window.level = NSStatusWindowLevel + 1;
        self.window.opaque = !passthrough;
        self.window.hasShadow = NO;
        self.window.ignoresMouseEvents = passthrough;
        self.window.backgroundColor = passthrough
            ? [NSColor colorWithCalibratedRed:0.15 green:0.55 blue:0.95 alpha:0.22]
            : [NSColor colorWithCalibratedRed:0.18 green:0.20 blue:0.26 alpha:0.95];
        self.window.collectionBehavior =
            NSWindowCollectionBehaviorCanJoinAllSpaces | NSWindowCollectionBehaviorStationary;
        [self.window orderFrontRegardless];
        printf("{\"overlay_ready\":\"%s\"}\n", self.overlayMode.UTF8String);
        fflush(stdout);
        return;
    }

    self.window = [[NSWindow alloc] initWithContentRect:NSMakeRect(0, 0, 730, 220)
                                              styleMask:NSWindowStyleMaskTitled | NSWindowStyleMaskClosable
                                                backing:NSBackingStoreBuffered
                                                  defer:NO];
    self.window.title = @"Hover Fixture";
    if (self.signalPath) {
        self.window.title = self.peer ? @"Hover Peer" : @"Hover Source";
        [self addSyncControls:self.window.contentView];
    }
    if (self.chain) [self addChainControls:self.window.contentView];
    if (self.icons) addIcons(self.window.contentView);
    [self addButtons:self.window.contentView];
    [self.window center];
    [self.window makeKeyAndOrderFront:nil];
    [NSApp activateIgnoringOtherApps:YES];
    NSRect f = self.window.frame;
    printf("{\"ready\":true,\"frame\":[%.1f,%.1f,%.1f,%.1f]}\n",
           f.origin.x, f.origin.y, f.size.width, f.size.height);
    fflush(stdout);
}
- (BOOL)applicationShouldTerminateAfterLastWindowClosed:(NSApplication *)app {
    return YES;
}
@end

int main(int argc, const char *argv[]) {
    @autoreleasepool {
        NSApplication *app = NSApplication.sharedApplication;
        Board *board = [Board new];
        if (argc >= 2 && (!strcmp(argv[1], "--peer") || !strcmp(argv[1], "--source"))) {
            if (argc != 3 || !(board.signalPath = syncPath(argv[2])) ||
                access(board.signalPath.fileSystemRepresentation, F_OK) == 0) return 2;
            board.peer = !strcmp(argv[1], "--peer");
        }
        if (argc >= 2 && !strcmp(argv[1], "--drift-on-blur")) {
            if (argc != 3) return 2;
            char *end;
            double seconds = strtod(argv[2], &end);
            if (*end || !isfinite(seconds) || seconds <= 0 || seconds > 60) return 2;
            board.driftDelay = seconds;
        }
#ifdef HOVER_TEST_LAYOUT
        // Read local AppKit roles without ordering a window or querying another process.
        NSView *root = [[NSView alloc] initWithFrame:NSMakeRect(0, 0, 400, 300)];
        NSButton *first = [NSButton buttonWithTitle:@"Fixture" target:nil action:nil];
        NSButton *second = [NSButton buttonWithTitle:@"Fixture" target:nil action:nil];
        first.accessibilityRole = NSAccessibilityButtonRole;
        second.accessibilityRole = NSAccessibilityLinkRole;
        for (NSButton *control in @[first, second]) {
            control.frame = NSMakeRect(300, 250, 70, 22);
            [root addSubview:control];
            NSRect r = control.frame;
            printf("%s %.0f %.0f %.0f %.0f\n", control.accessibilityRole.UTF8String,
                   r.origin.x, NSHeight(root.bounds) - NSMaxY(r), r.size.width, r.size.height);
            [control removeFromSuperview];
        }
        return 0;
#endif
#ifdef HOVER_TEST_DRIFT
        // Exercise the real argument parser, controls and delegate without opening a window.
        NSView *root = [NSView new];
        [board addButtons:root];
        NSButton *button = board.downloads;
        if (![button.title isEqualToString:@"Downloads"] || root.subviews.count != 4) return 1;
        NSNotification *blur = [NSNotification notificationWithName:NSApplicationDidResignActiveNotification object:app];
        [board applicationDidResignActive:blur];
        [board applicationDidResignActive:blur];
        if (!button.superview) return 1;
        [[NSRunLoop mainRunLoop] runUntilDate:[NSDate dateWithTimeIntervalSinceNow:0.2]];
        return button.superview || root.subviews.count != 3;
#endif
        board.chain = argc == 2 && strcmp(argv[1], "--chain") == 0;
        board.icons = argc == 2 && strcmp(argv[1], "--icons") == 0;
        if (argc >= 6 && (strcmp(argv[1], "--overlay=passthrough") == 0 ||
                          strcmp(argv[1], "--overlay=opaque") == 0)) {
            app.activationPolicy = NSApplicationActivationPolicyAccessory;
            board.overlayMode = strcmp(argv[1], "--overlay=passthrough") == 0 ? @"passthrough" : @"opaque";
            board.overlayRect = NSMakeRect(atof(argv[2]), atof(argv[3]), atof(argv[4]), atof(argv[5]));
        } else {
            app.activationPolicy = NSApplicationActivationPolicyRegular;
        }
        app.delegate = board;
        [app run];
    }
    return 0;
}
