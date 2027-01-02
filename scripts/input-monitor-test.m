// Compile the native listener in isolation. Test ports cannot receive system
// input. This executable never requests a grant or dispatches an event.
#import <ApplicationServices/ApplicationServices.h>
#include <assert.h>
#include <unistd.h>

static bool accessibilityGranted, inputGranted, tapEnabled, failCreate, failRestore;
static int created, pauses;
static CGEventTapCallBack observer;

static void unusedMessage(CFMachPortRef port, void *message, CFIndex size, void *info) {
    (void)port; (void)message; (void)size; (void)info;
    assert(false);
}

static CFMachPortRef localPort(CGEventTapLocation location, CGEventTapPlacement place,
                               CGEventTapOptions options, CGEventMask mask,
                               CGEventTapCallBack callback, void *info) {
    assert(location == kCGSessionEventTap && place == kCGHeadInsertEventTap);
    assert(options == kCGEventTapOptionListenOnly && (mask & CGEventMaskBit(kCGEventKeyDown)));
    assert(!info);
    created++;
    observer = callback;
    if (failCreate) return NULL;
    return CFMachPortCreate(NULL, unusedMessage, NULL, NULL);
}

static AXError fixtureAttribute(AXUIElementRef el, CFStringRef key, CFTypeRef *value) {
    NSDictionary *attrs = (__bridge NSDictionary *)el;
    if ([attrs[@"silentMetadata"] isEqual:(__bridge NSString *)key]) return kAXErrorCannotComplete;
    id result = attrs[(__bridge NSString *)key];
    if (!result) return kAXErrorNoValue;
    *value = CFBridgingRetain(result);
    return kAXErrorSuccess;
}
// The real call reports a missing attribute and a silent application
// differently. An entry named "error" stands for the second.
static int batches;
static AXError fixtureAttributes(AXUIElementRef el, CFArrayRef keys, AXCopyMultipleAttributeOptions options,
                                 CFArrayRef *values) {
    (void)options;
    batches++;
    NSDictionary *attrs = (__bridge NSDictionary *)el;
    if ([attrs[@"error"] isEqual:@"hard"]) return kAXErrorFailure;
    if ([attrs[@"error"] isEqual:@"always"]) return kAXErrorCannotComplete;
    if ([attrs[@"error"] isEqual:@"once"]) {
        [(NSMutableDictionary *)attrs removeObjectForKey:@"error"];
        return kAXErrorCannotComplete;
    }
    // This page has a window frame and buttons before its content appears.
    if ([attrs[@"loading"] intValue] > 0) {
        int remaining = [attrs[@"loading"] intValue];
        ((NSMutableDictionary *)attrs)[@"loading"] = @(remaining - 1);
        attrs = @{@"AXRole": @"AXWebArea", @"AXChildren": @[]};
    }
    NSMutableArray *found = [NSMutableArray array];
    for (NSString *key in (__bridge NSArray *)keys) {
        AXError missing = [attrs[@"silent"] isEqual:key] ? kAXErrorCannotComplete : kAXErrorNoValue;
        [found addObject:attrs[key] ?: CFBridgingRelease(AXValueCreate(kAXValueAXErrorType, &missing))];
    }
    *values = CFBridgingRetain(found);
    return kAXErrorSuccess;
}
static AXError setResult = kAXErrorSuccess;
static int sets;
static AXError fixtureSet(AXUIElementRef el, CFStringRef key, CFTypeRef value) {
    (void)el; (void)key; (void)value;
    sets++;
    return setResult;
}
static NSDictionary *currentApp;
static AXUIElementRef fixtureApp(pid_t pid) {
    (void)pid;
    return (AXUIElementRef)CFBridgingRetain(currentApp);
}
static AXUIElementRef fixtureSystem(void) { return (AXUIElementRef)CFBridgingRetain(@{@"system": @YES}); }
static float defaultTimeout;
static AXError fixtureTimeout(AXUIElementRef el, float seconds) {
    if (((__bridge NSDictionary *)el)[@"system"]) defaultTimeout = seconds;
    return kAXErrorSuccess;
}
#import <libproc.h>
static NSDictionary *fixtureHit;
static AXError fixturePosition(AXUIElementRef system, float x, float y, AXUIElementRef *hit) {
    (void)system; (void)x; (void)y;
    if (!fixtureHit) return kAXErrorNoValue;
    *hit = (AXUIElementRef)CFBridgingRetain(fixtureHit);
    return kAXErrorSuccess;
}
static AXError fixturePid(AXUIElementRef element, pid_t *pid) {
    (void)element;
    *pid = 42;
    return kAXErrorSuccess;
}
static int fixturePath(int pid, void *path, uint32_t size) {
    return pid == 42 ? (int)strlcpy(path, "/System/Library/CoreServices/Finder.app/Contents/MacOS/Finder", size) : 0;
}
static AXError fixtureActions(AXUIElementRef element, CFArrayRef *names) {
    NSDictionary *item = (__bridge NSDictionary *)element;
    if (item[@"actionError"]) return kAXErrorCannotComplete;
    *names = (CFArrayRef)CFBridgingRetain(item[@"actions"] ?: @[]);
    return kAXErrorSuccess;
}
#define AXUIElementCopyActionNames fixtureActions
#define AXUIElementGetTypeID CFDictionaryGetTypeID
#define AXUIElementCopyElementAtPosition fixturePosition
#define AXUIElementGetPid fixturePid
#define proc_pidpath fixturePath
#define AXUIElementCopyAttributeValue fixtureAttribute
#define AXUIElementCopyMultipleAttributeValues fixtureAttributes
#define AXUIElementSetAttributeValue fixtureSet
#define AXUIElementCreateApplication fixtureApp
#define AXUIElementCreateSystemWide fixtureSystem
#define AXUIElementSetMessagingTimeout fixtureTimeout
#define AXIsProcessTrusted() accessibilityGranted
#define CGPreflightListenEventAccess() inputGranted
#define CGPreflightScreenCaptureAccess() false
#define CGEventTapCreate localPort
#define CGEventTapEnable(port, enabled) (tapEnabled = (enabled) && !failRestore)
#define CGEventTapIsEnabled(port) (tapEnabled && CFMachPortIsValid(port))
#include "../src-rust/native/desktop.m"

static void pauseTask(bool escape) {
    assert(!escape && !rd_listening() && !rd_drive_ready());
    pauses++;
}

static double movedX, movedY;
static int presses;
static void onMove(double dx, double dy) { movedX += dx; movedY += dy; }
static void onPress(bool escape) { (void)escape; presses++; }
// Only plain movement is measured. Every other kind of input reports at once.
static void checkMovement(void) {
    inputHandler = onPress;
    rd_on_move(onMove);
    CGEventType kinds[] = {kCGEventMouseMoved, kCGEventLeftMouseDown, kCGEventRightMouseDown,
                           kCGEventLeftMouseDragged, kCGEventOtherMouseDown};
    for (int i = 0; i < 5; i++) {
        CGEventRef e = CGEventCreateMouseEvent(NULL, kinds[i], CGPointMake(9, 9), kCGMouseButtonLeft);
        CGEventSetIntegerValueField(e, kCGMouseEventDeltaX, 3);
        CGEventSetIntegerValueField(e, kCGMouseEventDeltaY, -2);
        receive(NULL, kinds[i], e, NULL);
        CFRelease(e);
        assert(movedX == 3 && movedY == -2 && presses == i);
    }
    rd_on_move(NULL);
    CGEventRef e = CGEventCreateMouseEvent(NULL, kCGEventMouseMoved, CGPointZero, kCGMouseButtonLeft);
    receive(NULL, kCGEventMouseMoved, e, NULL);
    CFRelease(e);
    assert(presses == 5);
}

static void attachAndLose(bool disable, bool fail) {
    int before = pauses;
    tapEnabled = failRestore = false;
    CFRunLoopPerformBlock(CFRunLoopGetCurrent(), kCFRunLoopDefaultMode, ^{
        assert(rd_listening() && observer);
        assert(rd_drive_ready() == accessibilityGranted);
        assert((rd_permissions() & 4) != 0);
        if (disable) {
            failRestore = fail;
            tapEnabled = false;
            CGEventRef notice = CGEventCreate(NULL);
            assert(notice);
            observer((CGEventTapProxy)eventTap, kCGEventTapDisabledByTimeout, notice, NULL);
            CFRelease(notice);
            assert(rd_listening() == !fail && pauses == before + 1);
        }
        // Simulate an invalidation with no final timeout notification.
        CFMachPortInvalidate(eventTap);
    });
    rd_listen(pauseTask);
    assert(!rd_listening() && !rd_drive_ready() && eventTap == NULL);
    assert(pauses == before + 1 + (disable && !fail));
}

static void checkWindows(void) {
    assert(rd_window_private(1, 0, 0, 400, 300));
    assert(browserWindowIsPrivate(NULL));
    NSMutableArray *controls = [NSMutableArray array];
    CGPoint pos = CGPointMake(50, 100);
    CGSize size = CGSizeMake(400, 300);
    NSDictionary *window = @{
        @"AXRole": @"AXWindow", @"AXSubrole": @"AXStandardWindow", @"AXChildren": controls,
        @"AXPosition": CFBridgingRelease(AXValueCreate(kAXValueCGPointType, &pos)),
        @"AXSize": CFBridgingRelease(AXValueCreate(kAXValueCGSizeType, &size))
    };
    AXUIElementRef win = (__bridge AXUIElementRef)window;
    assert(browserWindowIsPrivate(win));
    for (int i = 0; i < 150; i++) [controls addObject:@{@"AXRole": @"AXButton"}];
    assert(!browserWindowIsPrivate(win));
    [controls addObject:@{@"AXRole": @"AXButton", @"AXDescription": @"Incognito"}];
    assert(browserWindowIsPrivate(win));
    [controls removeLastObject];
    // A long bookmarks bar or tab strip is read in full, not refused unread.
    while (controls.count < 600) [controls addObject:@{@"AXRole": @"AXButton"}];
    batches = 0;
    assert(windowPrivacy(win) == RDPrivacyNormal && batches == 601);
    [controls addObject:@{@"AXRole": @"AXButton", @"AXHelp": @"Leave Incognito"}];
    assert(windowPrivacy(win) == RDPrivacyPrivate);
    [controls removeLastObject];
    // A control that vanished is read again. One that never answers still blocks.
    [controls addObject:[@{@"AXRole": @"AXButton", @"error": @"once"} mutableCopy]];
    assert(windowPrivacy(win) == RDPrivacyNormal);
    for (NSDictionary *silent in @[@{@"AXRole": @"AXButton", @"error": @"always"}, @{@"AXTitle": @"No role"},
                                   @{@"AXRole": @"AXButton", @"silent": @"AXTitle"},
                                   @{@"AXRole": @"AXGroup", @"silent": @"AXChildren"}]) {
        [controls replaceObjectAtIndex:controls.count - 1 withObject:silent];
        assert(windowPrivacy(win) == RDPrivacyUnknown && browserWindowIsPrivate(win));
        // An unread control never hides a private label that was read.
        [controls addObject:@{@"AXRole": @"AXButton", @"AXTitle": @"Incognito"}];
        assert(windowPrivacy(win) == RDPrivacyPrivate);
        [controls removeLastObject];
    }
    [controls removeLastObject];
    // More than one request can verify is never assumed to be normal.
    while (controls.count < 4096) [controls addObject:@{@"AXRole": @"AXButton"}];
    assert(browserWindowIsPrivate(win));
    [controls removeObjectsInRange:NSMakeRange(150, controls.count - 150)];
    NSMutableArray *windows = [NSMutableArray arrayWithObject:window];
    NSDictionary *app = @{@"AXWindows": windows};
    AXUIElementRef owner = (__bridge AXUIElementRef)app;
    NSDictionary *front = @{@"bounds": box((CGRect){pos, size})};
    assert(standardWindowForBounds(owner, front) == window);
    NSDictionary *other = @{@"bounds": box(CGRectMake(600, 100, 400, 300))};
    assert(!standardWindowForBounds(owner, other));
    [windows addObject:window];
    assert(!standardWindowForBounds(owner, front));

    // Two normal windows of one size are both verified. A private or an
    // unreadable twin still blocks, in either order.
    CGRect frame = (CGRect){pos, size};
    assert(privacyForBounds(owner, frame) == RDPrivacyNormal);
    assert(privacyForBounds(owner, CGRectMake(600, 100, 400, 300)) == RDPrivacyUnknown);
    assert(privacyForBounds(owner, CGRectZero) == RDPrivacyUnknown);
    NSMutableDictionary *twin = [window mutableCopy];
    twin[@"AXChildren"] = @[@{@"AXRole": @"AXButton", @"AXTitle": @"Incognito"}];
    for (NSUInteger at = 0; at < 2; at++) {
        [windows insertObject:twin atIndex:at];
        assert(privacyForBounds(owner, frame) == RDPrivacyPrivate);
        [windows replaceObjectAtIndex:at withObject:@{@"error": @"always"}];
        assert(privacyForBounds(owner, frame) == RDPrivacyUnknown);
        [windows removeObjectAtIndex:at];
    }
    assert(privacyForBounds((__bridge AXUIElementRef)@{}, frame) == RDPrivacyUnknown);
    accessibilityGranted = true;
    currentApp = app;
    assert(rd_window_private(1, pos.x, pos.y, size.width, size.height) == RDPrivacyNormal);
    assert(rd_window_private(1, 600, 100, 400, 300) == RDPrivacyUnknown);
    assert(defaultTimeout > 0 && defaultTimeout < 1);
    accessibilityGranted = false;
    assert(rd_window_private(1, pos.x, pos.y, size.width, size.height) == RDPrivacyUnknown);
}

static NSDictionary *listed(int number, int pid, CGRect r) {
    return @{(id)kCGWindowNumber: @(number), (id)kCGWindowOwnerPID: @(pid), (id)kCGWindowLayer: @0,
             (id)kCGWindowAlpha: @1, (id)kCGWindowOwnerName: @"Browser",
             (id)kCGWindowBounds: CFBridgingRelease(CGRectCreateDictionaryRepresentation(r))};
}
static void checkSuggestions(void) {
    pid_t pid = getpid() + 1;
    CGRect big = CGRectMake(0, 0, 1200, 800), small = CGRectMake(200, 80, 600, 300);
    NSDictionary *page = listed(1, pid, big), *list = listed(2, pid, small), *twin = listed(3, pid, big);
    NSDictionary *foreign = listed(4, pid + 1, big);
    BOOL (^onPage)(CGRect *) = ^BOOL(CGRect *r) { *r = big; return YES; };
    BOOL (^onList)(CGRect *) = ^BOOL(CGRect *r) { *r = small; return YES; };
    BOOL (^silent)(CGRect *) = ^BOOL(CGRect *r) { (void)r; return NO; };
    NSArray *open = @[list, page, twin];
    assert(mayBeTransient(list, open) && !mayBeTransient(page, open));
    assert(!mayBeTransient(list, (@[list, foreign])));
    assert(underTransient(list, open, big) == page && underTransient(list, open, small) == list);
    assert(typingReaches(pid, 1, open, onPage) && typingReaches(pid, 1, (@[foreign, page]), silent));
    // A window that holds the focus is a destination of its own, and a second
    // window of the same size is not the one in front.
    assert(!typingReaches(pid, 1, open, onList) && !typingReaches(pid, 3, open, onPage));
    assert(!typingReaches(pid, 1, open, silent) && !typingReaches(pid, 9, open, onPage));
}
static void checkEncoding(void) {
    unichar half = 0xd83d;
    NSString *broken = [@"Go " stringByAppendingString:[NSString stringWithCharacters:&half length:1]];
    NSString *lengthy = [[@"" stringByPaddingToLength:1599 withString:@"a" startingAtIndex:0]
        stringByAppendingString:@"\U0001F600 tail"];
    assert(validText(lengthy).length == 1599);
    char *raw = encoded(@{@"targets": @[@{@"label": broken, @"x": @(INFINITY)}, @{@"label": @"Save \U0001F600"}]});
    assert(raw);
    NSDictionary *back = [NSJSONSerialization JSONObjectWithData:[NSData dataWithBytes:raw length:strlen(raw)]
                                                         options:0 error:nil];
    assert([back[@"targets"][0][@"label"] isEqual:@"Go \ufffd"] && [back[@"targets"][0][@"x"] isEqual:@0]);
    assert([back[@"targets"][1][@"label"] isEqual:@"Save \U0001F600"]);
    rd_free(raw);
}
static NSDictionary *payload(CGImageRef image, bool ocr, bool picture) {
    char *raw = capturePayload(image, @[], ocr, picture);
    NSDictionary *value = [NSJSONSerialization JSONObjectWithData:[NSData dataWithBytes:raw length:strlen(raw)]
                                                          options:0 error:nil];
    rd_free(raw);
    return value;
}
static void checkVisualDigest(void) {
    CGColorSpaceRef space = CGColorSpaceCreateDeviceRGB();
    CGContextRef canvas = CGBitmapContextCreate(NULL, 40, 30, 8, 0, space, (CGBitmapInfo)kCGImageAlphaPremultipliedLast);
    CGContextSetRGBFillColor(canvas, 1, .5, 0, 1);
    CGContextFillRect(canvas, CGRectMake(5, 5, 9, 9));
    CGImageRef image = CGBitmapContextCreateImage(canvas);
    CGContextFillRect(canvas, CGRectMake(20, 5, 9, 9));
    CGImageRef changed = CGBitmapContextCreateImage(canvas);
    // The first look asks for words only, the check before a click for a picture.
    NSDictionary *look = payload(image, true, false), *check = payload(image, true, true);
    assert([look[@"digest"] length] == 64 && [look[@"digest"] isEqual:check[@"digest"]]);
    assert(![look[@"jpeg"] length] && [check[@"jpeg"] length]);
    assert(![payload(changed, true, true)[@"digest"] isEqual:look[@"digest"]]);
    CGImageRelease(image); CGImageRelease(changed); CGContextRelease(canvas); CGColorSpaceRelease(space);
    char *raw = rd_capture(getpid(), 1, 0, 0, 400, 300, true, true);
    assert(raw && strstr(raw, "window"));
    rd_free(raw);
    raw = rd_capture(getppid(), 1, 0, 0, 400, 300, true, true);
    assert(raw && strstr(raw, "permission"));
    rd_free(raw);
    // A stale stream with the same window number must not count as active.
    feed = [RDWindowStream new];
    feed.windowID = 1;
    feed.ownerPID = getppid() + 1;
    raw = rd_capture(getppid(), 1, 0, 0, 400, 300, true, true);
    assert(raw && strstr(raw, "permission"));
    rd_free(raw);
    feed = nil;
}
static void checkTreeRequest(void) {
    pid_t pid = getpid();
    NSMutableDictionary *page = [@{@"AXRole": @"AXWebArea", @"AXChildren": @[]} mutableCopy];
    AXUIElementRef app = (__bridge AXUIElementRef)@{
        @"AXFocusedWindow": @{@"AXRole": @"AXWindow", @"AXChildren": @[@{@"AXRole": @"AXToolbar"}, page]}};
    assert(!webTreeReady(app)); // A toolbar alone is not the page.
    setResult = kAXErrorCannotComplete;
    prepareTree(app, pid);
    assert(!pidEnhanced(pid, NULL) && sets == 2); // A missed request is made again.
    setResult = kAXErrorSuccess;
    dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 200 * NSEC_PER_MSEC), dispatch_get_global_queue(0, 0), ^{
        page[@"AXChildren"] = @[@{@"AXRole": @"AXHeading"}];
    });
    CFAbsoluteTime start = CFAbsoluteTimeGetCurrent();
    prepareTree(app, pid);
    assert(CFAbsoluteTimeGetCurrent() - start > .15 && webTreeReady(app));
    assert(pidEnhanced(pid, NULL) && sets == 4);
    prepareTree(app, pid);
    assert(sets == 4);
    for (NSString *bundle in @[@"org.chromium.Chromium", @"com.vivaldi.Vivaldi", @"com.operasoftware.Opera",
                               @"com.kagi.kagimacOS", @"app.zen-browser.zen", @"com.google.Chrome"])
        assert(isBrowserBundle(bundle));
    assert(!isBrowserBundle(@"com.apple.TextEdit") && !isBrowserBundle(@"com.zendesk.app"));
}
static NSDictionary *scanned(NSArray *children) {
    CGPoint pos = CGPointMake(0, 0);
    CGSize size = CGSizeMake(400, 300);
    id at = CFBridgingRelease(AXValueCreate(kAXValueCGPointType, &pos));
    id extent = CFBridgingRelease(AXValueCreate(kAXValueCGSizeType, &size));
    NSMutableArray *items = [NSMutableArray array];
    for (NSDictionary *child in children) {
        NSMutableDictionary *item = [child mutableCopy];
        item[@"AXPosition"] = at;
        item[@"AXSize"] = extent;
        [items addObject:item];
    }
    currentApp = @{@"AXFocusedWindow": @{@"AXRole": @"AXWindow", @"AXPosition": at, @"AXSize": extent,
                                         @"AXChildren": items}};
    char *raw = rd_ax(getpid(), 0, 0, 400, 300, NULL, false, false);
    assert(raw);
    NSDictionary *tree = [NSJSONSerialization JSONObjectWithData:[NSData dataWithBytes:raw length:strlen(raw)]
                                                         options:0 error:nil];
    rd_free(raw);
    return tree;
}
static void checkTextAreaReadback(void) {
    NSString *limit = [@"" stringByPaddingToLength:1600 withString:@"x" startingAtIndex:0];
    NSString *padded = [[@"" stringByPaddingToLength:2000 withString:@" " startingAtIndex:0]
        stringByAppendingString:@"password: synthetic"];
    for (NSString *raw in @[@"", @"North  South", @"North\nSouth", limit, @"North South\n",
                            @" North South", @"North South ", @"\tNorth South", @" \t",
                            [limit stringByAppendingString:@"x"], padded]) {
        NSDictionary *tree = scanned(@[@{@"AXRole":@"AXTextArea", @"AXValue":raw}]);
        NSString *bounded = validText(raw);
        assert([tree[@"inexact_text_area"] boolValue] == ![raw isEqual:bounded]);
        assert([tree[@"values"] isEqual:(bounded.length ? @[bounded] : @[])]);
        assert(![tree[@"blank_textedit"] boolValue]);
    }
    NSDictionary *field = scanned(@[@{@"AXRole":@"AXTextField", @"AXValue":@" North "}]);
    assert(![field[@"inexact_text_area"] boolValue] && [field[@"values"] isEqual:@[@"North"]]);
}
static void checkProgress(void) {
    NSArray *expected = @[@"progress:0", @"progress:25", @"progress:50", @"progress:75", @"progress:100"];
    for (int i = 0; i <= 4; i++) {
        double boundary = 10 + 5 * i;
        assert([progressContext(@[@10, @30, @(boundary), @NO]) isEqual:expected[i]]);
        if (i) assert([progressContext(@[@10, @30, @(nextafter(boundary, 0)), @NO]) isEqual:expected[i - 1]]);
    }
    assert(!progressContext(@[@0, @100, @0, NSNull.null]));
    assert([progressContext(@[@0, @100, @1, NSNull.null]) isEqual:@"progress:0"]);
    assert(!progressContext(nil));
    assert(!progressContext(@[@0, @1]));
    assert(!progressContext(@[@0, @1, @0, @YES]));
    assert(!progressContext(@[@1, @1, @1, @NO]));
    assert(!progressContext(@[@2, @1, @1, @NO]));
    assert(!progressContext(@[@0, @1, @2, @NO]));
    assert(!progressContext(@[@0, @1, @(-1), @NO]));
    for (id bad in @[NSNull.null, @"50%", @YES, @NO, @(NAN), @(INFINITY), @(-INFINITY)]) {
        assert(!progressContext(@[bad, @1, @1, @NO]));
        assert(!progressContext(@[@0, bad, @0, @NO]));
        assert(!progressContext(@[@0, @1, bad, @NO]));
    }
}
static void checkPickedWindow(void) {
    CGPoint pos = CGPointMake(0, 0), left = CGPointMake(-500, 0);
    CGSize size = CGSizeMake(400, 300);
    id at = CFBridgingRelease(AXValueCreate(kAXValueCGPointType, &pos));
    id other = CFBridgingRelease(AXValueCreate(kAXValueCGPointType, &left));
    id extent = CFBridgingRelease(AXValueCreate(kAXValueCGSizeType, &size));
    // Only the unabridged static value under the document is eligible for a local quote.
    NSDictionary *row = @{@"AXRole":@"AXStaticText", @"AXValue":@"Total $42.17",
        @"AXPosition":at, @"AXSize":extent};
    NSDictionary *page = @{@"AXRole":@"AXWebArea", @"AXChildren":@[row,
        @{@"AXRole":@"AXStaticText", @"AXDescription":@"Total $9.99", @"AXPosition":at, @"AXSize":extent},
        @{@"AXRole":@"AXStaticText", @"AXValue":@"Total $8.88", @"AXPosition":other, @"AXSize":extent}]};
    NSDictionary *result = scanned(@[page, @{@"AXRole":@"AXGroup", @"AXChildren":@[row, row]}]);
    assert([result[@"document_text"] count] == 1);
    assert([result[@"spans"][[result[@"document_text"][0] integerValue]][@"text"] isEqual:@"Total $42.17"]);
    // Even a same-address child must invalidate the single-document pin.
    NSDictionary *web = @{@"AXRole":@"AXWebArea", @"AXPosition":at, @"AXSize":extent,
        @"AXURL":@"https://fixture.example/", @"AXChildren":@[row]};
    assert([scanned(@[web])[@"page_digest"] length] > 0);
    NSMutableDictionary *outer = [web mutableCopy];
    outer[@"AXChildren"] = @[web];
    NSDictionary *nested = scanned(@[outer]);
    assert([nested[@"document_text"] count] == 1);
    assert([nested[@"page_digest"] isEqual:@""]);
    NSDictionary *front = @{@"AXRole":@"AXWindow", @"AXSubrole":@"AXStandardWindow",
        @"AXPosition":at, @"AXSize":extent, @"AXTitle":@"Wrong window"};
    NSDictionary *picked = @{@"AXRole":@"AXWindow", @"AXSubrole":@"AXStandardWindow",
        @"AXPosition":other, @"AXSize":extent, @"AXTitle":@"Selected window",
        @"AXChildren":@[@{@"AXRole":@"AXStaticText", @"AXPosition":other,
            @"AXSize":extent, @"AXValue":@"Selected body"}]};
    NSMutableArray *windows = [NSMutableArray arrayWithObjects:front, picked, nil];
    currentApp = @{@"AXFocusedWindow":front, @"AXWindows":windows};
    char *raw = rd_ax(getpid(), -500, 0, 400, 300, NULL, false, true);
    assert(raw && strstr(raw, "Selected body") && !strstr(raw, "Wrong window"));
    assert(strstr(raw, "\"scene_signals\":[]"));
    rd_free(raw);
    NSMutableDictionary *peer = [picked mutableCopy];
    peer[@"AXMinimized"] = @NO;
    currentApp = @{@"AXHidden":@NO, @"AXFocusedWindow":front, @"AXWindows":@[peer]};
    raw = rd_ax(getpid(), -500, 0, 400, 300, NULL, true, true);
    assert(raw && strstr(raw, "AXStaticText") && !strstr(raw, "Wrong window"));
    rd_free(raw);
    // Exercise the production total scan with in-process AX attributes only.
    int writes = sets;
    CGPoint origin = CGPointMake(-480, 25);
    CGSize rowSize = CGSizeMake(130, 20);
    NSMutableDictionary *totalRow = [@{@"AXRole":@"AXStaticText", @"AXValue":@"Total: $12.50",
        @"AXPosition":CFBridgingRelease(AXValueCreate(kAXValueCGPointType, &origin)),
        @"AXSize":CFBridgingRelease(AXValueCreate(kAXValueCGSizeType, &rowSize))} mutableCopy];
    peer[@"AXChildren"] = @[totalRow];
    raw = rd_total_ax(getpid(), -500, 0, 400, 300);
    assert(raw && strstr(raw, "\"document_text\":[0]") && strstr(raw, "Total: $12.50"));
    rd_free(raw);
    raw = rd_ax(getpid(), -500, 0, 400, 300, NULL, true, true);
    assert(raw && strstr(raw, "\"document_text\":[]"));
    rd_free(raw);
    for (NSString *role in @[@"AXWebArea", @"AXScrollArea", @"AXTextField", @"AXBusyIndicator"]) {
        peer[@"AXChildren"] = @[@{@"AXRole":role, @"AXChildren":@[totalRow]}];
        assert(!rd_total_ax(getpid(), -500, 0, 400, 300));
    }
    peer[@"AXChildren"] = @[totalRow];
    totalRow[@"AXTitle"] = @"Different value";
    assert(!rd_total_ax(getpid(), -500, 0, 400, 300));
    [totalRow removeObjectForKey:@"AXTitle"];
    totalRow[@"AXSize"] = extent; // Crosses the right and bottom edges.
    assert(!rd_total_ax(getpid(), -500, 0, 400, 300));
    assert(sets == writes);
    peer[@"AXChildren"] = picked[@"AXChildren"];
    // Only a messaging failure at the exact sole AX window is recoverable.
    currentApp = @{@"AXHidden":@NO, @"AXFocusedWindow":peer, @"AXWindows":@[peer]};
    peer[@"error"] = @"hard";
    assert(!rd_click_ax(getpid(), -500, 0, 400, 300, false));
    peer[@"error"] = @"once";
    raw = rd_click_ax(getpid(), -500, 0, 400, 300, false);
    assert(raw && strstr(raw, "\"root_busy\":true") && strstr(raw, "\"title\":\"Selected window\""));
    rd_free(raw);
    raw = rd_click_ax(getpid(), -500, 0, 400, 300, true);
    assert(raw && strstr(raw, "\"root_busy\":false") && strstr(raw, "Selected body"));
    rd_free(raw);
    peer[@"error"] = @"always";
    peer[@"silentMetadata"] = @"AXTitle";
    assert(!rd_click_ax(getpid(), -500, 0, 400, 300, false));
    assert(!rd_click_ax(getpid(), -500, 0, 400, 300, true));
    [peer removeObjectForKey:@"silentMetadata"];
    currentApp = @{@"AXHidden":@NO, @"AXFocusedWindow":peer, @"AXWindows":@[peer, front]};
    assert(!rd_click_ax(getpid(), -500, 0, 400, 300, false));
    [peer removeObjectForKey:@"error"];
    currentApp = @{@"AXHidden":@NO, @"AXFocusedWindow":front, @"AXWindows":@[peer]};
    peer[@"AXChildren"] = @[@{@"AXRole":@"AXButton", @"error":@"always"}];
    raw = rd_click_ax(getpid(), -500, 0, 400, 300, true);
    assert(raw && strstr(raw, "\"changed\":true") && strstr(raw, "\"root_busy\":false"));
    rd_free(raw);
    peer[@"AXChildren"] = @[@{@"AXRole":@"AXButton", @"error":@"once"}.mutableCopy];
    raw = rd_click_ax(getpid(), -500, 0, 400, 300, false);
    assert(raw && strstr(raw, "\"changed\":true") && strstr(raw, "\"root_busy\":false"));
    rd_free(raw);
    raw = rd_click_ax(getpid(), -500, 0, 400, 300, false);
    assert(raw && strstr(raw, "\"changed\":false"));
    rd_free(raw);
    for (NSString *key in @[@"AXHelp", @"AXURL"]) {
        peer[@"AXChildren"] = @[@{@"AXRole":@"AXButton", @"AXTitle":@"Refresh",
            @"AXPosition":other, @"AXSize":extent, @"silent":key}];
        raw = rd_click_ax(getpid(), -500, 0, 400, 300, true);
        assert(raw && strstr(raw, "\"partial\":false") && strstr(raw, "Refresh"));
        rd_free(raw);
    }
    for (NSString *key in @[@"AXChildren", @"AXTitle", @"AXPosition", @"AXHelp", @"AXEnabled", @"AXValue"]) {
        peer[@"AXChildren"] = @[@{@"AXRole":@"AXButton", @"silent":key}];
        raw = rd_click_ax(getpid(), -500, 0, 400, 300, true);
        assert(raw && strstr(raw, "\"partial\":true") && strstr(raw, "\"changed\":false"));
        rd_free(raw);
    }
    for (NSString *role in @[@"AXLink", @"AXWebArea"]) {
        peer[@"AXChildren"] = @[@{@"AXRole":role, @"AXTitle":@"Open", @"silent":@"AXURL"}];
        raw = rd_click_ax(getpid(), -500, 0, 400, 300, true);
        assert(raw && strstr(raw, "\"partial\":true") && strstr(raw, "\"changed\":false"));
        rd_free(raw);
    }
    AXError unsupported = kAXErrorAttributeUnsupported;
    peer[@"AXChildren"] = @[@{@"AXRole":@"AXButton"}, @{@"AXRole":@"AXButton",
        @"AXChildren":CFBridgingRelease(AXValueCreate(kAXValueAXErrorType, &unsupported))}];
    raw = rd_click_ax(getpid(), -500, 0, 400, 300, true);
    assert(raw && strstr(raw, "\"partial\":false"));
    rd_free(raw);
    peer[@"AXChildren"] = picked[@"AXChildren"];
    assert(sets == writes);
    peer[@"AXSheets"] = @[front];
    assert(!rd_ax(getpid(), -500, 0, 400, 300, NULL, true, true));
    [peer removeObjectForKey:@"AXSheets"];
    peer[@"AXMinimized"] = @YES;
    assert(!rd_ax(getpid(), -500, 0, 400, 300, NULL, true, true));
    peer[@"AXMinimized"] = @NO;
    currentApp = @{@"AXHidden":@YES, @"AXWindows":@[peer]};
    assert(!rd_ax(getpid(), -500, 0, 400, 300, NULL, true, true));
    currentApp = @{@"AXHidden":@NO, @"AXWindows":@[peer,front]};
    assert(!rd_ax(getpid(), -500, 0, 400, 300, NULL, true, true));
    // Monitoring uses the focused window even without a picker list.
    currentApp = @{@"AXFocusedWindow":picked};
    raw = rd_ax(getpid(), -500, 0, 400, 300, NULL, true, false);
    assert(raw && strstr(raw, "\"scene_signals\":[{") && strstr(raw, "AXStaticText"));
    rd_free(raw);
    NSDictionary *bar = @{@"AXRole":@"AXProgressIndicator", @"AXPosition":other, @"AXSize":extent,
        @"AXTitle":@"Private title", @"AXMinValue":@0, @"AXMaxValue":@100, @"AXValue":@67};
    NSMutableDictionary *window = [picked mutableCopy];
    NSMutableDictionary *unknown = [bar mutableCopy];
    [unknown removeObjectForKey:@"AXValue"];
    window[@"AXChildren"] = @[unknown, bar, bar, bar, bar];
    currentApp = @{@"AXFocusedWindow":window};
    int before = batches;
    raw = rd_ax(getpid(), -500, 0, 400, 300, NULL, false, false);
    assert(raw && batches - before == 6 && strstr(raw, "\"scene_signals\":[]"));
    rd_free(raw);
    before = batches;
    raw = rd_ax(getpid(), -500, 0, 400, 300, NULL, true, false);
    assert(raw && batches - before == 6 + 4);
    NSDictionary *scan = [NSJSONSerialization JSONObjectWithData:[NSData dataWithBytes:raw length:strlen(raw)]
                                                         options:0 error:nil];
    rd_free(raw);
    NSArray *signals = scan[@"scene_signals"];
    assert(signals.count == 5 && ![scan[@"targets"] count]);
    assert(!signals[0][@"context"]);
    for (int i = 1; i < 4; i++) {
        assert([signals[i][@"context"] isEqual:@"progress:50"]);
        assert([signals[i][@"label"] isEqual:@""]);
    }
    assert(!signals[4][@"context"]);
    currentApp = @{@"AXFocusedWindow":front, @"AXWindows":windows};
    // The app was enabled earlier. A newly selected window still needs
    // its own readiness check, without looking at the focused window.
    NSMutableDictionary *loading = [@{@"AXRole":@"AXWebArea", @"loading":@2, @"AXPosition":other,
        @"AXSize":extent, @"AXChildren":@[
            @{@"AXRole":@"AXStaticText", @"AXPosition":other, @"AXSize":extent, @"AXValue":@"Late checkpoint"},
            @{@"AXRole":@"AXTextArea", @"AXPosition":other, @"AXSize":extent, @"AXValue":@""}
        ]} mutableCopy];
    NSMutableDictionary *lateWindow = [picked mutableCopy];
    lateWindow[@"AXChildren"] = @[
        @{@"AXRole":@"AXButton", @"AXPosition":other, @"AXSize":extent, @"AXTitle":@"Zoom"}, loading
    ];
    windows[1] = lateWindow;
    int priorSets = sets;
    raw = rd_ax(getpid(), -500, 0, 400, 300, NULL, false, true);
    assert(raw && strstr(raw, "Late checkpoint") && strstr(raw, "AXTextArea") && !strstr(raw, "Wrong window"));
    assert(sets == priorSets);
    rd_free(raw);
    windows[1] = picked;
    [windows addObject:picked];
    assert(!rd_ax(getpid(), -500, 0, 400, 300, NULL, false, true));
    [windows removeLastObject];
    [windows removeLastObject];
    assert(!rd_ax(getpid(), -500, 0, 400, 300, NULL, false, true));
    assert(!rd_ax(getpid(), 10, 0, 400, 300, NULL, false, true)); // Close overlap is not enough.
}
static NSDictionary *iconScan(void) {
    char *raw = rd_icon_ax(getpid(), 0, 0, 400, 300);
    assert(raw);
    NSDictionary *tree = [NSJSONSerialization JSONObjectWithData:[NSData dataWithBytes:raw length:strlen(raw)]
                                                         options:0 error:nil];
    rd_free(raw);
    return tree;
}
static void checkIcons(void) {
    NSDictionary *label = @{@"AXRole":@"AXStaticText", @"AXTitle":@"Downloads"};
    NSDictionary *button = @{@"AXRole":@"AXButton", @"AXEnabled":@YES, @"actions":@[@"AXPress"]};
    NSDictionary *image = @{@"AXRole":@"AXImage", @"AXEnabled":@YES, @"actions":@[@"AXPress"]};
    NSDictionary *ordinary = scanned(@[label, button, image, @{@"AXRole":@"AXImage"},
        @{@"AXRole":@"AXButton", @"AXEnabled":@NO, @"actions":@[@"AXPress"]},
        @{@"AXRole":@"AXSwitch", @"AXTitle":@"Named switch"}, @{@"AXRole":@"AXGroup"}]);
    assert([ordinary[@"icon_evidence"] count] == 0);
    NSDictionary *tree = iconScan();
    assert(![tree[@"partial"] boolValue] && ![tree[@"changed"] boolValue]);
    assert([tree[@"targets"] count] == 1 && [tree[@"spans"] count] == 1);
    NSArray *items = tree[@"icon_evidence"];
    assert(items.count == 7 && [items[0][@"context"] isEqual:items[2][@"context"]]);
    assert([items[1][@"role"] isEqual:@"AXButton"] && [items[2][@"role"] isEqual:@"AXImage"]);
    for (NSDictionary *item in items) assert(!item[@"label"] && !item[@"id"]);
    for (NSUInteger i = 3; i < items.count; i++) {
        assert([items[i][@"role"] isEqual:@"blocker"] && [items[i] count] == 3);
        assert([items[i][@"context"] isEqual:items[0][@"context"]]);
    }
    NSMutableArray *dense = [NSMutableArray new];
    for (int i = 0; i < 513; i++) [dense addObject:@{@"AXRole":@"AXGroup"}];
    scanned(dense);
    NSDictionary *capped = iconScan();
    assert([capped[@"partial"] boolValue] && [capped[@"icon_evidence"] count] == 512);
    scanned(@[button, @{@"AXRole":@"AXImage", @"actionError":@YES}]);
    assert([iconScan()[@"partial"] boolValue]);
    scanned(@[button, @{@"AXRole":@"AXButton", @"silent":@"AXTitle"}]);
    assert([iconScan()[@"changed"] boolValue]);
}
static void checkScanLimits(void) {
    accessibilityGranted = true;
    checkTextAreaReadback();
    checkIcons();
    checkProgress();
    checkPickedWindow();
    NSMutableArray *items = [NSMutableArray array];
    for (int i = 0; i < 300; i++) [items addObject:@{@"AXRole": @"AXButton", @"AXTitle": @"Row"}];
    NSDictionary *many = scanned(items);
    assert([many[@"many_controls"] boolValue] && ![many[@"partial"] boolValue]);
    assert([many[@"targets"] count] == 240 && [many[@"spans"] count] == 60);
    for (int i = 0; i < 900; i++) [items addObject:@{@"AXRole": @"AXStaticText", @"AXTitle": @"Text"}];
    assert(![scanned(items)[@"partial"] boolValue]); // Dense pages up to 2400 spans stay complete.
    for (int i = 0; i < 1600; i++) [items addObject:@{@"AXRole": @"AXStaticText", @"AXTitle": @"Text"}];
    assert([scanned(items)[@"partial"] boolValue]); // Text was dropped past the 2400-span cap.
    // Static text can be readable even when there is no clickable control
    // and the fixture denies screen capture.
    NSDictionary *text = scanned(@[@{@"AXRole": @"AXStaticText", @"AXTitle": @"Visible checkpoint"}]);
    assert(!CGPreflightScreenCaptureAccess() && ![text[@"partial"] boolValue]);
    assert([text[@"targets"] count] == 0 && [text[@"spans"] count] == 1);
    assert([text[@"spans"][0][@"text"] isEqual:@"Visible checkpoint"]);
    NSDictionary *few = scanned(@[@{@"AXRole": @"AXButton", @"AXTitle": @"Go"}]);
    assert(![few[@"many_controls"] boolValue] && ![few[@"partial"] boolValue]);
    for (NSArray *pair in @[@[@"AXCheckBox", @"AXSwitch"], @[@"AXRadioButton", @"AXTabButton"]]) {
        NSDictionary *specific = scanned(@[@{@"AXRole": pair[0], @"AXSubrole": pair[1], @"AXTitle": @"Review"}]);
        assert([specific[@"targets"][0][@"role"] isEqual:pair[1]]);
        NSDictionary *ordinary = scanned(@[@{@"AXRole": pair[0], @"AXTitle": @"Review"}]);
        assert([ordinary[@"targets"][0][@"role"] isEqual:pair[0]]);
    }
    accessibilityGranted = false;
}
static void checkTypingField(void) {
    id old = @"old", next = @"next";
    CGRect box = CGRectMake(100, 100, 200, 30);
    CGPoint inside = CGPointMake(150, 110), outside = CGPointMake(150, 400);
    setFocusMarks(old, nil);
    assert(!fieldAccepts(old, box, outside)); // It was focused before the click.
    assert(fieldAccepts(next, box, outside)); // The click moved focus to it.
    setFocusMarks(old, nil);
    assert(fieldAccepts(old, box, inside));
    assert(fieldAccepts(old, box, outside)); // The verified field can grow or move.
    setFocusMarks(old, nil);
    assert(fieldAccepts(old, CGRectMake(0, 0, 1, 1), outside)); // Hidden editor field.
}

// Synthetic toolbar with a separate Search field. The runtime separately
// refuses a checkpoint whenever the scan exposes an editable field.
static void checkFinderToolbar(void) {
    CGPoint pos = CGPointMake(20, 12);
    CGSize size = CGSizeMake(30, 24);
    NSMutableDictionary *toolbar = [@{@"AXRole": @"AXToolbar", @"AXParent": @{@"AXRole": @"AXWindow"}} mutableCopy];
    NSMutableDictionary *group = [@{@"AXRole": @"AXGroup", @"AXParent": toolbar} mutableCopy];
    NSDictionary *search = @{@"AXRole": @"AXTextField", @"AXSubrole": @"AXSearchField"};
    NSDictionary *peer = @{@"AXRole": @"AXButton", @"AXDescription": @"Go Forward", @"AXEnabled": @NO};
    fixtureHit = @{@"AXRole": @"AXButton", @"AXDescription": @"Go Back", @"AXEnabled": @YES,
                   @"AXParent": group, @"AXPosition": CFBridgingRelease(AXValueCreate(kAXValueCGPointType, &pos)),
                   @"AXSize": CFBridgingRelease(AXValueCreate(kAXValueCGSizeType, &size))};
    toolbar[@"AXChildren"] = @[group, search];
    group[@"AXChildren"] = @[fixtureHit, peer];
    assert(rd_gesture_target(42, "AXButton", "Go Back", 20, 12, 30, 24, true));
    toolbar[@"AXRole"] = @"AXGroup";
    assert(!rd_gesture_target(42, "AXButton", "Go Back", 20, 12, 30, 24, true));
    toolbar[@"AXRole"] = @"AXToolbar";
    group[@"AXChildren"] = @[fixtureHit, peer, search];
    assert(!rd_gesture_target(42, "AXButton", "Go Back", 20, 12, 30, 24, true));
    [group removeAllObjects];
    [toolbar removeAllObjects];
    fixtureHit = nil;
}

int main(void) {
    @autoreleasepool {
        NSArray *peer = readAttributes((__bridge AXUIElementRef)@{
            @"AXRole": @"AXButton", @"AXDescription": @"Go Back", @"AXEnabled": @NO
        });
        assert(finderHistoryPair(@"Forward", peer));
        assert(!finderHistoryPair(@"Back", peer));
        assert(!finderHistoryPair(@"Forward", nil));
        NSMutableArray *enabled = [peer mutableCopy];
        enabled[7] = @YES;
        assert(!finderHistoryPair(@"Forward", enabled));
        checkFinderToolbar();
        checkMovement();
        alarm(20);
        checkWindows();
        checkSuggestions();
        checkEncoding();
        checkVisualDigest();
        checkTreeRequest();
        checkScanLimits();
        checkTypingField();
        pid_t target = getpid() + 1, other = getpid() + 2;
        assert(floatingPanelNeedsProof(NSFloatingWindowLevel, other, target));
        assert(!floatingPanelNeedsProof(NSNormalWindowLevel, other, target));
        assert(!floatingPanelNeedsProof(NSFloatingWindowLevel, target, target));
        assert(!floatingPanelNeedsProof(NSFloatingWindowLevel, getpid(), target));
        assert(!floatingPanelNeedsProof(NSFloatingWindowLevel, 0, target));
        CGRect display = CGRectMake(0, 0, 3840, 1080);
        NSString *dock = @"com.apple.dock", *path = @"/System/Library/CoreServices/Dock.app";
        assert(requiresSystemHitTest(20, display, display, dock, path));
        assert(!requiresSystemHitTest(20, CGRectInset(display, 1, 0), display, dock, path));
        assert(!requiresSystemHitTest(20, display, display, dock, @"/tmp/Dock.app"));
        assert(!requiresSystemHitTest(20, display, display, @"other", path));
        assert(!requiresSystemHitTest(21, display, display, dock, path));
        assert(!requiresSystemHitTest(20, CGRectZero, CGRectZero, dock, path));
        NSString *nc = @"com.apple.notificationcenterui";
        NSString *ncPath = @"/System/Library/CoreServices/NotificationCenter.app";
        assert(requiresSystemHitTest(21, display, display, nc, ncPath));
        assert(requiresSystemHitTest(23, display, display, nc, ncPath));
        assert(!requiresSystemHitTest(23, CGRectInset(display, 1, 0), display, nc, ncPath));
        assert(!requiresSystemHitTest(23, display, display, nc, @"/tmp/NotificationCenter.app"));
        assert(!requiresSystemHitTest(23, display, display, @"other", ncPath));
        assert(!requiresSystemHitTest(22, display, display, nc, ncPath));
        rd_listen(pauseTask);
        assert(!created && !rd_drive_ready() && !(rd_permissions() & 22));
        inputGranted = failCreate = true;
        rd_listen(pauseTask);
        assert(created == 1 && !rd_drive_ready() && (rd_permissions() & 22) == 16);
        failCreate = false;
        attachAndLose(false, false);
        accessibilityGranted = true;
        attachAndLose(true, true);
        attachAndLose(true, false);
        attachAndLose(false, false);
        assert(created == 5 && pauses == 5);
        puts("Native window, scan, focus and simulated listener checks passed.");
    }
    return 0;
}
