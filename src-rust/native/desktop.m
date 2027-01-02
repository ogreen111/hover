#import <AVFoundation/AVFoundation.h>
#import <AppKit/AppKit.h>
#import <AudioToolbox/AudioToolbox.h>
#import <CommonCrypto/CommonDigest.h>
#import <CoreAudio/CoreAudio.h>
#import <QuartzCore/QuartzCore.h>
#import <ApplicationServices/ApplicationServices.h>
#import <ScreenCaptureKit/ScreenCaptureKit.h>
#import <VideoToolbox/VideoToolbox.h>
#import "vision-words.h"
#import <libproc.h>
#import <os/lock.h>
#import <signal.h>
#import <stdatomic.h>
#import <unistd.h>
#import "system-plane.h"

static void onMain(void (^action)(void)){
    if(NSThread.isMainThread) action(); else dispatch_sync(dispatch_get_main_queue(), action);
}
void rd_startup_alert(const char *message, size_t length) {
    onMain(^{
        NSAlert *alert = [NSAlert new];
        alert.alertStyle = NSAlertStyleCritical;
        alert.messageText = @"Hover could not start";
        alert.informativeText = [[NSString alloc] initWithBytes:message length:length encoding:NSUTF8StringEncoding];
        [alert addButtonWithTitle:@"Quit"];
        [NSApp activate];
        [alert runModal];
    });
}
static __weak NSWindow *hoverWidget;
static _Atomic NSInteger overlayWindowNumber = 0;
static _Atomic pid_t lastExternalApp = 0;
// Only configure Hover's controls. The cursor overlay has separate focus rules.
static void configureWidget(NSWindow *window) {
    window.hidesOnDeactivate = NO;
    window.level = MAX(window.level, NSFloatingWindowLevel);
    window.collectionBehavior = NSWindowCollectionBehaviorCanJoinAllSpaces |
                                NSWindowCollectionBehaviorFullScreenAuxiliary |
                                NSWindowCollectionBehaviorIgnoresCycle;
}
bool rd_widget_can_hide(void *handle) {
    NSWindow *window = (__bridge NSWindow *)handle;
    __block bool result = false;
    onMain(^{
        result = NSApp.active && window.keyWindow && window.visible && window.onActiveSpace &&
                 !window.miniaturized && (window.occlusionState & NSWindowOcclusionStateVisible);
    });
    return result;
}
void rd_reveal_widget(void *handle, bool focus) {
    NSWindow *window = (__bridge NSWindow *)handle;
    onMain(^{
        configureWidget(window);
        if (focus) {
            [NSApp activate];
            [window makeKeyAndOrderFront:nil];
        }
        [window orderFrontRegardless];
    });
}
void rd_track_external_apps(void) {
    onMain(^{
        static dispatch_once_t once;
        dispatch_once(&once, ^{
            NSWorkspace *workspace = NSWorkspace.sharedWorkspace;
            pid_t active = workspace.frontmostApplication.processIdentifier;
            if (active > 0 && active != getpid()) atomic_store(&lastExternalApp, active);
            [workspace.notificationCenter addObserverForName:NSWorkspaceDidActivateApplicationNotification
                                                     object:nil queue:NSOperationQueue.mainQueue
                                                 usingBlock:^(NSNotification *note) {
                NSRunningApplication *app = note.userInfo[NSWorkspaceApplicationKey];
                if (app.processIdentifier > 0 && app.processIdentifier != getpid())
                    atomic_store(&lastExternalApp, app.processIdentifier);
            }];
        });
    });
}
void rd_track_widget(void *handle) {
    NSWindow *window = (__bridge NSWindow *)handle;
    onMain(^{
        hoverWidget = window;
        configureWidget(window);
        rd_track_external_apps();
    });
}
void rd_track_overlay(void *handle) {
    NSWindow *window = (__bridge NSWindow *)handle;
    onMain(^{ atomic_store(&overlayWindowNumber, window ? window.windowNumber : 0); });
}
bool rd_widget_active(void *handle) {
    NSWindow *window = (__bridge NSWindow *)handle;
    __block bool active = false;
    onMain(^{ active = NSApp.active && window.keyWindow; });
    return active;
}

void rd_dock_control(const unsigned char *data,size_t size,bool visible) {
    // This data lives in the binary. Cache both images for the app's lifetime.
    onMain(^{
        static NSImage *idle, *active;
        if (!idle) {
            idle = NSApp.applicationIconImage;
            active = [[NSImage alloc] initWithData:[NSData dataWithBytes:data length:size]];
        }
        NSImage *next = visible ? active : idle;
        if (next && NSApp.applicationIconImage != next) NSApp.applicationIconImage = next;
    });
}
void rd_move_widget(void *handle, double dx, double dy, double *position){
    NSWindow *window=(__bridge NSWindow *)handle;
    onMain(^{
        NSPoint pointer=NSEvent.mouseLocation;
        NSScreen *screen=window.screen ?: NSScreen.mainScreen;
        for (NSScreen *candidate in NSScreen.screens) {
            if (NSPointInRect(pointer, candidate.frame)) {
                screen = candidate;
                break;
            }
        }
        NSRect area=screen.visibleFrame, frame=window.frame;
        double left=MAX(NSMinX(area),MIN(pointer.x-dx,NSMaxX(area)-NSWidth(frame)));
        double top=MAX(NSMinY(area)+NSHeight(frame),MIN(pointer.y+dy,NSMaxY(area)));
        [window setFrameTopLeftPoint:NSMakePoint(round(left),round(top))];
        position[0]=NSMidX(window.frame);
        position[1]=NSMaxY(window.frame);
    });
}


// WebKit can blur its own content, but the desktop belongs to the window
// server. Only put material behind the pill. The area around the mark stays clear.
void rd_widget_layout(void *handle, double width, double height, bool anchor, bool pill, bool small, bool resting, bool pinned, double savedX, double savedY) {
    NSWindow *window = (__bridge NSWindow *)handle;
    void (^layout)(void) = ^{
        NSScreen *screen = window.screen ?: NSScreen.mainScreen;
        if (anchor) {
            NSPoint mouse = NSEvent.mouseLocation;
            for (NSScreen *candidate in NSScreen.screens) {
                if (NSPointInRect(mouse, candidate.frame)) {
                    screen = candidate;
                    break;
                }
            }
        }
        BOOL usePin = NO;
        if (pinned) {
            NSPoint pinPoint = NSMakePoint(savedX, savedY - 1);
            if (anchor) {
                // On explicit summon, reuse the saved pin only if it sits on
                // the cursor's current display; otherwise anchor where the user is.
                if (NSPointInRect(pinPoint, screen.visibleFrame)) {
                    usePin = YES;
                }
            } else {
                for (NSScreen *candidate in NSScreen.screens) {
                    if (NSPointInRect(pinPoint, candidate.visibleFrame) ||
                        NSPointInRect(pinPoint, candidate.frame)) {
                        screen = candidate;
                        usePin = YES;
                        break;
                    }
                }
            }
        }
        NSRect area = screen.visibleFrame;
        double center = usePin ? savedX : anchor ? NSMidX(area) : NSMidX(window.frame);
        double top = usePin ? savedY : anchor ? NSMaxY(area) - 5 : NSMaxY(window.frame);
        double x = MAX(NSMinX(area), MIN(round(center - width / 2), NSMaxX(area) - width));
        double y = MAX(NSMinY(area), MIN(top, NSMaxY(area)) - height);
        NSRect next = NSMakeRect(x, y, width, height);
        if (!NSEqualRects(next, window.frame))
            [window setFrame:next display:NO animate:NO];
        NSView *content = window.contentView;
        NSVisualEffectView *effect = nil;
        for (NSView *child in content.subviews) {
            if ([child.identifier isEqualToString:@"ReflexDeskBarGlass"]) {
                effect = (NSVisualEffectView *)child;
                break;
            }
        }
        if (!effect) {
            effect = [[NSVisualEffectView alloc] initWithFrame:NSZeroRect];
            effect.identifier = @"ReflexDeskBarGlass";
            effect.blendingMode = NSVisualEffectBlendingModeBehindWindow;
            effect.material = NSVisualEffectMaterialMenu;
            effect.appearance = [NSAppearance appearanceNamed:NSAppearanceNameVibrantLight];
            effect.state = NSVisualEffectStateActive;
            effect.alphaValue = 0.88;
            effect.wantsLayer = YES;
            effect.layer.masksToBounds = YES;
            [content addSubview:effect positioned:NSWindowBelow relativeTo:nil];
        }
        // Inset values match the transparent shadow gutter of the HTML.
        const CGFloat h = pill ? 32 : height - 6;
        NSRect effFrame = NSMakeRect(3, content.isFlipped ? height - 3 - h : 3, width - 6, h);
        if (!NSEqualRects(effect.frame, effFrame))
            effect.frame = effFrame;
        CGFloat radius = MIN(23, h / 2);
        if (effect.layer.cornerRadius != radius)
            effect.layer.cornerRadius = radius;
        NSAppearanceName targetAppName = resting ? NSAppearanceNameVibrantDark : NSAppearanceNameVibrantLight;
        if (![effect.appearance.name isEqualToString:targetAppName])
            effect.appearance = [NSAppearance appearanceNamed:targetAppName];
        CGFloat targetAlpha = resting ? 0.72 : 0.88;
        if (fabs(effect.alphaValue - targetAlpha) > 0.001)
            effect.alphaValue = targetAlpha;
        if (effect.hidden != small)
            effect.hidden = small;
    };
    if (NSThread.isMainThread) layout();
    else dispatch_sync(dispatch_get_main_queue(), layout);
}
// A page can publish half of an emoji or a coordinate that is not a number.
// One bad label must not discard every other control in the window.
static id jsonSafe(id value) {
    if ([value isKindOfClass:NSString.class]) {
        if ([value dataUsingEncoding:NSUTF8StringEncoding]) return value;
        NSMutableString *text = [NSMutableString stringWithCapacity:[value length]];
        for (NSUInteger i = 0; i < [value length]; i++) {
            unichar c = [value characterAtIndex:i];
            if (CFStringIsSurrogateHighCharacter(c) && i + 1 < [value length] &&
                CFStringIsSurrogateLowCharacter([value characterAtIndex:i + 1])) {
                [text appendString:[value substringWithRange:NSMakeRange(i++, 2)]];
            } else {
                if (CFStringIsSurrogateHighCharacter(c) || CFStringIsSurrogateLowCharacter(c)) c = 0xfffd;
                [text appendString:[NSString stringWithCharacters:&c length:1]];
            }
        }
        return text;
    }
    if ([value isKindOfClass:NSNumber.class])
        return isfinite([value doubleValue]) ? value : @0;
    if ([value isKindOfClass:NSArray.class]) {
        NSMutableArray *items = [NSMutableArray arrayWithCapacity:[value count]];
        for (id item in value) [items addObject:jsonSafe(item)];
        return items;
    }
    if ([value isKindOfClass:NSDictionary.class]) {
        NSMutableDictionary *fields = [NSMutableDictionary dictionaryWithCapacity:[value count]];
        for (NSString *key in value) fields[key] = jsonSafe(value[key]);
        return fields;
    }
    return value;
}
static char *encoded(id object) {
    NSData *bytes = [NSJSONSerialization isValidJSONObject:object]
        ? [NSJSONSerialization dataWithJSONObject:object options:0 error:nil] : nil;
    if (!bytes) {
        object = jsonSafe(object);
        if ([NSJSONSerialization isValidJSONObject:object])
            bytes = [NSJSONSerialization dataWithJSONObject:object options:0 error:nil];
    }
    if (!bytes)
        return NULL;
    char *p = malloc(bytes.length + 1);
    if (!p)
        return NULL;
    memcpy(p, bytes.bytes, bytes.length);
    p[bytes.length] = 0;
    return p;
}
void rd_free(char *p) { free(p); }
// Fixed synthetic pixels only. No window, display selection or capture.
char *rd_self_vision_probe(void) {
    @autoreleasepool {
        NSBitmapImageRep *bitmap = [[NSBitmapImageRep alloc]
            initWithBitmapDataPlanes:NULL pixelsWide:960 pixelsHigh:600
            bitsPerSample:8 samplesPerPixel:4 hasAlpha:YES isPlanar:NO
            colorSpaceName:NSDeviceRGBColorSpace bytesPerRow:0 bitsPerPixel:0];
        if (!bitmap) return NULL;
        NSGraphicsContext *context = [NSGraphicsContext graphicsContextWithBitmapImageRep:bitmap];
        if (!context) return NULL;
        [NSGraphicsContext saveGraphicsState];
        NSGraphicsContext.currentContext = context;
        [NSColor.whiteColor setFill];
        NSRectFill(NSMakeRect(0, 0, 960, 600));
        [[NSColor colorWithDeviceRed:0 green:0 blue:1 alpha:1] setFill];
        NSRectFill(NSMakeRect(760, 260, 80, 80));
        [@"River Road" drawAtPoint:NSMakePoint(80, 400) withAttributes:@{
            NSFontAttributeName: [NSFont boldSystemFontOfSize:56],
            NSForegroundColorAttributeName: NSColor.blackColor
        }];
        [NSGraphicsContext restoreGraphicsState];
        CGImageRef image = bitmap.CGImage;
        if (!image) return NULL;
        NSArray *words = visionWords(image, 0, 0, 960, 600);
        if (!words) return NULL;
        NSColor *patch = [[bitmap colorAtX:800 y:300] colorUsingColorSpace:NSColorSpace.deviceRGBColorSpace];
        BOOL blue = patch && patch.blueComponent > .9 && patch.greenComponent < .1 && patch.redComponent < .1;

        // Fixed positive, two squares, outline and clipped square.
        // Use a fresh bitmap per case so cached CGImages cannot repeat a prior case.
        NSMutableArray *samples = [NSMutableArray new];
        NSDictionary *style = @{NSFontAttributeName:[NSFont boldSystemFontOfSize:20],
                                NSForegroundColorAttributeName:NSColor.blackColor};
        NSSize size = [@"Layers" sizeWithAttributes:style];
        for (int i = 0; i < 4; i++) {
            NSBitmapImageRep *canvas = [[NSBitmapImageRep alloc]
                initWithBitmapDataPlanes:NULL pixelsWide:960 pixelsHigh:600
                bitsPerSample:8 samplesPerPixel:4 hasAlpha:YES isPlanar:NO
                colorSpaceName:NSDeviceRGBColorSpace bytesPerRow:0 bitsPerPixel:0];
            if (!canvas) return NULL;
            NSGraphicsContext *drawing = [NSGraphicsContext graphicsContextWithBitmapImageRep:canvas];
            if (!drawing) return NULL;
            [NSGraphicsContext saveGraphicsState];
            NSGraphicsContext.currentContext = drawing;
            [NSColor.whiteColor setFill];
            NSRectFill(NSMakeRect(0, 0, 960, 600));
            CGFloat x = i == 3 ? 820 : 80;
            [@"Layers" drawAtPoint:NSMakePoint(x, 400-size.height/2) withAttributes:style];
            [NSColor.blackColor setFill];
            NSRect square = NSMakeRect(x+120, 386, 28, 28);
            if (i == 2) NSFrameRect(square);
            else NSRectFill(square);
            if (i == 1) NSRectFill(NSMakeRect(x+85, 386, 28, 28));
            [NSGraphicsContext restoreGraphicsState];
            // A blank distractor must not count as a successful rejection.
            BOOL (^dark)(NSInteger) = ^BOOL(NSInteger column) {
                NSColor *pixel = [[canvas colorAtX:column y:200] colorUsingColorSpace:NSColorSpace.deviceRGBColorSpace];
                return pixel && pixel.redComponent < .1;
            };
            if (!dark(x+120) || dark(x+134) != (i != 2) || dark(x+99) != (i == 1) ||
                (i == 3 && !dark(959))) return NULL;
            CGImageRef sample = canvas.CGImage;
            if (!sample) return NULL;
            NSArray *result = pointWords(sample, CGRectMake(0, 0, 960, 600), YES);
            if (!result) return NULL;
            [samples addObject:result];
        }

        // Keep the OCR pair separate from the fixed fractional-box checks.
        enum { VisionPlus, LowLight, LowDark, TooLow, Erased, FlatGray, Gradient, Above, VisionMinus };
        NSArray *plus = nil;
        NSMutableArray *checks = [NSMutableArray new];
        for (int i = VisionPlus; i <= VisionMinus; i++) {
            NSBitmapImageRep *canvas = [[NSBitmapImageRep alloc]
                initWithBitmapDataPlanes:NULL pixelsWide:360 pixelsHigh:360
                bitsPerSample:8 samplesPerPixel:4 hasAlpha:YES isPlanar:NO
                colorSpaceName:NSDeviceRGBColorSpace bytesPerRow:0 bitsPerPixel:0];
            if (!canvas) return NULL;
            NSGraphicsContext *drawing = [NSGraphicsContext graphicsContextWithBitmapImageRep:canvas];
            if (!drawing) return NULL;
            NSColor *fg = i == LowDark ? NSColor.whiteColor : NSColor.blackColor;
            NSColor *bg = i == LowDark ? NSColor.blackColor : NSColor.whiteColor;
            int x = i == Above ? 180 : 276, y = i == Above ? 276 : 180;
            [NSGraphicsContext saveGraphicsState];
            NSGraphicsContext.currentContext = drawing;
            [bg setFill];
            NSRectFill(NSMakeRect(0, 0, 360, 360));
            [@"Layers" drawAtPoint:NSMakePoint(180-size.width/2, 180-size.height/2) withAttributes:@{
                NSFontAttributeName:style[NSFontAttributeName], NSForegroundColorAttributeName:fg
            }];
            [fg set];
            NSBezierPath *circle = [NSBezierPath bezierPathWithOvalInRect:NSMakeRect(x-13, y-13, 26, 26)];
            circle.lineWidth = 2;
            [circle stroke];
            NSRectFill(NSMakeRect(x-7, y-1, 14, 2));
            if (i != VisionMinus) NSRectFill(NSMakeRect(x-1, y-7, 2, 14));
            [NSGraphicsContext restoreGraphicsState];
            CGImageRef sample = canvas.CGImage;
            if (!sample) return NULL;
            if (i == VisionPlus || i == VisionMinus) {
                NSArray *result = pointWords(sample, CGRectMake(0, 0, 360, 360), PlusRight);
                if (!result) return NULL;
                if (i == VisionPlus) {
                    plus = result;
                    continue;
                }
                BOOL layers = NO, unmarked = YES;
                for (NSArray *pair in result) {
                    if (pair[1] != NSNull.null) unmarked = NO;
                    layers |= [pair[0][@"label"] isEqual:@"Layers"] && [pair[0][@"context"] isEqual:@""];
                }
                // Require ink from both the ring and the minus, with a gap between.
                NSColorSpace *rgb = NSColorSpace.deviceRGBColorSpace;
                NSColor *ring = [[canvas colorAtX:x-13 y:180] colorUsingColorSpace:rgb];
                NSColor *bar = [[canvas colorAtX:x y:180] colorUsingColorSpace:rgb];
                NSColor *gap = [[canvas colorAtX:x y:175] colorUsingColorSpace:rgb];
                BOOL rejected = layers && unmarked && ring && bar && gap &&
                    ring.redComponent < .1 && bar.redComponent < .1 && gap.redComponent > .9;
                [checks addObject:@(rejected)];
                continue;
            }
            NSMutableData *gray = [NSMutableData dataWithLength:360*360];
            CGColorSpaceRef space = CGColorSpaceCreateDeviceGray();
            CGContextRef ctx = CGBitmapContextCreate(gray.mutableBytes, 360, 360, 8, 360, space,
                                                     (CGBitmapInfo)kCGImageAlphaNone);
            CGColorSpaceRelease(space);
            if (!ctx) return NULL;
            CGContextDrawImage(ctx, CGRectMake(0, 0, 360, 360), sample);
            CGContextRelease(ctx);
            uint8_t *pixels = gray.mutableBytes;
            CGRect label = CGRectMake(180-size.width/2, 169, size.width, 22);
            uint8_t mode = i == Above ? PlusAbove : PlusRight;
            CGRect expected = CGRectMake(x-14, 360-y-14, 28, 28);
            if (i == Erased || i == FlatGray || i == Gradient) {
                // Changing any pixel in the symbol strip could reject the shape before checking label ink.
                for (int row = floor(CGRectGetMinY(label)); row < ceil(CGRectGetMaxY(label)); row++)
                    for (int col = floor(CGRectGetMinX(label)); col < ceil(CGRectGetMaxX(label)); col++)
                        if (i == Erased || pixels[row*360+col] == pixels[0])
                            pixels[row*360+col] = i == Erased ? pixels[0] : i == FlatGray ? 128 : col;
            }
            // Prove the centered shape still matches on this exact bitmap.
            if (!CGRectEqualToRect(circledPlus(pixels, 360, 360, label, mode), expected)) return NULL;
            CGRect shifted = i == Above ? CGRectOffset(label, 4.5, 0) :
                CGRectOffset(label, 0, i == TooLow ? 5 : 4.5);
            CGRect mark = circledPlus(pixels, 360, 360, shifted, mode);
            BOOL passed = (i == LowLight || i == LowDark) ?
                CGRectEqualToRect(mark, expected) : CGRectIsEmpty(mark);
            [checks addObject:@(passed)];
        }
        return encoded(@[words, @(blue), samples, plus, checks]);
    }
}

char *rd_region(void) {
    @autoreleasepool {
        return encoded(@[NSLocale.currentLocale.regionCode ?: @""]);
    }
}
bool rd_login_browser(const char *url) {
    @autoreleasepool {
        NSURL *target = [NSURL URLWithString:[NSString stringWithUTF8String:url]];
        return target && [NSWorkspace.sharedWorkspace openURL:target];
    }
}
static NSArray *visibleWindows(void) {
    return CFBridgingRelease(CGWindowListCopyWindowInfo(
        kCGWindowListOptionOnScreenOnly | kCGWindowListExcludeDesktopElements, kCGNullWindowID));
}
static CGRect windowRect(NSDictionary *d) {
    CGRect r = CGRectZero;
    CGRectMakeWithDictionaryRepresentation((__bridge CFDictionaryRef)d[(id)kCGWindowBounds], &r);
    return r;
}
static NSDictionary *windowInfo(NSDictionary *d) {
        pid_t pid = [d[(id)kCGWindowOwnerPID] intValue];
        if (pid == getpid() || [d[(id)kCGWindowLayer] intValue] != 0 ||
            [d[(id)kCGWindowAlpha] doubleValue] < 0.05)
            return nil;
        CGRect r = windowRect(d);
        if (r.size.width < 95 || r.size.height < 50)
            return nil;
        NSString *owner = d[(id)kCGWindowOwnerName] ?: @"";
        if ([@[ @"Dock", @"Window Server", @"WindowManager", @"Control Center" ] containsObject:owner])
            return nil;
        return @{
            @"id" : d[(id)kCGWindowNumber],
            @"pid" : @(pid),
            @"app" : owner,
            @"title" : d[(id)kCGWindowName] ?: @"",
            @"bounds" : box(r)
        };
}
typedef struct {
    uint32_t count;
    CGDirectDisplayID ids[32];
    CGRect bounds[32];
} RDDisplaySnapshot;
static RDDisplaySnapshot captureDisplays(void) {
    RDDisplaySnapshot snap = {0};
    if (CGGetActiveDisplayList(32, snap.ids, &snap.count) != kCGErrorSuccess) {
        snap.count = 0;
        return snap;
    }
    for (uint32_t i = 0; i < snap.count; i++)
        snap.bounds[i] = CGDisplayBounds(snap.ids[i]);
    return snap;
}
static CGDirectDisplayID displayForRectCached(CGRect window, const RDDisplaySnapshot *snap) {
    CGFloat largest = 0;
    CGDirectDisplayID best = 0;
    for (uint32_t i = 0; i < snap->count; i++) {
        CGRect part = CGRectIntersection(window, snap->bounds[i]);
        if (CGRectIsEmpty(part)) continue;
        CGFloat area = CGRectGetWidth(part) * CGRectGetHeight(part);
        if (area > largest) {
            largest = area;
            best = snap->ids[i];
        }
    }
    return best;
}
static CGDirectDisplayID displayForRect(CGRect window) {
    RDDisplaySnapshot snap = captureDisplays();
    return displayForRectCached(window, &snap);
}
static BOOL isBrowserBundle(NSString *bundle);
static BOOL focusedFrame(pid_t pid, CGRect *frame);
static BOOL nearlySameFrame(CGRect a, CGRect b);
// Suggestions and permission bubbles are small windows of the same app that
// sit above the window the user is working in. They never hold its focus.
static BOOL mayBeTransient(NSDictionary *first, NSArray *windows) {
    CGRect panel = windowRect(first);
    BOOL below = NO;
    for (NSDictionary *d in windows) {
        if (d == first) { below = YES; continue; }
        if (!below || ![d[(id)kCGWindowOwnerPID] isEqual:first[(id)kCGWindowOwnerPID]] || !windowInfo(d)) continue;
        CGRect r = windowRect(d);
        if (CGRectIntersectsRect(r, panel) &&
            r.size.width * r.size.height > panel.size.width * panel.size.height) return YES;
    }
    return NO;
}
static NSDictionary *underTransient(NSDictionary *first, NSArray *windows, CGRect focused) {
    if (nearlySameFrame(windowRect(first), focused)) return first;
    BOOL below = NO;
    for (NSDictionary *d in windows) {
        if (d == first) { below = YES; continue; }
        if (below && [d[(id)kCGWindowOwnerPID] isEqual:first[(id)kCGWindowOwnerPID]] &&
            windowInfo(d) && nearlySameFrame(windowRect(d), focused)) return d;
    }
    return first;
}
static NSDictionary *resolveTopCandidate(NSDictionary *d, NSArray *windows, CGDirectDisplayID display, const RDDisplaySnapshot *snap) {
    NSDictionary *w = windowInfo(d);
    if (!w || (display && displayForRectCached(windowRect(d), snap) != display)) return nil;
    if (!mayBeTransient(d, windows)) return w;
    // Only browsers. A sheet or popover in another app is its own target.
    pid_t pid = [w[@"pid"] intValue];
    CGRect focused = CGRectZero;
    NSRunningApplication *app = [NSRunningApplication runningApplicationWithProcessIdentifier:pid];
    if (!isBrowserBundle(app.bundleIdentifier) || !focusedFrame(pid, &focused)) return w;
    NSDictionary *owner = underTransient(d, windows, focused);
    if (display && displayForRectCached(windowRect(owner), snap) != display) return w;
    return windowInfo(owner);
}
static NSDictionary *displayTop(CGDirectDisplayID display) {
    RDDisplaySnapshot snap = display ? captureDisplays() : (RDDisplaySnapshot){0};
    NSArray *windows = visibleWindows();
    for (NSDictionary *d in windows) {
        NSDictionary *w = resolveTopCandidate(d, windows, display, &snap);
        if (w) return w;
    }
    return nil;
}
static CGDirectDisplayID screenID(NSScreen *screen);
static CGDirectDisplayID widgetDisplayID(void) {
    __block CGDirectDisplayID result = 0;
    onMain(^{
        if (hoverWidget && hoverWidget.screen) result = screenID(hoverWidget.screen);
    });
    return result;
}
// When Hover itself holds focus (for example while the user types a command),
// bind active-window observation to the external app the user was just using
// instead of an unrelated background window higher in cross-display Z-order.
static NSDictionary *top(void) {
    pid_t active = NSWorkspace.sharedWorkspace.frontmostApplication.processIdentifier;
    pid_t target = active == getpid() ? atomic_load(&lastExternalApp) : active;
    if (target > 0 && target != getpid()) {
        NSArray *windows = visibleWindows();
        RDDisplaySnapshot snap = {0};
        for (NSDictionary *d in windows) {
            if ([d[(id)kCGWindowOwnerPID] intValue] != target) continue;
            NSDictionary *w = resolveTopCandidate(d, windows, 0, &snap);
            if (w) return w;
        }
    }
    CGDirectDisplayID wd = widgetDisplayID();
    if (wd) {
        NSDictionary *w = displayTop(wd);
        if (w) return w;
    }
    return displayTop(0);
}

// Hover takes keyboard focus while the user types. Bind page actions to the
// app they were actually using and ignore unrelated windows above it.
static NSDictionary *browserFront(void) {
    pid_t active = NSWorkspace.sharedWorkspace.frontmostApplication.processIdentifier;
    pid_t target = active == getpid() ? atomic_load(&lastExternalApp) : active;
    if (target == 0 && active == getpid()) return top();
    for (NSDictionary *window in visibleWindows()) {
        if ([window[(id)kCGWindowOwnerPID] intValue] == target) {
            NSDictionary *info = windowInfo(window);
            if (info) return info;
        }
    }
    return nil;
}
char *rd_top(void) {
    @autoreleasepool {
        NSDictionary *w = top();
        return w ? encoded(w) : NULL;
    }
}
char *rd_top_on(uint32_t display) {
    @autoreleasepool {
        NSDictionary *w = CGDisplayIsActive(display) ? displayTop(display) : nil;
        return w ? encoded(w) : NULL;
    }
}
static CGDirectDisplayID screenID(NSScreen *screen) {
    return [screen.deviceDescription[@"NSScreenNumber"] unsignedIntValue];
}
typedef void (*RDDisplayPickerCallback)(const char *, uint32_t);

@interface RDDisplayPicker : NSObject
@property(nonatomic, strong) NSMutableArray<NSPanel *> *panels;
@property(nonatomic, copy) NSString *nonce;
@property(nonatomic, assign) RDDisplayPickerCallback callback;
- (void)choose:(NSButton *)sender;
- (void)clear;
@end

@implementation RDDisplayPicker
- (void)clear {
    for (NSPanel *panel in self.panels) [panel orderOut:nil];
    [self.panels removeAllObjects];
    self.nonce = nil;
    self.callback = NULL;
}
- (void)choose:(NSButton *)sender {
    NSString *nonce = self.nonce;
    RDDisplayPickerCallback callback = self.callback;
    uint32_t display = (uint32_t)sender.tag;
    if (!nonce || !callback || !CGDisplayIsActive(display)) return;
    [self clear];
    callback(nonce.UTF8String, display);
}
@end

static RDDisplayPicker *displayPicker;

static NSPanel *pickerPanel(NSRect rect, BOOL interactive) {
    NSPanel *panel = [[NSPanel alloc] initWithContentRect:rect
        styleMask:NSWindowStyleMaskBorderless | NSWindowStyleMaskNonactivatingPanel
        backing:NSBackingStoreBuffered defer:NO];
    panel.opaque = NO;
    panel.backgroundColor = NSColor.clearColor;
    panel.level = NSStatusWindowLevel;
    panel.hidesOnDeactivate = NO;
    panel.ignoresMouseEvents = !interactive;
    panel.hasShadow = interactive;
    panel.collectionBehavior = NSWindowCollectionBehaviorCanJoinAllSpaces |
        NSWindowCollectionBehaviorFullScreenAuxiliary | NSWindowCollectionBehaviorIgnoresCycle;
    return panel;
}

// This diagnostic can read only its own disposable panel. Never loosen the
// self-window exclusion in findWindow, or use a desktop or app-wide filter.
bool rd_check_sample(void) {
    @autoreleasepool {
        if (NSThread.isMainThread || !CGPreflightScreenCaptureAccess()) return false;
        __block NSPanel *panel;
        __block CGWindowID target = 0;
        onMain(^{
            NSRect bounds = NSScreen.mainScreen.visibleFrame;
            if (NSIsEmptyRect(bounds)) return;
            panel = pickerPanel(NSMakeRect(NSMidX(bounds)-70, NSMidY(bounds)-45, 140, 90), NO);
            panel.releasedWhenClosed = NO;
            panel.opaque = YES;
            panel.backgroundColor = [NSColor colorWithSRGBRed:0.08 green:0.32 blue:0.94 alpha:1];
            [panel orderFrontRegardless];
            [panel display];
            target = (CGWindowID)panel.windowNumber;
        });
        if (!panel) return false;
        __block SCWindow *sample = nil;
        dispatch_semaphore_t listed = dispatch_semaphore_create(0);
        [SCShareableContent getShareableContentExcludingDesktopWindows:YES onScreenWindowsOnly:YES
            completionHandler:^(SCShareableContent *content, NSError *err) {
                (void)err;
                for (SCWindow *win in content.windows) {
                    if (target && win.windowID == target && win.owningApplication.processID == getpid()) {
                        sample = win;
                        break;
                    }
                }
                dispatch_semaphore_signal(listed);
            }];
        BOOL ok = NO;
        if (!dispatch_semaphore_wait(listed, dispatch_time(DISPATCH_TIME_NOW, 2*NSEC_PER_SEC)) && sample) {
            SCContentFilter *filter = [[SCContentFilter alloc] initWithDesktopIndependentWindow:sample];
            SCStreamConfiguration *config = [[SCStreamConfiguration alloc] init];
            config.width = 140;
            config.height = 90;
            config.showsCursor = NO;
            config.ignoreShadowsSingleWindow = YES;
            dispatch_semaphore_t ready = dispatch_semaphore_create(0);
            __block BOOL blue = NO;
            [SCScreenshotManager captureImageWithFilter:filter configuration:config
                completionHandler:^(CGImageRef image, NSError *err) {
                    (void)err;
                    if (image) {
                        NSBitmapImageRep *bitmap = [[NSBitmapImageRep alloc] initWithCGImage:image];
                        NSColor *color = [[bitmap colorAtX:bitmap.pixelsWide/2 y:bitmap.pixelsHigh/2]
                            colorUsingColorSpace:NSColorSpace.sRGBColorSpace];
                        blue = color.blueComponent > 0.7 && color.redComponent < 0.35 && color.greenComponent < 0.6;
                    }
                    dispatch_semaphore_signal(ready);
                }];
            ok = !dispatch_semaphore_wait(ready, dispatch_time(DISPATCH_TIME_NOW, 2*NSEC_PER_SEC)) && blue;
        }
        onMain(^{ [panel close]; panel = nil; });
        return ok;
    }
}

void rd_source_display_picker(const char *nonce, uint32_t reference, RDDisplayPickerCallback callback) {
    NSString *token = nonce ? [NSString stringWithUTF8String:nonce] : nil;
    onMain(^{
        [displayPicker clear];
        if (!token.length || !callback) return;
        if (!displayPicker) {
            displayPicker = [RDDisplayPicker new];
            displayPicker.panels = [NSMutableArray new];
        }
        displayPicker.nonce = token;
        displayPicker.callback = callback;
        NSArray<NSScreen *> *sorted = [NSScreen.screens sortedArrayUsingComparator:^NSComparisonResult(NSScreen *a, NSScreen *b) {
            CGDirectDisplayID da = screenID(a), db = screenID(b);
            BOOL pa = da == CGMainDisplayID(), pb = db == CGMainDisplayID();
            if (pa != pb) return pa ? NSOrderedAscending : NSOrderedDescending;
            CGRect ra = CGDisplayBounds(da), rb = CGDisplayBounds(db);
            if (ra.origin.x != rb.origin.x) return ra.origin.x < rb.origin.x ? NSOrderedAscending : NSOrderedDescending;
            if (ra.origin.y != rb.origin.y) return ra.origin.y < rb.origin.y ? NSOrderedAscending : NSOrderedDescending;
            return da < db ? NSOrderedAscending : NSOrderedDescending;
        }];
        CGFloat minX = CGFLOAT_MAX, maxRight = -CGFLOAT_MAX;
        for (NSScreen *s in sorted) {
            CGRect b = CGDisplayBounds(screenID(s));
            if (b.origin.x < minX) minX = b.origin.x;
            if (CGRectGetMaxX(b) > maxRight) maxRight = CGRectGetMaxX(b);
        }
        for (NSUInteger idx = 0; idx < sorted.count; idx++) {
            NSScreen *screen = sorted[idx];
            CGDirectDisplayID display = screenID(screen);
            if (!display) continue;
            NSColor *accent = display == reference ? NSColor.systemOrangeColor : NSColor.systemBlueColor;
            NSRect frame = NSInsetRect(screen.visibleFrame, 4., 4.);
            NSPanel *outline = pickerPanel(frame, NO);
            outline.contentView.wantsLayer = YES;
            outline.contentView.layer.borderColor = accent.CGColor;
            outline.contentView.layer.borderWidth = 3.;
            outline.contentView.layer.cornerRadius = 12.;
            [displayPicker.panels addObject:outline];
            [outline orderFrontRegardless];

            NSPanel *chip = pickerPanel(NSMakeRect(NSMidX(frame) - 134., NSMaxY(frame) - 53., 268., 50.), YES);
            chip.contentView.wantsLayer = YES;
            chip.contentView.layer.backgroundColor = NSColor.windowBackgroundColor.CGColor;
            chip.contentView.layer.borderColor = accent.CGColor;
            chip.contentView.layer.borderWidth = 2.;
            chip.contentView.layer.cornerRadius = 12.;
            CGRect b = CGDisplayBounds(display);
            NSMutableArray<NSString *> *tags = [NSMutableArray new];
            if (display == CGMainDisplayID()) [tags addObject:@"Main"];
            if (sorted.count >= 2 && (maxRight - minX) > 64.) {
                if (fabs(b.origin.x - minX) <= 64.) [tags addObject:@"Left"];
                else if (fabs(CGRectGetMaxX(b) - maxRight) <= 64.) [tags addObject:@"Right"];
                else if (sorted.count == 3) [tags addObject:@"Middle"];
            }
            NSString *tagText = tags.count ? [NSString stringWithFormat:@" (%@)", [tags componentsJoinedByString:@" · "]] : @"";
            NSString *name = display == reference
                ? [NSString stringWithFormat:@"Display %lu%@ · Last looked", (unsigned long)(idx + 1), tagText]
                : [NSString stringWithFormat:@"Display %lu%@", (unsigned long)(idx + 1), tagText];
            NSTextField *label = [NSTextField labelWithString:name];
            label.frame = NSMakeRect(11., 31., 246., 15.);
            label.alignment = NSTextAlignmentCenter;
            label.font = [NSFont systemFontOfSize:11. weight:NSFontWeightMedium];
            [chip.contentView addSubview:label];
            NSButton *choose = [NSButton buttonWithTitle:@"Use this display" target:displayPicker action:@selector(choose:)];
            choose.frame = NSMakeRect(12., 5., 244., 24.);
            choose.bezelStyle = NSBezelStyleRounded;
            choose.tag = display;
            choose.accessibilityLabel = [NSString stringWithFormat:@"Use this display: %@", name];
            [chip.contentView addSubview:choose];
            [displayPicker.panels addObject:chip];
            [chip orderFrontRegardless];
        }
    });
}

char *rd_displays(bool listWindows) {
    @autoreleasepool {
        NSMutableArray *result = [NSMutableArray new];
        onMain(^{
            CGDirectDisplayID widget = screenID(hoverWidget.screen);
            for (NSScreen *screen in NSScreen.screens) {
                CGDirectDisplayID sid = screenID(screen);
                if (!sid) continue;
                [result addObject:@{@"id":@(sid), @"name":screen.localizedName ?: @"Display",
                    @"primary":sid == CGMainDisplayID() ? @YES : @NO,
                    @"widget":sid == widget ? @YES : @NO,
                    @"bounds":box(CGDisplayBounds(sid)),
                    @"windows":[NSMutableArray new]}];
            }
        });
        if (listWindows) {
            RDDisplaySnapshot snap = captureDisplays();
            for (NSDictionary *d in visibleWindows()) {
                NSDictionary *w = windowInfo(d);
                if (!w) continue;
                CGDirectDisplayID sid = displayForRectCached(windowRect(d), &snap);
                for (NSDictionary *screen in result)
                    if ([screen[@"id"] unsignedIntValue] == sid) {
                        [screen[@"windows"] addObject:w];
                        break;
                    }
            }
        }
        return encoded(result);
    }
}

// A timeout set on an application covers that one reference, not its windows
// or controls. Those use the process default of several seconds, so one busy
// app could hold a scan far past its own time limit. Set the default once.
static AXUIElementRef axApplication(pid_t pid, float timeout) CF_RETURNS_RETAINED;
static AXUIElementRef axApplication(pid_t pid, float timeout) {
    static dispatch_once_t once;
    dispatch_once(&once, ^{
        AXUIElementRef system = AXUIElementCreateSystemWide();
        if (system) {
            AXUIElementSetMessagingTimeout(system, .4);
            CFRelease(system);
        }
    });
    AXUIElementRef app = AXUIElementCreateApplication(pid);
    if (app) AXUIElementSetMessagingTimeout(app, timeout);
    return app;
}
// A button or window may answer only after it finishes its work. Never report
// an action as failed on the short limit used for reading.
static void allowSlowAction(AXUIElementRef element) {
    AXUIElementSetMessagingTimeout(element, 6.);
}

static id attribute(AXUIElementRef e, NSString *k) {
    CFTypeRef result = NULL;
    return AXUIElementCopyAttributeValue(e, (__bridge CFStringRef)k, &result) == kAXErrorSuccess
               ? CFBridgingRelease(result)
               : nil;
}
static NSString *validText(id v) {
    if (![v isKindOfClass:NSString.class])
        return @"";
    NSString *s = [v stringByTrimmingCharactersInSet:NSCharacterSet.whitespaceAndNewlineCharacterSet];
    if (s.length <= 1600) return s;
    // Never cut an emoji in half.
    NSUInteger end = [s rangeOfComposedCharacterSequenceAtIndex:1600].location;
    return [s substringToIndex:end ?: 1600];
}
// Scanning and hit testing must agree on the same Accessibility identity.
static NSString *controlRole(NSString *role, NSString *subrole) {
    if ((([role isEqual:@"AXCheckBox"] || [role isEqual:@"AXButton"]) && [subrole isEqual:@"AXSwitch"]) ||
        ([role isEqual:@"AXRadioButton"] && [subrole isEqual:@"AXTabButton"]))
        return subrole;
    return role;
}
static NSArray *browserAttributes(AXUIElementRef element) {
    static NSArray *names;
    static dispatch_once_t once;
    dispatch_once(&once, ^{ names = @[@"AXRole", @"AXChildren", @"AXURL"]; });
    CFArrayRef values = NULL;
    if (AXUIElementCopyMultipleAttributeValues(element, (__bridge CFArrayRef)names, 0, &values) != kAXErrorSuccess)
        return nil;
    return CFBridgingRelease(values);
}

static NSString *browserAddress(id value) {
    return [value isKindOfClass:NSURL.class] ? [value absoluteString] : validText(value);
}

// Use only the focused document for a navigation receipt. No screenshots,
// clipboard, browser scripting permission or enumeration of background tabs.
static NSString *documentAddress(AXUIElementRef window) {
    NSString *docStr = browserAddress(attribute(window, @"AXDocument"));
    if ([docStr hasPrefix:@"https://"] || [docStr hasPrefix:@"http://"])
        return docStr;
    static NSSet *skipRoles;
    static dispatch_once_t once;
    dispatch_once(&once, ^{
        skipRoles = [NSSet setWithArray:@[
            @"AXToolbar", @"AXTab", @"AXRadioButton", @"AXMenu", @"AXMenuBar",
            @"AXButton", @"AXStaticText", @"AXScrollBar", @"AXSplitter", @"AXImage", @"AXGrowArea"
        ]];
    });
    NSMutableArray *queue = [NSMutableArray arrayWithObject:(__bridge id)window];
    CFAbsoluteTime start = CFAbsoluteTimeGetCurrent();
    for (NSUInteger pos = 0; pos < queue.count && pos < 320 && CFAbsoluteTimeGetCurrent() - start < .20; pos++) {
        AXUIElementRef element = (__bridge AXUIElementRef)queue[pos];
        NSArray *arr = browserAttributes(element);
        if (arr.count < 3) continue;
        NSString *role = validText(arr[0]);
        if ([role isEqual:@"AXWebArea"]) return browserAddress(arr[2]);
        // Safari's focused web area is a child of AXTabGroup. Skip the
        // individual tab controls, not the container of the active document.
        if ([skipRoles containsObject:role])
            continue;
        if ([arr[1] isKindOfClass:NSArray.class]) {
            for (id child in (NSArray *)arr[1]) {
                if (queue.count >= 480) break;
                [queue addObject:child];
            }
        }
    }
    return @"";
}
static BOOL isBrowserBundle(NSString *bundle) {
    if (!bundle.length) return NO;
    NSString *low = bundle.lowercaseString;
    return [low containsString:@"chrome"] || [low containsString:@"safari"] ||
           [low containsString:@"edge"] || [low containsString:@"brave"] ||
           [low containsString:@"firefox"] || [low containsString:@"thebrowser"] ||
           [low containsString:@"org.chromium"] || [low containsString:@"vivaldi"] ||
           [low containsString:@"operasoftware"] || [low containsString:@"kagimacos"] ||
           [low containsString:@"zen-browser"];
}
static _Atomic bool incognitoShieldOn = true;
void rd_set_incognito_shield(bool on) { atomic_store(&incognitoShieldOn, on); }
static bool titleMentionsPrivate(NSString *text) {
    if (!text.length) return false;
    NSString *lower = text.lowercaseString;
    return [lower containsString:@"incognito"] ||
           [lower containsString:@"inprivate"] ||
           [lower containsString:@"private browsing"] ||
           [lower containsString:@"private window"] ||
           [lower containsString:@"private session"] ||
           [lower containsString:@"tor browser"];
}
static bool chromeLabelIsPrivate(NSString *text) {
    if (!text.length) return false;
    NSString *trimmed = [[text stringByTrimmingCharactersInSet:NSCharacterSet.whitespaceAndNewlineCharacterSet] lowercaseString];
    if (!trimmed.length) return false;
    if (titleMentionsPrivate(trimmed)) return true;
    return [trimmed isEqual:@"private"] ||
           [trimmed isEqual:@"incognito"] ||
           [trimmed isEqual:@"inprivate"] ||
           [trimmed isEqual:@"tor"] ||
           [trimmed hasPrefix:@"incognito "] ||
           [trimmed hasSuffix:@" incognito"] ||
           [trimmed hasPrefix:@"private browsing"] ||
           [trimmed isEqual:@"leave incognito"] ||
           [trimmed isEqual:@"close incognito"];
}
typedef NS_ENUM(int, RDPrivacy) {
    RDPrivacyNormal = 0, // Every part of the browser's own controls was read.
    RDPrivacyPrivate = 1,
    RDPrivacyUnknown = 2 // Never read a page or take pixels on this answer.
};
// Read several attributes in one request. An application that did not answer
// is different from a control that has no such attribute.
static NSArray *readTogether(AXUIElementRef element, NSArray *names) {
    CFArrayRef raw = NULL;
    if (AXUIElementCopyMultipleAttributeValues(element, (__bridge CFArrayRef)names, 0, &raw) != kAXErrorSuccess)
        return nil;
    NSArray *values = CFBridgingRelease(raw);
    if (values.count != names.count) return nil;
    for (id value in values) {
        AXError error = kAXErrorSuccess;
        if (CFGetTypeID((__bridge CFTypeRef)value) == AXValueGetTypeID() &&
            AXValueGetType((__bridge AXValueRef)value) == kAXValueAXErrorType &&
            AXValueGetValue((__bridge AXValueRef)value, kAXValueAXErrorType, &error) &&
            (error == kAXErrorCannotComplete || error == kAXErrorInvalidUIElement))
            return nil;
    }
    return values;
}
// Inspect only browser window chrome (never AXWebArea page content) so browsers
// that omit "Incognito" or "Private" from AXTitle (such as Safari Private
// Browsing or Chrome on macOS) are caught before any text or pixels are read.
static RDPrivacy scanPrivacy(AXUIElementRef window, CFAbsoluteTime deadline) {
    static NSArray *names;
    static NSSet *skip, *labelled;
    static dispatch_once_t once;
    dispatch_once(&once, ^{
        names = @[@"AXRole", @"AXTitle", @"AXDescription", @"AXHelp", @"AXValue", @"AXChildren"];
        skip = [NSSet setWithArray:@[@"AXWebArea", @"AXScrollArea", @"AXMenuBar", @"AXMenu"]];
        labelled = [NSSet setWithArray:@[@"AXButton", @"AXMenuButton", @"AXPopUpButton",
                                         @"AXStaticText", @"AXGroup", @"AXToolbar"]];
    });
    BOOL complete = YES;
    NSMutableArray *queue = [NSMutableArray arrayWithObject:(__bridge id)window];
    for (NSUInteger i = 0; i < queue.count; i++) {
        if (CFAbsoluteTimeGetCurrent() >= deadline) return RDPrivacyUnknown;
        NSArray *values = readTogether((__bridge AXUIElementRef)queue[i], names);
        NSString *role = values ? validText(values[0]) : @"";
        if (!i && values && (titleMentionsPrivate(validText(values[1])) ||
                             titleMentionsPrivate(validText(values[2]))))
            return RDPrivacyPrivate;
        if (!role.length) {
            // A toolbar can rebuild while a page loads. Keep looking for a
            // private label, but this pass can no longer clear the window.
            if (!i) return RDPrivacyUnknown;
            complete = NO;
            continue;
        }
        if ([skip containsObject:role]) {
            if (!i) return RDPrivacyUnknown;
            continue;
        }
        if (i && [labelled containsObject:role])
            for (NSUInteger k = 1; k <= 4; k++)
                if (chromeLabelIsPrivate(validText(values[k]))) return RDPrivacyPrivate;
        NSArray *children = [values[5] isKindOfClass:NSArray.class] ? values[5] : nil;
        if (!i && !children.count) return RDPrivacyUnknown;
        if (queue.count + children.count > 4096) return RDPrivacyUnknown;
        [queue addObjectsFromArray:children];
    }
    return complete ? RDPrivacyNormal : RDPrivacyUnknown;
}
static RDPrivacy windowPrivacy(AXUIElementRef window) {
    if (!window) return RDPrivacyUnknown;
    CFAbsoluteTime deadline = CFAbsoluteTimeGetCurrent() + .6;
    RDPrivacy result = RDPrivacyUnknown;
    for (int pass = 0; pass < 3 && result == RDPrivacyUnknown; pass++) {
        if (pass) usleep(12000);
        if (CFAbsoluteTimeGetCurrent() >= deadline) break;
        result = scanPrivacy(window, deadline);
    }
    return result;
}
// An incomplete check cannot authorize reading a page or taking pixels.
static bool browserWindowIsPrivate(AXUIElementRef window) {
    return windowPrivacy(window) != RDPrivacyNormal;
}
char *rd_launch_info(uint32_t expectedBrowser) {
    @autoreleasepool {
        NSRunningApplication *app = NSWorkspace.sharedWorkspace.frontmostApplication;
        // Typing in the floating command bar makes us frontmost. For an
        // explicit on-page request, bind the browser to the top external window.
        BOOL ours = app.processIdentifier == getpid();
        NSDictionary *behind = ours ? top() : nil;
        if (ours) app = [NSRunningApplication runningApplicationWithProcessIdentifier:[behind[@"pid"] intValue]];
        pid_t pid = app.processIdentifier;
        if (!app || pid == getpid()) return NULL;
        NSString *title = @"", *document = @"";
        BOOL wantDoc = (expectedBrowser == UINT32_MAX && isBrowserBundle(app.bundleIdentifier)) ||
                       (expectedBrowser != 0 && expectedBrowser != UINT32_MAX && (uint32_t)pid == expectedBrowser);
        if (wantDoc && AXIsProcessTrusted()) {
            AXUIElementRef process = axApplication(pid, 0.08);
            if ([app.bundleIdentifier isEqual:@"com.google.Chrome"])
                AXUIElementSetAttributeValue(process, CFSTR("AXEnhancedUserInterface"), kCFBooleanTrue);
            id win = attribute(process, @"AXFocusedWindow");
            if (win) {
                AXUIElementRef window = (__bridge AXUIElementRef)win;
                title = validText(attribute(window, @"AXTitle"));
                if (!atomic_load(&incognitoShieldOn) || !browserWindowIsPrivate(window))
                    document = documentAddress(window);
                else
                    title = @"";
            }
            CFRelease(process);
        }
        NSDictionary *frontWindow = top();
        if (ours) {
            if (NSWorkspace.sharedWorkspace.frontmostApplication.processIdentifier != getpid() ||
                ![behind[@"id"] isEqual:frontWindow[@"id"]]) return NULL;
        } else if (pid != NSWorkspace.sharedWorkspace.frontmostApplication.processIdentifier) return NULL;
        return encoded(@{@"app":app.localizedName ?: @"", @"pid":@(pid),
                         @"title":title, @"document":document ?: @"",
                         @"window": [frontWindow[@"pid"] intValue] == pid ? frontWindow[@"id"] : @0});
    }
}
static CGRect boundsOf(id position, id size) {
    CGPoint p = {0};
    CGSize s = {0};
    if (position && CFGetTypeID((__bridge CFTypeRef)position) == AXValueGetTypeID())
        AXValueGetValue((__bridge AXValueRef)position, kAXValueCGPointType, &p);
    if (size && CFGetTypeID((__bridge CFTypeRef)size) == AXValueGetTypeID())
        AXValueGetValue((__bridge AXValueRef)size, kAXValueCGSizeType, &s);
    return CGRectMake(p.x, p.y, s.width, s.height);
}
static CGRect axBounds(AXUIElementRef e) {
    return boundsOf(attribute(e, @"AXPosition"), attribute(e, @"AXSize"));
}
// The standard window that receives typing in this app.
static BOOL focusedFrame(pid_t pid, CGRect *frame) {
    if (!AXIsProcessTrusted()) return NO;
    AXUIElementRef app = axApplication(pid, .12);
    id window = attribute(app, @"AXFocusedWindow");
    CFRelease(app);
    if (!window || ![attribute((__bridge AXUIElementRef)window, @"AXSubrole") isEqual:@"AXStandardWindow"])
        return NO;
    *frame = axBounds((__bridge AXUIElementRef)window);
    return !CGRectIsEmpty(*frame);
}

static void prepareTree(AXUIElementRef app, pid_t pid);
static BOOL nearlySameFrame(CGRect a, CGRect b) {
    return fabs(a.origin.x - b.origin.x) <= 4 && fabs(a.origin.y - b.origin.y) <= 4 &&
           fabs(a.size.width - b.size.width) <= 4 && fabs(a.size.height - b.size.height) <= 4;
}

@interface RDBrowserNode : NSObject
@property(nonatomic, strong) id element;
@property(nonatomic, strong) NSMutableDictionary *link;
@property(nonatomic, strong) RDBrowserNode *parent;
@property(nonatomic) NSUInteger article;
@property(nonatomic) NSUInteger order;
@property(nonatomic) NSUInteger sibling;
@property(nonatomic) BOOL heading;
@property(nonatomic) BOOL navigation;
@property(nonatomic) BOOL containsLink;
@end
@implementation RDBrowserNode
@end

static NSArray *linkAttributes(AXUIElementRef element) {
    static NSArray *names;
    static dispatch_once_t once;
    dispatch_once(&once, ^{
        names = @[@"AXRole", @"AXChildren", @"AXURL", @"AXSubrole", @"AXTitle", @"AXDescription", @"AXValue"];
    });
    CFArrayRef values = NULL;
    if (AXUIElementCopyMultipleAttributeValues(element, (__bridge CFArrayRef)names, 0, &values) != kAXErrorSuccess)
        return nil;
    return CFBridgingRelease(values);
}

// A section label can be a heading or styled text. Find its nearest
// containing branch followed by an uninterrupted run of headline cards.
static void markTopHeadlines(NSArray<RDBrowserNode *> *labels, NSArray<RDBrowserNode *> *links) {
    for (RDBrowserNode *label in labels) {
        if (label.containsLink) continue;
        RDBrowserNode *header = label;
        for (NSUInteger depth = 0; header.parent && depth < 4; depth++, header = header.parent) {
            NSMutableDictionary<NSNumber *, NSMutableArray<RDBrowserNode *> *> *cards = [NSMutableDictionary new];
            for (RDBrowserNode *link in links) {
                if (link.order <= header.order || ![link.link[@"heading"] boolValue]) continue;
                RDBrowserNode *card = link;
                while (card.parent && card.parent != header.parent) card = card.parent;
                if (!card.parent || card.sibling <= header.sibling) continue;
                NSNumber *key = @(card.sibling);
                if (!cards[key]) cards[key] = [NSMutableArray new];
                [cards[key] addObject:link];
            }
            NSUInteger position = header.sibling + 1;
            if (!cards[@(position)]) continue;
            for (; cards[@(position)]; position++)
                for (RDBrowserNode *link in cards[@(position)]) link.link[@"top_headline"] = @YES;
            break;
        }
    }
}

// Walk the active document only. Browser chrome and embedded pages do not
// contribute candidates. AX roles describe the page, independent of its host.
static NSArray *browserLinks(id document, bool *restricted) {
    RDBrowserNode *root = [RDBrowserNode new];
    root.element = document;
    NSMutableArray<RDBrowserNode *> *stack = [NSMutableArray arrayWithObject:root];
    NSMutableArray *links = [NSMutableArray new];
    NSMutableArray<RDBrowserNode *> *linkNodes = [NSMutableArray new], *pinBadges = [NSMutableArray new];
    NSMutableArray<RDBrowserNode *> *headlineLabels = [NSMutableArray new];
    NSUInteger articles = 0;
    CFAbsoluteTime start = CFAbsoluteTimeGetCurrent();
    for (NSUInteger visited = 0; stack.count && visited < 6000 && CFAbsoluteTimeGetCurrent() - start < 2.; visited++) {
        RDBrowserNode *node = stack.lastObject;
        [stack removeLastObject];
        node.order = visited;
        NSArray *values = linkAttributes((__bridge AXUIElementRef)node.element);
        if (values.count != 7) continue;
        NSString *role = validText(values[0]);
        NSString *subrole = validText(values[3]);
        if ([role isEqual:@"AXWebArea"] && node != root) continue;
        if ([subrole isEqual:@"AXSecureTextField"]) {
            *restricted = true;
            return nil;
        }
        if ([role isEqual:@"AXArticle"] || [subrole isEqual:@"AXDocumentArticle"] || [subrole isEqual:@"AXArticle"])
            node.article = ++articles;
        if ([role isEqual:@"AXHeading"]) node.heading = YES;
        if ([subrole isEqual:@"AXLandmarkNavigation"] || [subrole isEqual:@"AXLandmarkBanner"] ||
            [subrole isEqual:@"AXLandmarkContentInfo"] || [subrole isEqual:@"AXLandmarkComplementary"])
            node.navigation = YES;
        NSString *label = validText(values[4]);
        if (!label.length) label = validText(values[5]);
        if (!node.navigation && !node.link && !node.article && headlineLabels.count < 16 &&
            ([role isEqual:@"AXHeading"] || [role isEqual:@"AXStaticText"])) {
            NSString *text = [(label.length ? label : validText(values[6]))
                stringByTrimmingCharactersInSet:NSCharacterSet.whitespaceAndNewlineCharacterSet].lowercaseString;
            if ([text isEqual:@"top headlines"] || [text isEqual:@"top stories"] || [text isEqual:@"top news"])
                [headlineLabels addObject:node];
        }
        if (!node.navigation && ([role isEqual:@"AXStaticText"] || [role isEqual:@"AXImage"])) {
            for (id raw in @[values[4], values[5], values[6]]) {
                NSString *badge = validText(raw).lowercaseString;
                if ([badge isEqual:@"pinned"] || [badge isEqual:@"pinned post"] || [badge isEqual:@"pinned message"]) {
                    [pinBadges addObject:node];
                    break;
                }
            }
        }
        if ([role isEqual:@"AXLink"]) {
            NSString *address = browserAddress(values[2]);
            if (address.length) {
                node.link = [@{@"url":address, @"label":label, @"article":@(node.article),
                    @"heading":@(node.heading), @"navigation":@(node.navigation)} mutableCopy];
                [links addObject:node.link];
                if (!node.navigation) {
                    [linkNodes addObject:node];
                    for (RDBrowserNode *ancestor = node; ancestor && !ancestor.containsLink; ancestor = ancestor.parent)
                        ancestor.containsLink = YES;
                }
            }
        } else if (node.link) {
            if (node.heading) node.link[@"heading"] = @YES;
            if ([role isEqual:@"AXStaticText"] || [role isEqual:@"AXHeading"]) {
                if (!label.length) label = validText(values[6]);
                NSString *previous = node.link[@"label"];
                if (label.length && previous.length < 220 && ![previous containsString:label])
                    node.link[@"label"] = previous.length ? [NSString stringWithFormat:@"%@ %@", previous, label] : label;
            }
        }
        if ([values[1] isKindOfClass:NSArray.class]) {
            NSArray *children = values[1];
            NSUInteger sibling = children.count;
            for (id child in children.reverseObjectEnumerator) {
                if (stack.count >= 6000) return nil;
                RDBrowserNode *next = [RDBrowserNode new];
                next.element = child;
                next.parent = node;
                next.sibling = --sibling;
                next.article = node.article;
                next.heading = node.heading;
                next.navigation = node.navigation;
                next.link = node.link;
                [stack addObject:next];
            }
        }
    }
    // Attach a badge to links in its article, or the smallest nearby card
    // containing both the badge and links on pages without article roles.
    NSMutableSet<RDBrowserNode *> *pinnedCards = [NSMutableSet new];
    for (RDBrowserNode *badge in pinBadges) {
        RDBrowserNode *card = badge;
        if (badge.article) {
            while (card.parent.article == badge.article) card = card.parent;
        } else {
            for (int level = 0; level < 3 && card && !card.containsLink; level++) card = card.parent;
        }
        if (card && card != root && card.containsLink) {
            [pinnedCards addObject:card];
        } else {
            // Chromium can flatten anonymous cards into direct siblings.
            // In that case bind a badge only to the immediately following link.
            for (RDBrowserNode *link in linkNodes) {
                if (link.order <= badge.order) continue;
                if ((link.parent == badge.parent || link.parent == card) && link.order - badge.order <= 4)
                    [pinnedCards addObject:link];
                break;
            }
        }
    }
    if (pinnedCards.count) {
        for (RDBrowserNode *link in linkNodes) {
            for (RDBrowserNode *ancestor = link; ancestor; ancestor = ancestor.parent) {
                if (![pinnedCards containsObject:ancestor]) continue;
                link.link[@"pinned"] = @YES;
                break;
            }
        }
    }
    if (!stack.count && headlineLabels.count) markTopHeadlines(headlineLabels, linkNodes);
    return stack.count ? nil : links;
}

static NSArray *browserTabs(AXUIElementRef group, NSArray *children) {
    id exposed = attribute(group, @"AXTabs");
    if ([exposed isKindOfClass:NSArray.class] && [exposed count]) return exposed;
    NSMutableArray *tabs = [NSMutableArray new];
    id values = children ?: attribute(group, @"AXChildren");
    if (![values isKindOfClass:NSArray.class]) return tabs;
    for (id child in values) {
        NSString *role = validText(attribute((__bridge AXUIElementRef)child, @"AXRole"));
        if ([role isEqual:@"AXTab"] || [role isEqual:@"AXRadioButton"]) [tabs addObject:child];
    }
    return tabs;
}

// AX elements retain their identity across observations, including reordering.
// These tokens are local to this process and never identify a tab by its title.
static void pruneStaleTabTokens(CFMutableDictionaryRef tokens, NSArray *keepTabs) {
    CFIndex count = CFDictionaryGetCount(tokens);
    if (count < 4096) return;
    const void **keys = malloc(sizeof(void *) * (size_t)count);
    if (!keys) return;
    CFDictionaryGetKeysAndValues(tokens, keys, NULL);
    NSSet *keep = [NSSet setWithArray:keepTabs ?: @[]];
    NSMutableArray *drop = [NSMutableArray new];
    for (CFIndex i = 0; i < count; i++) {
        AXUIElementRef el = (AXUIElementRef)keys[i];
        id obj = (__bridge id)el;
        if ([keep containsObject:obj]) continue;
        pid_t owner = 0;
        if (AXUIElementGetPid(el, &owner) != kAXErrorSuccess || owner <= 0 || kill(owner, 0) != 0 ||
            !attribute(el, @"AXRole")) {
            [drop addObject:obj];
        }
    }
    free(keys);
    for (id obj in drop) CFDictionaryRemoveValue(tokens, (__bridge CFTypeRef)obj);
}

static NSArray<NSNumber *> *browserTabIDs(NSArray *tabs, BOOL registerTabs) {
    static os_unfair_lock lock = OS_UNFAIR_LOCK_INIT;
    static CFMutableDictionaryRef tokens;
    static uint64_t nextToken;
    NSMutableArray<NSNumber *> *result = [NSMutableArray arrayWithCapacity:tabs.count];
    os_unfair_lock_lock(&lock);
    if (!tokens) tokens = CFDictionaryCreateMutable(NULL, 0, &kCFTypeDictionaryKeyCallBacks, &kCFTypeDictionaryValueCallBacks);
    if (registerTabs && CFDictionaryGetCount(tokens) >= 4096) {
        pruneStaleTabTokens(tokens, tabs);
    }
    for (id tab in tabs) {
        if (CFGetTypeID((__bridge CFTypeRef)tab) != AXUIElementGetTypeID()) break;
        NSNumber *token = (__bridge NSNumber *)CFDictionaryGetValue(tokens, (__bridge CFTypeRef)tab);
        if (!token && registerTabs && CFDictionaryGetCount(tokens) < 16384) {
            token = @(++nextToken);
            CFDictionarySetValue(tokens, (__bridge CFTypeRef)tab, (__bridge CFTypeRef)token);
        }
        if (!token && registerTabs) break;
        [result addObject:token ?: @0];
    }
    os_unfair_lock_unlock(&lock);
    return result.count == tabs.count ? result : @[];
}

static os_unfair_lock browserSourceLock = OS_UNFAIR_LOCK_INIT;
static id browserSourceWindow;
static pid_t browserSourcePID;
static uint32_t browserSourceID;
static uint32_t browserSourceDisplay;
static pid_t browserSourceForeground;

static id uniqueWindowForBounds(AXUIElementRef app, NSDictionary *front, BOOL standardOnly) {
    NSDictionary *b = front[@"bounds"];
    CGRect expected = CGRectMake([b[@"x"] doubleValue], [b[@"y"] doubleValue],
                                 [b[@"w"] doubleValue], [b[@"h"] doubleValue]);
    if (CGRectIsEmpty(expected)) return nil;
    id match = nil;
    for (id entry in attribute(app, @"AXWindows")) {
        AXUIElementRef element = (__bridge AXUIElementRef)entry;
        if (standardOnly && ![attribute(element, @"AXSubrole") isEqual:@"AXStandardWindow"]) continue;
        CGRect r = axBounds(element);
        if (fabs(r.origin.x - expected.origin.x) <= 4 &&
            fabs(r.origin.y - expected.origin.y) <= 4 &&
            fabs(r.size.width - expected.size.width) <= 4 &&
            fabs(r.size.height - expected.size.height) <= 4) {
            if (match) return nil;
            match = entry;
        }
    }
    return match;
}

static id standardWindowForBounds(AXUIElementRef app, NSDictionary *front) {
    return uniqueWindowForBounds(app, front, YES);
}

static BOOL plainTextField(pid_t pid, id window, id field) {
    AXUIElementRef control = (__bridge AXUIElementRef)field;
    pid_t actual = 0;
    if (AXUIElementGetPid((__bridge AXUIElementRef)window, &actual) != kAXErrorSuccess || actual != pid ||
        AXUIElementGetPid(control, &actual) != kAXErrorSuccess || actual != pid ||
        ![attribute(control, @"AXWindow") isEqual:window] ||
        attribute(control, NSAccessibilityContainsProtectedContentAttribute) != (__bridge id)kCFBooleanFalse)
        return NO;
    id role = attribute(control, @"AXRole");
    if (![role isEqual:@"AXTextArea"] && ![role isEqual:@"AXTextField"]) return NO;
    // Plain text controls can have no subrole. Reject failed reads and unrecognized subroles.
    CFTypeRef raw = NULL;
    AXError status = AXUIElementCopyAttributeValue(control, kAXSubroleAttribute, &raw);
    if (raw) CFRelease(raw);
    return status == kAXErrorAttributeUnsupported || status == kAXErrorNoValue;
}

// top() can fall back to a visible window when the active app has no candidate.
static BOOL selectionMatches(AXUIElementRef app, pid_t pid, uint32_t wid, NSString *owner,
                             id window, id field) {
    pid_t active = NSWorkspace.sharedWorkspace.frontmostApplication.processIdentifier;
    if ((active == getpid() ? atomic_load(&lastExternalApp) : active) != pid) return NO;
    NSDictionary *front = top();
    if ([front[@"pid"] intValue] != pid || [front[@"id"] unsignedIntValue] != wid ||
        ![front[@"app"] isEqual:owner] || ![attribute(app, @"AXFocusedWindow") isEqual:window] ||
        ![standardWindowForBounds(app, front) isEqual:window] ||
        ![attribute(app, @"AXFocusedUIElement") isEqual:field]) return NO;

    return plainTextField(pid, window, field);
}

// Unsupported optional attributes are normal. A failed AX request is inconclusive.
static BOOL dialogAttributesClear(AXUIElementRef window, bool *modal) {
    for (NSString *key in @[@"AXSubrole", @"AXModal", @"AXSheets", @"AXChildren"]) {
        CFTypeRef raw = NULL;
        AXError status = AXUIElementCopyAttributeValue(window, (__bridge CFStringRef)key, &raw);
        id value = CFBridgingRelease(raw);
        if (status == kAXErrorAttributeUnsupported || status == kAXErrorNoValue) continue;
        if (status != kAXErrorSuccess || !value) return NO;
        if ([key isEqual:@"AXSubrole"]) {
            if (![value isKindOfClass:NSString.class]) return NO;
            if ([value containsString:@"Dialog"] || [value isEqual:@"AXSheet"]) {
                if (modal) *modal = true;
                return NO;
            }
        } else if ([key isEqual:@"AXModal"]) {
            if (modal && [value isEqual:@YES]) *modal = true;
            if (![value isEqual:@NO]) return NO;
        } else {
            if (![value isKindOfClass:NSArray.class]) return NO;
            if ([key isEqual:@"AXSheets"] && [value count]) {
                if (modal) *modal = true;
                return NO;
            }
            for (id child in value) {
                if (CFGetTypeID((__bridge CFTypeRef)child) != AXUIElementGetTypeID()) return NO;
                id role = attribute((__bridge AXUIElementRef)child, @"AXRole");
                if (!role) return NO;
                if ([role isEqual:@"AXSheet"] || [role isEqual:@"AXDialog"]) {
                    if (modal) *modal = true;
                    return NO;
                }
            }
        }
    }
    return YES;
}

static BOOL fieldNamed(AXUIElementRef el, NSString *label) {
    NSString *name = validText(attribute(el, @"AXTitle"));
    if (!name.length) name = validText(attribute(el, @"AXDescription"));
    return name.length && [name caseInsensitiveCompare:label] == NSOrderedSame;
}

// Chrome can expose a fully scrolled-out input as a one-point strip at the
// viewport edge. It still has focus and accepts AXValue writes in that state.
static BOOL fieldInWindow(AXUIElementRef field, AXUIElementRef window) {
    CGRect rect = axBounds(field);
    return rect.size.width > 1 && rect.size.height > 1 && CGRectContainsRect(axBounds(window), rect);
}

// Only directly adjacent controls in the same accessibility group qualify.
// Never navigate to another group or change focus to find a later field.
static id siblingField(id anchor, NSString *label, id window, pid_t pid) {
    id group = attribute((__bridge AXUIElementRef)anchor, @"AXParent");
    if (!group || CFGetTypeID((__bridge CFTypeRef)group) != AXUIElementGetTypeID()) return nil;
    AXUIElementRef parent = (__bridge AXUIElementRef)group;
    if (![attribute(parent, @"AXRole") isEqual:@"AXGroup"]) return nil;
    NSArray *children = attribute(parent, @"AXChildren");
    if (![children isKindOfClass:NSArray.class] || children.count > 64 || ![children containsObject:anchor])
        return nil;
    id match = nil;
    for (id child in children) {
        if (CFGetTypeID((__bridge CFTypeRef)child) != AXUIElementGetTypeID()) return nil;
        AXUIElementRef el = (__bridge AXUIElementRef)child;
        NSString *role = validText(attribute(el, @"AXRole"));
        if (!role.length) return nil;
        if (![role isEqual:@"AXTextField"] || !fieldNamed(el, label)) continue;
        if (match || !plainTextField(pid, window, child) || ![attribute(el, @"AXParent") isEqual:group] ||
            !fieldInWindow(el, (__bridge AXUIElementRef)window)) return nil;
        match = child;
    }
    return match;
}

// Retain the actual focused control across review. Never send keystrokes to
// whatever happens to have focus after the approval card closes.
static NSArray *checkedField(int pid, uint32_t wid, NSString *owner, NSString *address,
                             NSString *label, NSString *anchorName, NSString *expected) {
    if (!AXIsProcessTrusted() || !isBrowserBundle([NSRunningApplication
            runningApplicationWithProcessIdentifier:pid].bundleIdentifier)) return nil;
    id application = CFBridgingRelease(axApplication(pid, .1));
    if (!application) return nil;
    AXUIElementRef app = (__bridge AXUIElementRef)application;
    id window = attribute(app, @"AXFocusedWindow"), field = attribute(app, @"AXFocusedUIElement");
    if (!window || !field || CFGetTypeID((__bridge CFTypeRef)window) != AXUIElementGetTypeID() ||
        CFGetTypeID((__bridge CFTypeRef)field) != AXUIElementGetTypeID()) return nil;
    AXUIElementRef win = (__bridge AXUIElementRef)window, el = (__bridge AXUIElementRef)field;
    if (!selectionMatches(app, pid, wid, owner, window, field) || browserWindowIsPrivate(win) ||
        !dialogAttributesClear(win, NULL) || ![attribute(el, @"AXRole") isEqual:@"AXTextField"] ||
        ![attribute(el, @"AXEnabled") isEqual:@YES]) return nil;
    if (!fieldNamed(el, anchorName) || !fieldInWindow(el, win)) return nil;
    id anchor = field;
    if (![label isEqual:anchorName]) {
        field = siblingField(anchor, label, window, pid);
        if (!field) return nil;
        el = (__bridge AXUIElementRef)field;
        if (![attribute(el, @"AXEnabled") isEqual:@YES]) return nil;
    }
    Boolean writable = false;
    if (!fieldNamed(el, label) ||
        AXUIElementIsAttributeSettable(el, kAXValueAttribute, &writable) != kAXErrorSuccess || !writable)
        return nil;
    id node = field, document = nil;
    for (int depth = 0; depth < 48 && ![node isEqual:window]; depth++) {
        node = attribute((__bridge AXUIElementRef)node, @"AXParent");
        if (!node || CFGetTypeID((__bridge CFTypeRef)node) != AXUIElementGetTypeID()) return nil;
        AXUIElementRef parent = (__bridge AXUIElementRef)node;
        NSString *role = validText(attribute(parent, @"AXRole"));
        if (!role.length) return nil;
        if ([role isEqual:@"AXWebArea"]) {
            if (document || ![browserAddress(attribute(parent, @"AXURL")) isEqual:address]) return nil;
            document = node;
        }
    }
    if (!document || ![node isEqual:window] || !selectionMatches(app, pid, wid, owner, window, anchor) ||
        ![attribute(el, @"AXValue") isEqual:expected]) return nil;
    return @[window, document, field, anchor];
}

void *rd_prepare_field(int pid, uint32_t wid, const char *owner, const char *address, const char *label, const char *anchor) {
    @autoreleasepool {
        NSArray *pin = checkedField(pid, wid, @(owner), @(address), @(label), @(anchor), @"");
        if (!pin) return NULL;
        return (__bridge_retained void *)@[pin, @(pid), @(wid), @(owner), @(address), @(label), @(anchor)];
    }
}

void rd_release_field(void *handle) {
    CFRelease(handle);
}

static BOOL pinnedFieldMatches(NSArray *saved, NSString *expected) {
    return [saved[0] isEqual:checkedField([saved[1] intValue], [saved[2] unsignedIntValue],
                                         saved[3], saved[4], saved[5], saved[6], expected)];
}

bool rd_verify_field(void *handle, const char *expected) {
    @autoreleasepool {
        return pinnedFieldMatches((__bridge NSArray *)handle, @(expected));
    }
}

bool rd_fill_field(void *handle, const char *value, bool (*live)(const void *), const void *context, bool *attempted) {
    @autoreleasepool {
        NSArray *saved = (__bridge NSArray *)handle;
        NSArray *pin = saved[0];
        NSString *text = @(value);
        if (!pinnedFieldMatches(saved, @"") || !live(context)) return false;
        *attempted = true;
        AXUIElementRef el = (__bridge AXUIElementRef)pin[2];
        if (AXUIElementSetAttributeValue(el, kAXValueAttribute, (__bridge CFStringRef)text) != kAXErrorSuccess)
            return false;
        return pinnedFieldMatches(saved, text);
    }
}

bool rd_check_dialog(int pid, uint32_t wid, const char *expectedApp, bool *modal) {
    @autoreleasepool {
        if (pid <= 0 || pid == getpid() || !wid || !expectedApp || !AXIsProcessTrusted()) return false;
        NSString *owner = [NSString stringWithUTF8String:expectedApp];
        pid_t active = NSWorkspace.sharedWorkspace.frontmostApplication.processIdentifier;
        if ((active == getpid() ? atomic_load(&lastExternalApp) : active) != pid) return false;
        NSDictionary *front = top();
        if (!owner.length || ![front[@"app"] isEqual:owner] || [front[@"pid"] intValue] != pid ||
            ![front[@"id"] unsignedIntValue]) return false;
        if ([front[@"id"] unsignedIntValue] != wid) {
            // A separate sheet can explain a block, never authorize input.
            if (!modal) return false;
            NSDictionary *child = nil, *parentInfo = nil;
            for (NSDictionary *entry in visibleWindows()) {
                if ([entry[(id)kCGWindowOwnerPID] intValue] != pid ||
                    ![entry[(id)kCGWindowLayer] isEqual:@0]) continue;
                NSDictionary *info = windowInfo(entry);
                if (!child) {
                    if (![info isEqual:front]) return false;
                    child = entry;
                } else {
                    if ([info[@"id"] unsignedIntValue] != wid || ![info[@"app"] isEqual:owner])
                        return false;
                    parentInfo = info;
                    break;
                }
            }
            if (!parentInfo) return false;
            AXUIElementRef source = axApplication(pid, .1);
            if (!source) return false;
            id focus = attribute(source, @"AXFocusedWindow");
            id parent = uniqueWindowForBounds(source, parentInfo, NO);
            CFRelease(source);
            pid_t actual = 0;
            AXUIElementRef win = (__bridge AXUIElementRef)parent;
            if (!win || CFGetTypeID(win) != AXUIElementGetTypeID() ||
                AXUIElementGetPid(win, &actual) != kAXErrorSuccess || actual != pid ||
                ![attribute(win, @"AXRole") isEqual:@"AXWindow"]) return false;
            id sheets = attribute(win, @"AXSheets");
            if (![sheets isKindOfClass:NSArray.class] || [sheets count] != 1) return false;
            id sheet = [sheets firstObject];
            AXUIElementRef element = (__bridge AXUIElementRef)sheet;
            if (!element || CFGetTypeID(element) != AXUIElementGetTypeID() ||
                AXUIElementGetPid(element, &actual) != kAXErrorSuccess || actual != pid ||
                ![attribute(element, @"AXRole") isEqual:@"AXSheet"] ||
                (![attribute(element, @"AXParent") isEqual:parent] &&
                 ![attribute(element, @"AXWindow") isEqual:parent]) ||
                !nearlySameFrame(axBounds(element), windowRect(child)) ||
                (![focus isEqual:parent] && ![focus isEqual:sheet])) return false;
            source = axApplication(pid, .1);
            if (!source) return false;
            BOOL stable = [attribute(source, @"AXFocusedWindow") isEqual:focus];
            CFRelease(source);
            active = NSWorkspace.sharedWorkspace.frontmostApplication.processIdentifier;
            if (stable && (active == getpid() ? atomic_load(&lastExternalApp) : active) == pid &&
                [top() isEqual:front]) *modal = true;
            return false;
        }
        AXUIElementRef app = axApplication(pid, .1);
        if (!app) return false;
        id window = attribute(app, @"AXFocusedWindow");
        id pinned = uniqueWindowForBounds(app, front, NO);
        CFRelease(app);
        if (![pinned isEqual:window] || CFGetTypeID((__bridge CFTypeRef)window) != AXUIElementGetTypeID()) return false;
        AXUIElementRef focused = (__bridge AXUIElementRef)window;
        pid_t actual = 0;
        if (AXUIElementGetPid(focused, &actual) != kAXErrorSuccess || actual != pid ||
            ![attribute(focused, @"AXRole") isEqual:@"AXWindow"]) return false;
        if (!dialogAttributesClear(focused, modal)) return false;

        app = axApplication(pid, .1);
        if (!app) return false;
        BOOL unchanged = [attribute(app, @"AXFocusedWindow") isEqual:window];
        CFRelease(app);
        active = NSWorkspace.sharedWorkspace.frontmostApplication.processIdentifier;
        return unchanged && (active == getpid() ? atomic_load(&lastExternalApp) : active) == pid;
    }
}

char *rd_selected_text(int pid, uint32_t wid, const char *expectedApp) {
    @autoreleasepool {
        if (pid <= 0 || pid == getpid() || !wid || !expectedApp || !AXIsProcessTrusted()) return NULL;
        NSString *owner = [NSString stringWithUTF8String:expectedApp];
        if (!owner.length) return NULL;
        AXUIElementRef app = axApplication(pid, .12);
        if (!app) return NULL;
        id window = attribute(app, @"AXFocusedWindow");
        id field = attribute(app, @"AXFocusedUIElement");
        NSString *text = nil;
        if (window && field && CFGetTypeID((__bridge CFTypeRef)window) == AXUIElementGetTypeID() &&
            CFGetTypeID((__bridge CFTypeRef)field) == AXUIElementGetTypeID() &&
            selectionMatches(app, pid, wid, owner, window, field)) {
            text = attribute((__bridge AXUIElementRef)field, @"AXSelectedText");
            // Up to two UTF-16 units per scalar. Rust checks the exact 120-scalar limit.
            if (![text isKindOfClass:NSString.class] || !text.length || text.length > 240 ||
                ![text dataUsingEncoding:NSUTF8StringEncoding] ||
                !selectionMatches(app, pid, wid, owner, window, field)) text = nil;
        }
        CFRelease(app);
        return text ? encoded(@[text]) : NULL;
    }
}

// Find the single visible browser window on a requested display when another
// app (such as Terminal) sits side-by-side higher in Z-order. Never guess if
// multiple browser windows exist on that display.
static NSDictionary *uniqueDisplayBrowser(uint32_t display) {
    RDDisplaySnapshot screens = captureDisplays();
    NSDictionary *found = nil;
    for (NSDictionary *entry in visibleWindows()) {
        if (displayForRectCached(windowRect(entry), &screens) != display) continue;
        NSDictionary *info = windowInfo(entry);
        if (!info) continue;
        pid_t pid = [info[@"pid"] intValue];
        NSRunningApplication *app = [NSRunningApplication runningApplicationWithProcessIdentifier:pid];
        if (!isBrowserBundle(app.bundleIdentifier)) continue;
        if (found) return nil;
        found = info;
    }
    return found;
}

// Chrome's suggestions and other transient browser panels can be listed
// before the selected document's window. Match only normal browser windows.
static id displayBrowserWindow(AXUIElementRef app, pid_t pid, uint32_t display,
                               NSDictionary **matched) {
    NSDictionary *topOnDisplay = displayTop(display);
    if ([topOnDisplay[@"pid"] intValue] != pid) {
        NSDictionary *onlyBrowser = uniqueDisplayBrowser(display);
        if (!onlyBrowser || [onlyBrowser[@"pid"] intValue] != pid) return nil;
    }
    RDDisplaySnapshot screens = captureDisplays();
    for (NSDictionary *entry in visibleWindows()) {
        if ([entry[(id)kCGWindowOwnerPID] intValue] != pid ||
            displayForRectCached(windowRect(entry), &screens) != display) continue;
        NSDictionary *candidate = windowInfo(entry);
        if (!candidate) continue;
        id window = standardWindowForBounds(app, candidate);
        if (window) {
            if (matched) *matched = candidate;
            return window;
        }
    }
    return nil;
}

char *rd_browser_page(bool readLinks, uint32_t display) {
    @autoreleasepool {
        if (!AXIsProcessTrusted() || (display && !CGDisplayIsActive(display))) return NULL;
        NSDictionary *front = display ? displayTop(display) : browserFront();
        pid_t pid = [front[@"pid"] intValue];
        NSRunningApplication *browser = [NSRunningApplication runningApplicationWithProcessIdentifier:pid];
        if (display && !isBrowserBundle(browser.bundleIdentifier)) {
            front = uniqueDisplayBrowser(display);
            pid = [front[@"pid"] intValue];
            browser = [NSRunningApplication runningApplicationWithProcessIdentifier:pid];
        }
        pid_t active = NSWorkspace.sharedWorkspace.frontmostApplication.processIdentifier;
        if ((!display && active != pid && active != getpid()) || !isBrowserBundle(browser.bundleIdentifier)) return NULL;
        AXUIElementRef app = axApplication(pid, .10);
        prepareTree(app, pid);
        id window = display ? displayBrowserWindow(app, pid, display, &front) : attribute(app, @"AXFocusedWindow");
        if (!window) { CFRelease(app); return NULL; }
        AXUIElementRef focused = (__bridge AXUIElementRef)window;
        NSString *title = validText(attribute(focused, @"AXTitle"));
        if (atomic_load(&incognitoShieldOn) && browserWindowIsPrivate(focused)) {
            CFRelease(app);
            return NULL;
        }
        id document = nil;
        NSString *address = @"";
        NSArray *tabs = @[];
        NSMutableArray *queue = [NSMutableArray arrayWithObject:window];
        CFAbsoluteTime start = CFAbsoluteTimeGetCurrent();
        for (NSUInteger i = 0; i < queue.count && i < 320 && CFAbsoluteTimeGetCurrent() - start < .25; i++) {
            id node = queue[i];
            AXUIElementRef element = (__bridge AXUIElementRef)node;
            NSArray *values = browserAttributes(element);
            if (values.count != 3) continue;
            NSString *role = validText(values[0]);
            if ([role isEqual:@"AXWebArea"]) {
                if (!document) {
                    document = node;
                    address = browserAddress(values[2]);
                }
                if (tabs.count) break;
                continue;
            }
            NSArray *children = [values[1] isKindOfClass:NSArray.class] ? values[1] : @[];
            if ([role isEqual:@"AXTabGroup"]) {
                NSArray *found = browserTabs(element, children);
                if (found.count) tabs = found;
                if (document && tabs.count) break;
            }
            if ([role isEqual:@"AXToolbar"] || [role isEqual:@"AXMenuBar"] ||
                [role isEqual:@"AXRadioButton"] || [role isEqual:@"AXTab"]) continue;
            for (id child in children) {
                if (queue.count >= 480) break;
                [queue addObject:child];
            }
        }
        NSArray *links = nil;
        bool restricted = false;
        NSString *scheme = [NSURL URLWithString:address].scheme.lowercaseString;
        if (readLinks && document && ([scheme isEqual:@"https"] || [scheme isEqual:@"http"])) {
            links = browserLinks(document, &restricted);
            if (![browserAddress(attribute((__bridge AXUIElementRef)document, @"AXURL")) isEqual:address])
                links = nil;
        }
        NSDictionary *current = nil;
        id selected = display ? displayBrowserWindow(app, pid, display, &current) : attribute(app, @"AXFocusedWindow");
        if (!display) current = browserFront();
        BOOL sameWindow = [current[@"id"] isEqual:front[@"id"]] && [selected isEqual:window];
        CFRelease(app);
        pid_t after = NSWorkspace.sharedWorkspace.frontmostApplication.processIdentifier;
        if (!sameWindow || (display ? after != active : (after != pid && after != getpid())))
            return NULL;
        if (readLinks) {
            os_unfair_lock_lock(&browserSourceLock);
            browserSourceWindow = links && !restricted ? window : nil;
            browserSourcePID = pid;
            browserSourceID = [front[@"id"] unsignedIntValue];
            browserSourceDisplay = display;
            browserSourceForeground = active;
            os_unfair_lock_unlock(&browserSourceLock);
        }
        NSMutableDictionary *info = [front mutableCopy];
        if (title.length) info[@"title"] = title;
        return encoded(@{@"window":info, @"document":address ?: @"", @"tabs":@(tabs.count), @"tab_ids":browserTabIDs(tabs, YES),
                         @"links":links ?: NSNull.null, @"restricted":@(restricted)});
    }
}

// Classification can last long enough for Chrome to select a different
// window. Restore only the captured window and its still-selected document.
bool rd_restore_browser_source(int pid, uint32_t wid, const char *document) {
    @autoreleasepool {
        pid_t active = NSWorkspace.sharedWorkspace.frontmostApplication.processIdentifier;
        os_unfair_lock_lock(&browserSourceLock);
        id source = browserSourcePID == pid && browserSourceID == wid ? browserSourceWindow : nil;
        uint32_t display = browserSourceDisplay;
        pid_t wasForeground = browserSourceForeground;
        os_unfair_lock_unlock(&browserSourceLock);
        if (!source) return false;
        if (display) {
            if (!CGDisplayIsActive(display) || (active != pid && active != wasForeground)) return false;
            AXUIElementRef app = axApplication(pid, .1);
            NSDictionary *front = nil;
            id selected = displayBrowserWindow(app, pid, display, &front);
            CFRelease(app);
            if (![selected isEqual:source] || [front[@"id"] unsignedIntValue] != wid) return false;
        } else if (active != pid && (active != getpid() || atomic_load(&lastExternalApp) != pid)) {
            return false;
        }
        AXUIElementRef window = (__bridge AXUIElementRef)source;
        NSString *expected = [NSString stringWithUTF8String:document];
        if (!expected.length || ![documentAddress(window) isEqual:expected]) return false;
        NSRunningApplication *browser = [NSRunningApplication runningApplicationWithProcessIdentifier:pid];
        if (!isBrowserBundle(browser.bundleIdentifier)) return false;
        if (NSWorkspace.sharedWorkspace.frontmostApplication.processIdentifier != active) return false;
        if (active != pid && display) {
            // Cooperative activation can report success while another app
            // keeps focus on the other display. Ask Launch Services to bring
            // the running browser forward, then verify the exact window.
            NSURL *bundle = browser.bundleURL;
            if (!bundle || [NSRunningApplication runningApplicationsWithBundleIdentifier:browser.bundleIdentifier].count != 1)
                return false;
            NSWorkspaceOpenConfiguration *config = [NSWorkspaceOpenConfiguration configuration];
            config.activates = YES;
            config.addsToRecentItems = NO;
            config.promptsUserIfNeeded = NO;
            dispatch_semaphore_t completed = dispatch_semaphore_create(0);
            __block BOOL activated = NO;
            [NSWorkspace.sharedWorkspace openApplicationAtURL:bundle configuration:config
                completionHandler:^(NSRunningApplication *target, NSError *error) {
                    activated = !error && target.processIdentifier == pid;
                    dispatch_semaphore_signal(completed);
                }];
            if (dispatch_semaphore_wait(completed, dispatch_time(DISPATCH_TIME_NOW, NSEC_PER_SEC)) || !activated)
                return false;
            pid_t foreground = NSWorkspace.sharedWorkspace.frontmostApplication.processIdentifier;
            if (foreground != pid && foreground != active) return false;
        } else if (active != pid && ![browser activateWithOptions:0]) {
            return false;
        }
        allowSlowAction(window);
        if (AXUIElementPerformAction(window, kAXRaiseAction) != kAXErrorSuccess) return false;
        AXUIElementSetAttributeValue(window, kAXMainAttribute, kCFBooleanTrue);
        for (unsigned i = 0; i < 16; i++) {
            active = NSWorkspace.sharedWorkspace.frontmostApplication.processIdentifier;
            if (active != pid && active != getpid() && (!display || active != wasForeground)) return false;
            NSDictionary *front = browserFront();
            if (active == pid && [front[@"pid"] intValue] == pid && [front[@"id"] unsignedIntValue] == wid)
                return true;
            usleep(15000);
        }
        return false;
    }
}
bool rd_place_launch(int pid, uint32_t wid, uint32_t display, const char *document) {
    @autoreleasepool {
        if (!AXIsProcessTrusted() || !wid || !CGDisplayIsActive(display) ||
            NSWorkspace.sharedWorkspace.frontmostApplication.processIdentifier != pid ||
            [top()[@"id"] unsignedIntValue] != wid)
            return false;
        AXUIElementRef app = axApplication(pid, .12);
        id focused = attribute(app, @"AXFocusedWindow");
        if (!focused) { CFRelease(app); return false; }
        AXUIElementRef window = (__bridge AXUIElementRef)focused;
        CGRect bounds = axBounds(window);
        NSString *expected = [NSString stringWithUTF8String:document];
        if (CGRectIsEmpty(bounds) || ![attribute(window, @"AXSubrole") isEqual:@"AXStandardWindow"] ||
            (atomic_load(&incognitoShieldOn) && browserWindowIsPrivate(window)) ||
            (expected.length && ![documentAddress(window) isEqual:expected])) {
            CFRelease(app);
            return false;
        }
        if (displayForRect(bounds) == display) { CFRelease(app); return true; }
        __block CGRect work = CGRectNull;
        onMain(^{
            CGFloat height = CGRectGetHeight(CGDisplayBounds(CGMainDisplayID()));
            for (NSScreen *screen in NSScreen.screens) {
                if (screenID(screen) != display) continue;
                NSRect usable = screen.visibleFrame;
                work = CGRectMake(NSMinX(usable), height - NSMaxY(usable), NSWidth(usable), NSHeight(usable));
                break;
            }
        });
        if (CGRectIsNull(work) || [top()[@"id"] unsignedIntValue] != wid ||
            ![attribute(app, @"AXFocusedWindow") isEqual:focused] ||
            NSWorkspace.sharedWorkspace.frontmostApplication.processIdentifier != pid) {
            CFRelease(app);
            return false;
        }
        CGPoint position = CGPointMake(work.origin.x + MAX(0, (work.size.width - bounds.size.width) / 2),
                                       work.origin.y + MAX(0, (work.size.height - bounds.size.height) / 2));
        AXValueRef value = AXValueCreate(kAXValueCGPointType, &position);
        allowSlowAction(window);
        bool moved = value && AXUIElementSetAttributeValue(window, kAXPositionAttribute, value) == kAXErrorSuccess;
        if (value) CFRelease(value);
        for (int attempt = 0; moved && attempt < 12; attempt++) {
            if (![attribute(app, @"AXFocusedWindow") isEqual:focused] ||
                NSWorkspace.sharedWorkspace.frontmostApplication.processIdentifier != pid) break;
            if (displayForRect(axBounds(window)) == display) { CFRelease(app); return true; }
            usleep(10000);
        }
        CFRelease(app);
        return false;
    }
}
char *rd_browser_executable(const char *bundle) {
    @autoreleasepool {
        NSURL *url = [NSWorkspace.sharedWorkspace URLForApplicationWithBundleIdentifier:
                      [NSString stringWithUTF8String:bundle]];
        NSString *executable = url ? [NSBundle bundleWithURL:url].executablePath : nil;
        return executable ? encoded(@[executable]) : NULL;
    }
}
static NSArray *attributeNames(void) {
    static NSArray *names;
    static dispatch_once_t once;
    dispatch_once(&once, ^{
      names = @[
          @"AXRole", @"AXSubrole", @"AXTitle", @"AXDescription", @"AXValue", @"AXPosition", @"AXSize",
          @"AXEnabled", @"AXChildren", @"AXHelp", @"AXPlaceholderValue", @"AXURL"
      ];
    });
    return names;
}
static NSArray *readAttributesStatus(AXUIElementRef e, AXError *status) {
    CFArrayRef values = NULL;
    *status = AXUIElementCopyMultipleAttributeValues(e, (__bridge CFArrayRef)attributeNames(), 0, &values);
    if (*status != kAXErrorSuccess) return nil;
    return CFBridgingRelease(values);
}
static NSArray *readAttributes(AXUIElementRef e) {
    AXError status;
    return readAttributesStatus(e, &status);
}
// After a user-authorized Grok submission, only the selected X document
// of the same browser can supply a public post. Never switch tabs or take focus.
char *rd_post_info(int pid) {
    @autoreleasepool {
        NSRunningApplication *browser = [NSRunningApplication runningApplicationWithProcessIdentifier:pid];
        if (!browser || !AXIsProcessTrusted())
            return NULL;
        AXUIElementRef app = axApplication(pid, .12);
        id win = attribute(app, @"AXFocusedWindow");
        CFRelease(app);
        if (!win)
            return NULL;
        AXUIElementRef window = (__bridge AXUIElementRef)win;
        if (atomic_load(&incognitoShieldOn) && browserWindowIsPrivate(window)) return NULL;
        NSString *title = validText(attribute(window, @"AXTitle"));
        if ([title localizedCaseInsensitiveContainsString:@"private"] ||
            [title localizedCaseInsensitiveContainsString:@"incognito"])
            return NULL;
        NSString *url = documentAddress(window);
        if (![url hasPrefix:@"https://x.com/"])
            return NULL;
        return encoded(
            @{@"app" : browser.localizedName ?: @"",
              @"pid" : @(pid),
              @"title" : title,
              @"document" : url});
    }
}
static os_unfair_lock enhancedLock = OS_UNFAIR_LOCK_INIT;
static struct {
    pid_t pid;
    BOOL webTree;
} enhancedApps[32];
static BOOL pidEnhanced(pid_t pid, BOOL *webTree) {
    BOOL found = NO;
    os_unfair_lock_lock(&enhancedLock);
    for (int i = 0; i < 32; i++) {
        if (enhancedApps[i].pid == pid) {
            found = YES;
            if (webTree) *webTree = enhancedApps[i].webTree;
        } else if (enhancedApps[i].pid > 0 && kill(enhancedApps[i].pid, 0) != 0) {
            enhancedApps[i].pid = 0;
        }
    }
    os_unfair_lock_unlock(&enhancedLock);
    return found;
}
static void rememberEnhanced(pid_t pid, BOOL webTree) {
    static int next = 0;
    os_unfair_lock_lock(&enhancedLock);
    int slot = -1;
    for (int i = 0; i < 32 && slot < 0; i++)
        if (enhancedApps[i].pid == 0 || enhancedApps[i].pid == pid) slot = i;
    if (slot < 0) {
        slot = next;
        next = (next + 1) % 32;
    }
    enhancedApps[slot].pid = pid;
    enhancedApps[slot].webTree = webTree;
    os_unfair_lock_unlock(&enhancedLock);
}
// A toolbar is present long before the page it belongs to.
static BOOL windowTreeReady(id window) {
    if (!window) return NO;
    NSMutableArray *queue = [NSMutableArray arrayWithObject:window];
    CFAbsoluteTime start = CFAbsoluteTimeGetCurrent();
    for (NSUInteger i = 0; i < queue.count && i < 320 && CFAbsoluteTimeGetCurrent() - start < .15; i++) {
        NSArray *values = browserAttributes((__bridge AXUIElementRef)queue[i]);
        if (values.count != 3 || ![values[1] isKindOfClass:NSArray.class]) continue;
        if ([values[0] isEqual:@"AXWebArea"]) {
            if ([values[1] count]) return YES;
            continue;
        }
        [queue addObjectsFromArray:values[1]];
    }
    return NO;
}
static BOOL webTreeReady(AXUIElementRef app) {
    return windowTreeReady(attribute(app, @"AXFocusedWindow") ?: attribute(app, @"AXMainWindow"));
}
// Chrome and Electron build their page tree only when asked, and finish after
// the request returns. Enabling AX is per process, but each picked window
// can still be loading. Keep routine foreground actions on the fast path.
static BOOL requestTree(AXUIElementRef app, pid_t pid, BOOL picked) {
    BOOL webTree = NO;
    if (pidEnhanced(pid, &webTree)) return picked && webTree;
    AXError enhanced = AXUIElementSetAttributeValue(app, CFSTR("AXEnhancedUserInterface"), kCFBooleanTrue);
    AXError manual = AXUIElementSetAttributeValue(app, CFSTR("AXManualAccessibility"), kCFBooleanTrue);
    if (enhanced == kAXErrorCannotComplete || manual == kAXErrorCannotComplete) return NO;
    NSRunningApplication *owner = [NSRunningApplication runningApplicationWithProcessIdentifier:pid];
    webTree = manual == kAXErrorSuccess || isBrowserBundle(owner.bundleIdentifier);
    rememberEnhanced(pid, webTree);
    return webTree;
}
static void prepareTree(AXUIElementRef app, pid_t pid) {
    if (!requestTree(app, pid, NO)) return;
    CFAbsoluteTime start = CFAbsoluteTimeGetCurrent();
    while (!webTreeReady(app) && CFAbsoluteTimeGetCurrent() - start < 1.5) usleep(40000);
}
static double rectIoU(CGRect a, CGRect b) {
    CGRect inter = CGRectIntersection(a, b);
    if (CGRectIsEmpty(inter)) return 0.0;
    double ia = CGRectGetWidth(inter) * CGRectGetHeight(inter);
    double ua = CGRectGetWidth(a) * CGRectGetHeight(a) + CGRectGetWidth(b) * CGRectGetHeight(b) - ia;
    return ua > 0.0 ? ia / ua : 0.0;
}
// The Rust caller has already identified a browser. An absent window must not
// be replaced with another one. When several windows share the same frame,
// every one of them must be verified, so the match no longer matters.
static RDPrivacy privacyForBounds(AXUIElementRef app, CGRect expected) {
    NSArray *windows = attribute(app, @"AXWindows");
    if (CGRectIsEmpty(expected) || ![windows isKindOfClass:NSArray.class]) return RDPrivacyUnknown;
    RDPrivacy result = RDPrivacyUnknown;
    BOOL unread = NO;
    for (id entry in windows) {
        NSArray *values = readTogether((__bridge AXUIElementRef)entry, @[@"AXSubrole", @"AXPosition", @"AXSize"]);
        if (!values) { unread = YES; continue; }
        if (![values[0] isEqual:@"AXStandardWindow"] ||
            !nearlySameFrame(boundsOf(values[1], values[2]), expected)) continue;
        RDPrivacy one = windowPrivacy((__bridge AXUIElementRef)entry);
        if (one == RDPrivacyPrivate) return one;
        if (one == RDPrivacyUnknown) unread = YES;
        else result = one;
    }
    return unread ? RDPrivacyUnknown : result;
}
// 0: verified normal window. 1: private. 2: could not be verified.
int rd_window_private(int pid, double x, double y, double w, double h) {
    @autoreleasepool {
        if (!atomic_load(&incognitoShieldOn)) return RDPrivacyNormal;
        if (!AXIsProcessTrusted() || pid <= 0) return RDPrivacyUnknown;
        AXUIElementRef app = axApplication(pid, 0.12);
        if (!app) return RDPrivacyUnknown;
        RDPrivacy result = privacyForBounds(app, CGRectMake(x, y, w, h));
        if (result == RDPrivacyUnknown) {
            usleep(15000); // A window can close or finish opening between reads.
            result = privacyForBounds(app, CGRectMake(x, y, w, h));
        }
        CFRelease(app);
        return result;
    }
}
bool rd_textedit_stopped(void) {
    @autoreleasepool {
        NSArray *apps = [NSRunningApplication runningApplicationsWithBundleIdentifier:@"com.apple.TextEdit"];
        return apps && apps.count == 0;
    }
}

// A picker choice never uses focused-window or best-overlap fallback.
// Query only identity metadata until exactly one standard window matches.
static id pickedWindow(AXUIElementRef app, CGRect bounds) {
    NSArray *windows = attribute(app, @"AXWindows");
    if (![windows isKindOfClass:NSArray.class] || CGRectIsEmpty(bounds)) return nil;
    id selected = nil;
    for (id entry in windows) {
        if ([entry isEqual:(__bridge id)app]) return nil;
        AXUIElementRef element = (__bridge AXUIElementRef)entry;
        CGRect r = axBounds(element);
        if (CGRectIsEmpty(r)) return nil;
        if (!nearlySameFrame(r, bounds)) continue;
        if (selected || ![attribute(element, @"AXSubrole") isEqual:@"AXStandardWindow"]) return nil;
        selected = entry;
    }
    return selected;
}

// A monitored pick is read-only. Never enable manual accessibility or
// fall back to a focused window, even when the selected tree is unavailable.
static BOOL solePeer(AXUIElementRef app, id win) {
    id windows = attribute(app, @"AXWindows");
    return win && [windows isKindOfClass:NSArray.class] && [windows count] == 1 &&
        [windows[0] isEqual:win] && [attribute(app, @"AXHidden") isEqual:@NO] &&
        [attribute((__bridge AXUIElementRef)win, @"AXMinimized") isEqual:@NO] &&
        dialogAttributesClear((__bridge AXUIElementRef)win, NULL);
}

static NSString *progressContext(NSArray *values) {
    if (values.count != 4 || ([values[3] isKindOfClass:NSNumber.class] && [values[3] boolValue]))
        return nil;
    for (NSUInteger i = 0; i < 3; i++) {
        id value = values[i];
        if (![value isKindOfClass:NSNumber.class] || CFGetTypeID((__bridge CFTypeRef)value) == CFBooleanGetTypeID() ||
            !isfinite([value doubleValue]))
            return nil;
    }
    double low = [values[0] doubleValue], high = [values[1] doubleValue], current = [values[2] doubleValue];
    if (high <= low || current < low || current > high || !isfinite(high - low)) return nil;
    // Some providers use the minimum as a placeholder while estimating.
    if (current == low && ![values[3] isKindOfClass:NSNumber.class]) return nil;
    if (current == high) return [values[2] isEqualToNumber:values[1]] ? @"progress:100" : nil;
    double fraction = (current - low) / (high - low);
    if (fraction < .25) return @"progress:0";
    if (fraction < .50) return @"progress:25";
    if (fraction < .75) return @"progress:50";
    return @"progress:75";
}

static char *scanAX(int pid, double x, double y, double w, double h, const char *expectedPost, bool monitor, bool picked, bool icons, bool totals, bool feedback) {
    @autoreleasepool {
        if (!AXIsProcessTrusted())
            return NULL;
        AXUIElementRef app = axApplication(pid, 0.12);
        if (!app) return NULL;
        CGRect bounds = CGRectMake(x, y, w, h);
        id win = nil;
        BOOL applicationAsWindow = NO;
        if (picked) {
            // Electron may not list its windows until manual accessibility
            // is enabled. Never probe the focused window for readiness here.
            BOOL waitForTree = !monitor && requestTree(app, pid, YES);
            win = pickedWindow(app, bounds);
            if (monitor && !solePeer(app, win)) win = nil;
            if (win && waitForTree) {
                CFAbsoluteTime start = CFAbsoluteTimeGetCurrent();
                while (!windowTreeReady(win) && CFAbsoluteTimeGetCurrent() - start < 1.5) usleep(40000);
                id current = pickedWindow(app, bounds);
                if (!current || !CFEqual((__bridge CFTypeRef)win, (__bridge CFTypeRef)current)) win = nil;
            }
            if (!win) { CFRelease(app); return NULL; }
        } else {
            prepareTree(app, pid);
            win = attribute(app, @"AXFocusedWindow") ?: attribute(app, @"AXMainWindow");
            // A locked session can return the application itself as every window.
            applicationAsWindow = [win isEqual:(__bridge id)app];
            if (applicationAsWindow) win = nil;
        }
        // A busy application is not the same as one without any controls.
        BOOL unanswered = NO;
        NSString *pinnedPost = expectedPost ? [NSString stringWithUTF8String:expectedPost] : nil;
        NSString *pinnedAnalytics = [pinnedPost stringByAppendingString:@"/analytics"];
        if (picked) {
            CFRelease(app);
        } else if (expectedPost) {
            CFRelease(app);
            if (!win)
                return NULL;
            AXUIElementRef window = (__bridge AXUIElementRef)win;
            if (![pinnedPost hasPrefix:@"https://x.com/"] || ![pinnedPost containsString:@"/status/"] ||
                ![documentAddress(window) isEqual:pinnedPost])
                return NULL;
            bounds = axBounds(window);
        } else {
            CGRect candidate = win ? axBounds((__bridge AXUIElementRef)win) : CGRectZero;
            BOOL exact = win && fabs(candidate.origin.x - x) <= 4 && fabs(candidate.origin.y - y) <= 4 &&
                         fabs(candidate.size.width - w) <= 4 && fabs(candidate.size.height - h) <= 4;
            if (!exact) {
                id bestWin = (win && rectIoU(candidate, bounds) >= 0.80) ? win : nil;
                double bestScore = bestWin ? rectIoU(candidate, bounds) : 0.0;
                CFTypeRef listed = NULL;
                unanswered = AXUIElementCopyAttributeValue(app, kAXWindowsAttribute, &listed) == kAXErrorCannotComplete;
                NSArray *windows = CFBridgingRelease(listed);
                win = nil;
                for (id v in windows) {
                    if ([v isEqual:(__bridge id)app]) {
                        applicationAsWindow = YES;
                        continue;
                    }
                    CGRect frame = axBounds((__bridge AXUIElementRef)v);
                    if (fabs(frame.origin.x - x) <= 4 && fabs(frame.origin.y - y) <= 4 &&
                        fabs(frame.size.width - w) <= 4 && fabs(frame.size.height - h) <= 4) {
                        win = v;
                        break;
                    }
                    double iou = rectIoU(frame, bounds);
                    if (iou > bestScore && iou >= 0.80) {
                        bestScore = iou;
                        bestWin = v;
                    }
                }
                if (!win)
                    win = bestWin;
            }
            CFRelease(app);
        }
        if (!win && applicationAsWindow)
            return encoded(@{@"unread": @YES, @"partial": @YES, @"application_as_window": @YES});
        if (!win)
            return unanswered ? encoded(@{@"unread": @YES, @"partial": @YES}) : NULL;
        static NSSet *controls, *fields, *skipChildren, *containerRoles, *sceneRoles;
        static dispatch_once_t setsOnce;
        dispatch_once(&setsOnce, ^{
            controls = [NSSet setWithArray:@[
                @"AXButton", @"AXCheckBox", @"AXRadioButton", @"AXLink", @"AXMenuButton", @"AXMenuItem",
                @"AXPopUpButton", @"AXTab", @"AXDisclosureTriangle", @"AXIncrementor", @"AXSwitch", @"AXSlider",
                @"AXCell", @"AXRow", @"AXComboBox", @"AXTextField", @"AXTextArea", @"AXSearchField"
            ]];
            fields = [NSSet setWithArray:@[ @"AXComboBox", @"AXTextField", @"AXTextArea", @"AXSearchField" ]];
            skipChildren = [NSSet setWithArray:@[
                @"AXMenuBar", @"AXMenu", @"AXScrollBar", @"AXSplitter", @"AXGrowArea",
                @"AXRuler", @"AXMatte", @"AXStaticText", @"AXImage"
            ]];
            sceneRoles = [NSSet setWithArray:@[
                @"AXDialog", @"AXSystemDialog", @"AXSheet", @"AXMenu", @"AXProgressIndicator",
                @"AXBusyIndicator", @"AXStaticText", @"AXStatus", @"AXAlert"
            ]];
            containerRoles = [NSSet setWithArray:@[
                @"AXWindow", @"AXWebArea", @"AXScrollArea", @"AXSplitGroup", @"AXTabGroup", @"AXSheet"
            ]];
        });
        NSMutableArray *signals = [NSMutableArray new];
        // The traversal number of the immediate parent is local to this scan.
        // Requiring siblings keeps evidence from crossing panes or nested groups.
        NSMutableArray *parents = icons ? [NSMutableArray arrayWithObject:@0] : nil;
        NSMutableArray *evidence = [NSMutableArray new];
        int actionReads = 0;
        int progressReads = 0;
        CGRect cullBounds = CGRectInset(bounds, -40, -40);
        NSMutableArray *stack = [NSMutableArray arrayWithObject:win], *targets = [NSMutableArray new],
                       *spans = [NSMutableArray new];
        NSMutableArray *values = [NSMutableArray new];
        NSDictionary *document = nil;
        NSString *xURL = @"";
        NSString *pageDigest = @"";
        NSUInteger documentDepth = 0;
        BOOL inDocument = NO;
        NSMutableArray *documentText = [NSMutableArray new];
        NSMutableArray *links = [NSMutableArray new], *pageText = [NSMutableArray new];
        NSMutableArray *postEngagement = [NSMutableArray new];
        NSUInteger engagementBudget = 0;
        BOOL draft = NO;
        int count = 0;
        BOOL secure = NO;
        BOOL rootBusy = NO;
        BOOL changed = NO;
        BOOL dropped = NO;
        BOOL blankTextEdit = NO;
        BOOL inexactTextArea = NO;
        CFAbsoluteTime start = CFAbsoluteTimeGetCurrent();
        while (stack.count > 0 && ++count <= 4000 && CFAbsoluteTimeGetCurrent() - start < .7) {
            id obj = stack.lastObject;
            [stack removeLastObject];
            if (stack.count < documentDepth) inDocument = NO;
            NSNumber *parent = parents.lastObject;
            [parents removeLastObject];
            AXError status = kAXErrorSuccess;
            NSArray *v = icons ? readTogether((__bridge AXUIElementRef)obj, attributeNames())
                               : readAttributesStatus((__bridge AXUIElementRef)obj, &status);
            if (feedback && obj == win && v.count < 11) {
                if (status != kAXErrorCannotComplete) return NULL;
                // Standard scans can use an approximate AX match. Never recover from one.
                AXUIElementRef owner = axApplication(pid, 0.12);
                if (!owner) return NULL;
                rootBusy = [win isEqual:pickedWindow(owner, bounds)] && solePeer(owner, win);
                CFRelease(owner);
                if (!rootBusy) return NULL;
            }
            if (v.count < 11) {
                // A view may replace its children while the tree is being read.
                // Missing elements cannot prove that a control disappeared.
                changed = YES;
                continue;
            }
            // A successful batch can still lose a subtree, label or geometry.
            // Missing optional attributes on an ordinary leaf are legitimate.
            if (feedback) {
                if (v.count != attributeNames().count || !validText(v[0]).length) dropped = YES;
                for (NSUInteger i = 0; i < v.count; i++) {
                    // AXHelp is a last-resort label. AXURL is never consumed for AXButton.
                    if ((i == 9 && validText(v[2]).length) || (i == 11 && [v[0] isEqual:@"AXButton"]))
                        continue;
                    id value = v[i];
                    AXValueRef ax = (__bridge AXValueRef)value;
                    if (CFGetTypeID(ax) == AXValueGetTypeID() && AXValueGetType(ax) == kAXValueAXErrorType) {
                        AXError error;
                        if (!AXValueGetValue(ax, kAXValueAXErrorType, &error) ||
                            (error != kAXErrorNoValue && error != kAXErrorAttributeUnsupported))
                            dropped = YES;
                    } else if (i == 8 && ![value isKindOfClass:NSArray.class]) {
                        dropped = YES;
                    }
                }
            }
            NSString *role = validText(v[0]);
            BOOL password = [validText(v[1]) isEqualToString:@"AXSecureTextField"];
            if (password) {
                secure = YES;
                continue;
            }
            BOOL editable = [fields containsObject:role];
            CGRect r = boundsOf(v[5], v[6]);
            BOOL visible = CGRectIntersectsRect(bounds, r);
            NSString *valText = validText(v[4]);
            if (totals) {
                // Exclude web content, editable values and clipped scroll containers.
                if (!role.length || editable || [role isEqual:@"AXWebArea"] ||
                    [role isEqual:@"AXScrollArea"] || [role isEqual:@"AXBusyIndicator"] ||
                    [role isEqual:@"AXProgressIndicator"]) return NULL;
                for (id value in @[v[2], v[3], v[4], v[9], v[10]]) {
                    if ([value isKindOfClass:NSString.class] && [value length] > 1600) return NULL;
                }
                if ([role isEqual:@"AXStaticText"] &&
                    (!visible || !CGRectContainsRect(bounds, r) || !valText.length ||
                     ![v[4] isEqual:valText])) return NULL;
            }
            // Missing or whitespace-only values are not evidence of an empty document.
            if (visible && [role isEqual:@"AXTextArea"] && [v[4] isKindOfClass:NSString.class] &&
                [v[4] length] == 0 &&
                [[NSRunningApplication runningApplicationWithProcessIdentifier:pid].bundleIdentifier
                    isEqual:@"com.apple.TextEdit"]) {
                blankTextEdit = !browserAddress(attribute((__bridge AXUIElementRef)win, @"AXDocument")).length;
            }
            // validText only trims and truncates. Keep the bounded value for secret
            // scanning, but never mistake it for exact TextEdit readback.
            if (visible && [role isEqual:@"AXTextArea"] && [v[4] isKindOfClass:NSString.class] &&
                [v[4] length] != valText.length)
                inexactTextArea = YES;
            // Values are inspected locally for secrets and never enter the model index.
            if (editable && visible && valText.length) {
                [values addObject:valText];
            }
            NSString *label = validText(v[2]);
            if (!label.length)
                label = validText(v[3]);
            if (!label.length)
                label = validText(v[10]);
            if (!label.length && !editable)
                label = valText;
            if (!label.length)
                label = validText(v[9]);
            // The root title was checked as window metadata. Its rect covers every row.
            if (totals && obj == win && [role isEqual:@"AXWindow"] && [label isEqual:validText(v[2])])
                label = @"";
            if (totals && [role isEqual:@"AXStaticText"] && ![label isEqual:valText]) return NULL;
            NSString *href = v.count > 11 && [v[11] isKindOfClass:NSURL.class]
                                 ? [v[11] absoluteString]
                                 : (v.count > 11 ? validText(v[11]) : @"");
            // Pin a single web area without exporting its address. Use the full
            // AXURL here because validText shortens long strings for display.
            if ([role isEqualToString:@"AXWebArea"] && visible) {
                id url = v.count > 11 ? v[11] : nil;
                NSString *address = [url isKindOfClass:NSURL.class] ? [url absoluteString] :
                                    ([url isKindOfClass:NSString.class] ? url : nil);
                NSData *bytes = [address dataUsingEncoding:NSUTF8StringEncoding];
                pageDigest = @"";
                if (!document && bytes.length && bytes.length <= UINT32_MAX) {
                    unsigned char hash[CC_SHA256_DIGEST_LENGTH];
                    CC_SHA256(bytes.bytes, (CC_LONG)bytes.length, hash);
                    pageDigest = [[NSData dataWithBytes:hash length:sizeof hash] base64EncodedStringWithOptions:0];
                }
            }
            if (!document && [role isEqualToString:@"AXWebArea"] && visible) {
                document = box(r);
                documentDepth = stack.count;
                inDocument = YES;
                if ([href hasPrefix:@"https://x.com/i/grok"] ||
                    ([href hasPrefix:@"https://x.com/"] && [href containsString:@"/status/"]))
                    xURL = href;
            }
            if (xURL.length && stack.count >= documentDepth) {
                // The timestamp of the selected post links to its exact canonical URL.
                // The engagement group follows it, before Share and the reply timeline.
                if (pinnedPost && [role isEqual:@"AXLink"] &&
                    ([href isEqual:pinnedAnalytics] || ([href isEqual:pinnedPost] &&
                     [label containsString:@" · "] && [label containsString:@":"])))
                    engagementBudget = 32;
                if ([label isEqual:@"Share post"])
                    engagementBudget = 0;
                if (engagementBudget && postEngagement.count < 12) {
                    engagementBudget--;
                    for (id val in @[v[2], v[3], v[4]]) {
                        NSString *candidate = validText(val);
                        NSString *lower = candidate.lowercaseString;
                        if (([lower containsString:@" like"] || [lower containsString:@" repost"] ||
                             [lower containsString:@" view"]) && ![postEngagement containsObject:candidate])
                            [postEngagement addObject:candidate];
                    }
                }
                if ([role isEqual:@"AXLink"] && [href hasPrefix:@"https://x.com/"] &&
                    [href containsString:@"/status/"] && links.count < 60)
                    [links addObject:href];
                if (editable && ![role isEqual:@"AXSearchField"] && valText.length && visible)
                    draft = YES;
                if ([role isEqual:@"AXStaticText"] && label.length && pageText.count < 450)
                    [pageText addObject:label];
            }
            // Keep status signals separate from clickable or selectable targets.
            // Normal navigation also needs the role of unpunctuated status
            // text. An untyped span alone might just be a file name.
            BOOL loadingText = !monitor && label.length && label.length <= 48 &&
                ([role isEqual:@"AXStaticText"] || [role isEqual:@"AXStatus"]) &&
                ([label.lowercaseString hasPrefix:@"loading"] || [label.lowercaseString hasPrefix:@"please wait"]);
            if ((monitor || loadingText) && visible && !editable) {
                NSString *signal = [sceneRoles containsObject:validText(v[1])] ? validText(v[1]) : role;
                BOOL text = [signal isEqual:@"AXStaticText"] || [signal isEqual:@"AXStatus"] || [signal isEqual:@"AXAlert"];
                if (monitor && [signal isEqual:@"AXProgressIndicator"] && progressReads < 4) {
                    // Read the whole range together. Even failed reads consume the scan budget.
                    progressReads++;
                    NSArray *keys = @[@"AXMinValue", @"AXMaxValue", @"AXValue", @"AXIndeterminate"];
                    CFArrayRef raw = NULL;
                    AXError error = AXUIElementCopyMultipleAttributeValues((__bridge AXUIElementRef)obj,
                        (__bridge CFArrayRef)keys, 0, &raw);
                    NSArray *range = CFBridgingRelease(raw);
                    NSMutableDictionary *bar = [@{@"role":signal, @"rect":box(r), @"label":@""} mutableCopy];
                    if (error == kAXErrorSuccess) bar[@"context"] = progressContext(range);
                    [signals addObject:bar];
                } else if ([sceneRoles containsObject:signal] && (!text || (label.length && label.length <= 48)))
                    [signals addObject:@{@"role":signal, @"rect":box(r), @"label":text ? label : @""}];
            }
            if (icons && visible && parent.integerValue != 0) {
                // Retain only sibling geometry for anything that cannot be selected.
                // A clipped, named, disabled or decorative view can still intervene.
                if (evidence.count >= 512) { dropped = YES; break; }
                BOOL inside = CGRectContainsRect(bounds, r);
                BOOL keep = inside && [role isEqual:@"AXStaticText"] && label.length;
                if (inside && !label.length && ([role isEqual:@"AXButton"] || [role isEqual:@"AXImage"]) &&
                    [controlRole(role, validText(v[1])) isEqual:role] && ![v[7] isEqual:@NO]) {
                    if (++actionReads > 64) { dropped = YES; break; }
                    CFArrayRef raw = NULL;
                    AXError status = AXUIElementCopyActionNames((__bridge AXUIElementRef)obj, &raw);
                    NSArray *actions = CFBridgingRelease(raw);
                    if (status != kAXErrorSuccess || !actions) dropped = YES;
                    if ([actions containsObject:@"AXPress"]) {
                        if (![v[7] isEqual:@YES]) dropped = YES;
                        else keep = YES;
                    }
                }
                [evidence addObject:@{@"role":keep ? role : @"blocker", @"rect":box(r), @"context":parent.stringValue}];
            }
            if ([controls containsObject:role] && visible &&
                !([v[7] isKindOfClass:NSNumber.class] && ![v[7] boolValue]) && (label.length || editable) &&
                targets.count < 240) {
                // Preserve explicit subroles. AXTabButton must not inherit AXTab click policy.
                role = controlRole(role, validText(v[1]));
                [targets addObject:@{
                    @"role" : role,
                    @"label" : label.length ? label : @"Text field",
                    @"rect" : box(r),
                    @"editable" : @(editable)
                }];
            } else if (label.length && spans.count < 2400) {
                // Index actual static values under the web area, never descriptions or toolbar labels.
                if ((inDocument || totals) && visible && [role isEqual:@"AXStaticText"] &&
                    [label isEqual:valText] && [v[4] isKindOfClass:NSString.class] && [v[4] isEqual:label])
                    [documentText addObject:@(spans.count)];
                [spans addObject:@{@"text" : label, @"rect" : box(r)}];
            }
            if ([v[8] isKindOfClass:NSArray.class] && ![skipChildren containsObject:role]) {
                BOOL offscreenLeafGroup = !xURL.length && r.size.width > 0 && r.size.height > 0 &&
                                          ![containerRoles containsObject:role] &&
                                          !CGRectIntersectsRect(cullBounds, r);
                if (totals && offscreenLeafGroup) return NULL;
                if (!offscreenLeafGroup) {
                    for (id child in [v[8] reverseObjectEnumerator]) {
                        if (stack.count < 6000) {
                            [stack addObject:child];
                            if (icons) [parents addObject:@(count)];
                        } else
                            dropped = YES;
                    }
                }
            }
        }
        if (picked && monitor) {
            AXUIElementRef again = axApplication(pid, 0.12);
            if (!again) return NULL;
            BOOL stable = solePeer(again, win);
            CFRelease(again);
            if (!stable) return NULL;
        }
        if (picked && !nearlySameFrame(axBounds((__bridge AXUIElementRef)win), bounds)) return NULL;
        NSString *title = validText(attribute((__bridge AXUIElementRef)win, @"AXTitle"));
        // Only a batch timeout with responsive window metadata can recover.
        if (rootBusy && !title.length) return NULL;
        return encoded(@{
            @"bounds":box(bounds),
            @"title" : title,
            @"targets" : targets,
            @"scene_signals" : signals,
            @"icon_evidence" : evidence,
            @"document" : document ?: NSNull.null,
            @"page_digest" : pageDigest,
            @"document_text" : documentText,
            @"x_page":@{@"url":xURL,@"links":links,@"text":pageText,@"draft":@(draft),
                        @"post_engagement":postEngagement},
            @"spans" : spans,
            @"values" : values,
            @"blank_textedit" : @(blankTextEdit),
            @"inexact_text_area" : @(inexactTextArea),
            @"secure" : @(secure),
            @"changed" : @(changed),
            @"root_busy" : @(rootBusy),
            // Part of the window was never read.
            @"partial" : (stack.count || dropped || spans.count >= 2400) ? @YES : @NO,
            // Everything was read. Controls past the limit are kept as text.
            @"many_controls" : targets.count >= 240 ? @YES : @NO
        });
    }
}

char *rd_ax(int pid, double x, double y, double w, double h, const char *expectedPost, bool monitor, bool picked) {
    return scanAX(pid, x, y, w, h, expectedPost, monitor, picked, false, false, false);
}

char *rd_click_ax(int pid, double x, double y, double w, double h, bool recovering) {
    // A recovery read never requests tree enablement or falls back to another window.
    return scanAX(pid, x, y, w, h, NULL, recovering, recovering, false, false, true);
}

// This path matches a single already-visible window. Never enable its tree.
char *rd_total_ax(int pid, double x, double y, double w, double h) {
    return scanAX(pid, x, y, w, h, NULL, true, true, false, true, false);
}

char *rd_icon_ax(int pid, double x, double y, double w, double h) {
    return scanAX(pid, x, y, w, h, NULL, true, false, true, false, false);
}

// One application window, screen pixels only. A new task cannot inherit an old frame.
// A short inactivity deadline also releases streams created by one-shot inspections.
@interface RDWindowStream : NSObject <SCStreamOutput, SCStreamDelegate>
@property(nonatomic, strong) NSCondition *lock;
@property(nonatomic, strong) SCStream *stream;
@property(nonatomic, strong) id latest;
@property(nonatomic, assign) CGWindowID windowID;
@property(nonatomic, assign) pid_t ownerPID;
@property(nonatomic, assign) size_t width;
@property(nonatomic, assign) size_t height;
@property(nonatomic, assign) BOOL stopped;
@property(nonatomic, assign) double refreshed;
@property(nonatomic, assign) unsigned long long ticket;
@end

@implementation RDWindowStream
- (instancetype)init {
    self = [super init];
    if (self)
        _lock = [NSCondition new];
    return self;
}
- (void)stream:(SCStream *)stream
    didOutputSampleBuffer:(CMSampleBufferRef)sample
                   ofType:(SCStreamOutputType)type {
    if (type != SCStreamOutputTypeScreen || !CMSampleBufferIsValid(sample))
        return;
    NSArray *info = (__bridge NSArray *)CMSampleBufferGetSampleAttachmentsArray(sample, false);
    NSNumber *value = info.firstObject[SCStreamFrameInfoStatus];
    if (!value)
        return;
    SCFrameStatus status = value.integerValue;
    [self.lock lock];
    if (!self.stopped) {
        if (status == SCFrameStatusComplete || status == SCFrameStatusStarted) {
            CVImageBufferRef frame = CMSampleBufferGetImageBuffer(sample);
            if (frame && CVPixelBufferGetWidth(frame) == self.width &&
                CVPixelBufferGetHeight(frame) == self.height) {
                self.latest = (__bridge id)frame;
                self.refreshed = NSProcessInfo.processInfo.systemUptime;
            }
        } else if (status == SCFrameStatusIdle) {
            if (self.latest)
                self.refreshed = NSProcessInfo.processInfo.systemUptime;
        } else {
            self.latest = nil;
        }
        [self.lock broadcast];
    }
    [self.lock unlock];
}
- (void)stream:(SCStream *)stream didStopWithError:(NSError *)error {
    [self.lock lock];
    self.stopped = YES;
    self.latest = nil;
    [self.lock broadcast];
    [self.lock unlock];
}
- (void)end {
    [self.lock lock];
    if (self.stopped) {
        [self.lock unlock];
        return;
    }
    self.stopped = YES;
    self.latest = nil;
    [self.lock broadcast];
    [self.lock unlock];
    [self.stream stopCaptureWithCompletionHandler:nil];
}
- (id)frame {
    [self.lock lock];
    if (!self.latest) {
        NSDate *deadline = [NSDate dateWithTimeIntervalSinceNow:.48];
        while (!self.stopped && !self.latest) {
            if (![self.lock waitUntilDate:deadline]) {
                [self.lock unlock];
                return nil;
            }
        }
    } else if (!self.stopped && NSProcessInfo.processInfo.systemUptime - self.refreshed > .25) {
        // Static windows stop emitting SCFrameStatusComplete frames. Wait briefly
        // for a fresh frame, then keep the valid latest buffer instead of tearing
        // down the stream and paying a cold fallback capture.
        NSDate *deadline = [NSDate dateWithTimeIntervalSinceNow:.016];
        [self.lock waitUntilDate:deadline];
    }
    id held = self.stopped ? nil : self.latest;
    [self.lock unlock];
    if (!held)
        return nil;
    CGImageRef cg = NULL;
    OSStatus status = VTCreateCGImageFromCVPixelBuffer((__bridge CVPixelBufferRef)held, NULL, &cg);
    if (status != noErr || !cg)
        return nil;
    return CFBridgingRelease(cg);
}
@end
static RDWindowStream *feed = nil;
void rd_release_capture(void) {
    @autoreleasepool {
        RDWindowStream *old = nil;
        @synchronized(RDWindowStream.class) {
            old = feed;
            feed = nil;
        }
        [old end];
    }
}
static id windowFrame(pid_t pid, CGWindowID wid, SCContentFilter *filter, SCStreamConfiguration *config) {
    static dispatch_queue_t screenQueue;
    static dispatch_once_t queueOnce;
    dispatch_once(&queueOnce, ^{
        screenQueue = dispatch_queue_create("app.reflexdesk.screen", DISPATCH_QUEUE_SERIAL);
    });
    RDWindowStream *current = nil;
    @synchronized(RDWindowStream.class) {
        if (feed && (feed.ownerPID != pid || feed.windowID != wid ||
                     feed.width != config.width || feed.height != config.height)) {
            [feed end];
            feed = nil;
        }
        if (!feed) {
            RDWindowStream *candidate = [RDWindowStream new];
            candidate.windowID = wid;
            candidate.ownerPID = pid;
            candidate.width = config.width;
            candidate.height = config.height;
            config.capturesAudio = NO;
            config.pixelFormat = kCVPixelFormatType_32BGRA;
            config.minimumFrameInterval = CMTimeMake(1, 30);
            config.queueDepth = 3;
            candidate.stream = [[SCStream alloc] initWithFilter:filter
                                                  configuration:config
                                                       delegate:candidate];
            if (![candidate.stream addStreamOutput:candidate
                                              type:SCStreamOutputTypeScreen
                                sampleHandlerQueue:screenQueue
                                             error:nil])
                return nil;
            [candidate.stream startCaptureWithCompletionHandler:^(NSError *error) {
              if (error)
                  [candidate stream:candidate.stream didStopWithError:error];
            }];
            feed = candidate;
        }
        current = feed;
        unsigned long long tag = ++current.ticket;
        __weak RDWindowStream *weak = current;
        dispatch_after(dispatch_time(DISPATCH_TIME_NOW, 12000 * NSEC_PER_MSEC),
                       dispatch_get_global_queue(QOS_CLASS_UTILITY, 0), ^{
                         RDWindowStream *old = weak;
                         if (!old)
                             return;
                         @synchronized(RDWindowStream.class) {
                             if (feed == old && old.ticket == tag) {
                                 feed = nil;
                                 [old end];
                             }
                         }
                       });
    }
    id result = [current frame];
    if (!result)
        rd_release_capture();
    return result;
}

static SCWindow *findWindow(pid_t pid, CGWindowID wid) API_AVAILABLE(macos(14.0)) {
    static SCWindow *cached;
    static CFAbsoluteTime stamp;
    @synchronized(SCWindow.class) {
        if (cached.windowID == wid && cached.owningApplication.processID == pid &&
            CFAbsoluteTimeGetCurrent() - stamp < 2.)
            return cached;
        dispatch_semaphore_t ready = dispatch_semaphore_create(0);
        __block SCWindow *found = nil;
        [SCShareableContent
            getShareableContentExcludingDesktopWindows:YES
                                   onScreenWindowsOnly:YES
                                     completionHandler:^(SCShareableContent *c, NSError *err) {
                                       (void)err;
                                       for (SCWindow *win in c.windows) {
                                           if (win.windowID == wid && win.owningApplication.processID == pid) {
                                               found = win;
                                               break;
                                           }
                                       }
                                       dispatch_semaphore_signal(ready);
                                     }];
        if (dispatch_semaphore_wait(ready, dispatch_time(DISPATCH_TIME_NOW, 1600 * NSEC_PER_MSEC)))
            return nil;
        cached = found;
        stamp = CFAbsoluteTimeGetCurrent();
        return cached;
    }
}
// Standard windows and buttons commonly omit AXContainsProtectedContent.
// A failed read is not evidence of safety. Text inputs need explicit clearance.
static BOOL sampleProtectionClear(AXUIElementRef element) {
    CFTypeRef raw = NULL;
    AXError status = AXUIElementCopyAttributeValue(element,
        (__bridge CFStringRef)NSAccessibilityContainsProtectedContentAttribute, &raw);
    id value = CFBridgingRelease(raw);
    if (status == kAXErrorSuccess) return [value isEqual:@NO];
    if (status != kAXErrorAttributeUnsupported && status != kAXErrorNoValue) return NO;
    NSString *role = attribute(element, @"AXRole");
    return role.length && ![role isEqual:@"AXTextField"] && ![role isEqual:@"AXTextArea"] &&
        ![role isEqual:@"AXComboBox"] && ![role isEqual:@"AXSearchField"];
}

// Sampling never follows Hover's last external app or resolves a popover
// to the window underneath it. Require the same focused AX object throughout.
static id sampleWindow(NSDictionary *expected, CGRect bounds) {
    pid_t pid = [expected[@"pid"] intValue];
    if (!CGPreflightScreenCaptureAccess() || !AXIsProcessTrusted() ||
        NSWorkspace.sharedWorkspace.frontmostApplication.processIdentifier != pid) return nil;
    __attribute__((objc_precise_lifetime)) id application = CFBridgingRelease(axApplication(pid, .1));
    if (!application) return nil;
    AXUIElementRef app = (__bridge AXUIElementRef)application;
    NSArray *windows = attribute(app, @"AXWindows");
    if (![windows isKindOfClass:NSArray.class]) return nil;
    id pin = nil;
    for (id entry in windows) {
        if (CFGetTypeID((__bridge CFTypeRef)entry) != AXUIElementGetTypeID()) return nil;
        AXUIElementRef element = (__bridge AXUIElementRef)entry;
        id position = attribute(element, @"AXPosition"), size = attribute(element, @"AXSize");
        CGRect rect;
        if (!position || !size || CFGetTypeID((__bridge CFTypeRef)position) != AXValueGetTypeID() ||
            CFGetTypeID((__bridge CFTypeRef)size) != AXValueGetTypeID() ||
            !AXValueGetValue((__bridge AXValueRef)position, kAXValueCGPointType, &rect.origin) ||
            !AXValueGetValue((__bridge AXValueRef)size, kAXValueCGSizeType, &rect.size) ||
            CGRectIsEmpty(rect)) return nil;
        if (!nearlySameFrame(rect, bounds)) continue;
        if (pin) return nil;
        pin = entry;
    }
    id control = attribute(app, @"AXFocusedUIElement");
    if (![pin isEqual:attribute(app, @"AXFocusedWindow")] || !control ||
        CFGetTypeID((__bridge CFTypeRef)control) != AXUIElementGetTypeID()) return nil;
    AXUIElementRef win = (__bridge AXUIElementRef)pin;
    AXUIElementRef field = (__bridge AXUIElementRef)control;
    pid_t actual = 0;
    if (AXUIElementGetPid(win, &actual) != kAXErrorSuccess || actual != pid ||
        AXUIElementGetPid(field, &actual) != kAXErrorSuccess || actual != pid ||
        (![control isEqual:pin] && ![attribute(field, @"AXWindow") isEqual:pin]) ||
        ![attribute(win, @"AXRole") isEqual:@"AXWindow"] ||
        ![attribute(win, @"AXSubrole") isEqual:@"AXStandardWindow"] ||
        ![attribute(win, @"AXModal") isEqual:@NO] || !dialogAttributesClear(win, NULL) ||
        [attribute(field, @"AXSubrole") isEqual:@"AXSecureTextField"] ||
        !sampleProtectionClear(field) || !sampleProtectionClear(win) ||
        browserWindowIsPrivate(win) || ![pin isEqual:attribute(app, @"AXFocusedWindow")] ||
        ![control isEqual:attribute(app, @"AXFocusedUIElement")]) return nil;

    if (!CGPreflightScreenCaptureAccess() || !AXIsProcessTrusted() ||
        NSWorkspace.sharedWorkspace.frontmostApplication.processIdentifier != pid) return nil;
    for (NSDictionary *entry in visibleWindows()) {
        if ([entry[(id)kCGWindowOwnerPID] intValue] != pid ||
            [entry[(id)kCGWindowLayer] intValue] != 0) continue;
        if (![windowInfo(entry) isEqual:expected] ||
            ![entry[(id)kCGWindowSharingState] isEqual:@(kCGWindowSharingReadOnly)]) return nil;
        return pin;
    }
    return nil;
}

static bool sampleRGB(CGImageRef image, uint8_t *rgb) {
    if (!image || CGImageGetWidth(image) != 96 || CGImageGetHeight(image) != 96) return false;
    uint8_t rgba[96 * 96 * 4] = {0};
    CGColorSpaceRef space = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
    if (!space) return false;
    CGContextRef ctx = CGBitmapContextCreate(rgba, 96, 96, 8, 96 * 4, space,
        kCGImageAlphaPremultipliedLast | kCGBitmapByteOrder32Big);
    CGColorSpaceRelease(space);
    if (!ctx) return false;
    CGContextDrawImage(ctx, CGRectMake(0, 0, 96, 96), image);
    CGContextRelease(ctx);
    for (size_t i = 0; i < 96 * 96; i++) memcpy(rgb + i * 3, rgba + i * 4, 3);
    return true;
}

void rd_prepare_button_vision(void) {
    @autoreleasepool { prepareButtonVision(); }
}

// Independent-window screenshots can include parts hidden behind another window.
bool rd_point_visible(pid_t pid, uint32_t wid, double x, double y, double w, double h) {
    @autoreleasepool {
        if (NSWorkspace.sharedWorkspace.frontmostApplication.processIdentifier != pid) return false;
        CGRect target = CGRectMake(x,y,w,h);
        RDDisplaySnapshot displays = captureDisplays();
        bool visible = false;
        for (uint32_t i = 0; i < displays.count; i++)
            if (CGRectContainsRect(displays.bounds[i], target)) visible = true;
        if (!visible) return false;
        for (NSDictionary *entry in visibleWindows()) {
            if ([entry[(id)kCGWindowNumber] unsignedIntValue] == wid)
                return [entry[(id)kCGWindowOwnerPID] intValue] == pid &&
                       CGRectContainsRect(windowRect(entry), target);
            if ([entry[(id)kCGWindowAlpha] doubleValue] > 0 &&
                CGRectIntersectsRect(windowRect(entry), target)) return false;
        }
        return false;
    }
}

bool rd_visual_sample(pid_t pid, uint32_t wid, const char *owner, const char *title,
                      double x, double y, double w, double h, uint8_t *rgb, size_t len, char **words, uint8_t mode) {
    @autoreleasepool {
        if (NSThread.isMainThread || pid <= 0 || pid == getpid() || !wid || !owner || !title ||
            (words ? (w < 44 || h < 22 || w > 4096 || h > 4096 || floor(w) != w || floor(h) != h)
                   : (!rgb || len != 96 * 96 * 3))) return false;
        if (@available(macOS 14.2, *)) {
            CGRect bounds = CGRectMake(x, y, w, h);
            NSDictionary *expected = @{@"pid": @(pid), @"id": @(wid), @"app": @(owner),
                                       @"title": @(title), @"bounds": box(bounds)};
            dispatch_time_t deadline = dispatch_time(DISPATCH_TIME_NOW, 2 * NSEC_PER_SEC);
            id pin = sampleWindow(expected, bounds);
            if (!pin) return false;
            __block SCWindow *target = nil;
            dispatch_semaphore_t listed = dispatch_semaphore_create(0);
            [SCShareableContent getShareableContentExcludingDesktopWindows:YES onScreenWindowsOnly:YES
                completionHandler:^(SCShareableContent *content, NSError *error) {
                    if (!error) for (SCWindow *win in content.windows) {
                        if (win.windowID != wid) continue;
                        if (target) { target = nil; break; }
                        target = win;
                    }
                    dispatch_semaphore_signal(listed);
                }];
            if (dispatch_semaphore_wait(listed, deadline) ||
                !target || target.owningApplication.processID != pid || !target.isOnScreen ||
                target.windowLayer != 0 || !CGRectEqualToRect(target.frame, bounds) ||
                ![(target.title ?: @"") isEqual:expected[@"title"]]) return false;
            SCContentFilter *filter = [[SCContentFilter alloc] initWithDesktopIndependentWindow:target];
            SCStreamConfiguration *config = [SCStreamConfiguration new];
            config.width = words ? (size_t)w : 96;
            config.height = words ? (size_t)h : 96;
            config.scalesToFit = YES;
            config.preservesAspectRatio = NO;
            config.showsCursor = NO;
            config.ignoreShadowsSingleWindow = YES;
            config.includeChildWindows = NO;
            if (!filter || ![sampleWindow(expected, bounds) isEqual:pin]) return false;

            // Only the waiting thread touches caller memory, even on a late completion.
            __block id frame = nil;
            dispatch_semaphore_t ready = dispatch_semaphore_create(0);
            [SCScreenshotManager captureImageWithFilter:filter configuration:config
                completionHandler:^(CGImageRef image, NSError *error) {
                    if (image && !error) frame = (__bridge id)image;
                    dispatch_semaphore_signal(ready);
                }];
            if (dispatch_semaphore_wait(ready, deadline) ||
                !frame || ![sampleWindow(expected, bounds) isEqual:pin]) return false;
            if (words) {
                NSArray *result = pointWords((__bridge CGImageRef)frame, bounds, mode);
                if (!result || ![sampleWindow(expected, bounds) isEqual:pin]) return false;
                *words = encoded(result);
                return *words != NULL;
            }
            return sampleRGB((__bridge CGImageRef)frame, rgb);
        }
        return false;
    }
}

static NSString *cgImageDigest(CGImageRef image) {
    CFDataRef raw = CGDataProviderCopyData(CGImageGetDataProvider(image));
    if (!raw) return @"";
    unsigned char hash[CC_SHA256_DIGEST_LENGTH];
    CC_SHA256(CFDataGetBytePtr(raw), (CC_LONG)MIN(CFDataGetLength(raw), (CFIndex)(16 * 1024 * 1024)), hash);
    CFRelease(raw);
    char hex[CC_SHA256_DIGEST_LENGTH * 2 + 1];
    static const char digits[] = "0123456789abcdef";
    for (int i = 0; i < CC_SHA256_DIGEST_LENGTH; i++) {
        hex[i * 2] = digits[hash[i] >> 4];
        hex[i * 2 + 1] = digits[hash[i] & 0x0f];
    }
    hex[CC_SHA256_DIGEST_LENGTH * 2] = 0;
    return [NSString stringWithUTF8String:hex];
}
// Say what stopped a capture. Only a missing grant is a permission problem.
static char *captureFailure(NSString *reason) { return encoded(@{@"error" : reason}); }
static char *capturePayload(CGImageRef image, NSArray *words, bool ocr, bool needJpeg) {
    // A later check may ask for the picture when the first one did not. Compare
    // the same pixels either way, never a digest with an encoded picture.
    NSString *digest = ocr || !needJpeg ? cgImageDigest(image) : @"";
    if (!needJpeg)
        return encoded(@{@"jpeg" : @"", @"digest" : digest, @"words" : words});
    NSMutableData *data = [NSMutableData new];
    CGImageDestinationRef dest = CGImageDestinationCreateWithData((__bridge CFMutableDataRef)data,
                                                                  CFSTR("public.jpeg"), 1, NULL);
    if (!dest)
        return captureFailure(@"image");
    CGImageDestinationAddImage(dest, image,
        (__bridge CFDictionaryRef)@{(id)kCGImageDestinationLossyCompressionQuality : @.62});
    BOOL ok = CGImageDestinationFinalize(dest);
    CFRelease(dest);
    if (!ok)
        return captureFailure(@"image");
    return encoded(@{@"jpeg" : [data base64EncodedStringWithOptions:0], @"digest" : digest, @"words" : words});
}
char *rd_capture(pid_t pid, unsigned int wid, double x, double y, double w, double h, bool ocr, bool needJpeg) {
    @autoreleasepool {
        if (pid <= 0 || pid == getpid() || !wid) return captureFailure(@"window");
        BOOL active = NO;
        @synchronized(RDWindowStream.class) {
            active = feed && feed.ownerPID == pid && feed.windowID == wid;
        }
        if (!active && !CGPreflightScreenCaptureAccess())
            return captureFailure(@"permission");
        if (@available(macOS 14.0, *)) {
            SCWindow *window = findWindow(pid, wid);
            if (!window)
                return captureFailure(CGPreflightScreenCaptureAccess() ? @"window" : @"permission");
            SCContentFilter *filter = [[SCContentFilter alloc] initWithDesktopIndependentWindow:window];
            SCStreamConfiguration *config = [SCStreamConfiguration new];
            double scale = MIN(1., (ocr ? 1560. : 940.) / MAX(w, h));
            config.width = (size_t)round(w * scale);
            config.height = (size_t)round(h * scale);
            config.showsCursor = NO;
            config.ignoreShadowsSingleWindow = YES;
            config.scalesToFit = YES;
            if (@available(macOS 14.2, *)) {
                config.includeChildWindows = NO;
            }
            __block id owner = ocr ? nil : windowFrame(pid, wid, filter, config);
            if (!owner) {
                dispatch_semaphore_t ready = dispatch_semaphore_create(0);
                [SCScreenshotManager captureImageWithFilter:filter
                                              configuration:config
                                          completionHandler:^(CGImageRef image, NSError *error) {
                                            (void)error;
                                            if (image)
                                                owner = (__bridge id)image;
                                            dispatch_semaphore_signal(ready);
                                          }];
                if (dispatch_semaphore_wait(ready, dispatch_time(DISPATCH_TIME_NOW, 2 * NSEC_PER_SEC)) ||
                    !owner)
                    return captureFailure(CGPreflightScreenCaptureAccess() ? @"image" : @"permission");
            }
            CGImageRef image = (__bridge CGImageRef)owner;
            NSArray *words = ocr ? visionWords(image, x, y, w, h) : @[];
            if (!words) return captureFailure(@"ocr");
            return capturePayload(image, words, ocr, needJpeg);
        }
        return captureFailure(@"image");
    }
}

static const int64_t rdTag = 0x52444658;
static CFMachPortRef eventTap;
static _Atomic bool listening = false;
static void (*inputHandler)(bool);
// Plain movement, in points. Without a handler any movement counts as input.
static void (*moveHandler)(double, double);
void rd_on_move(void (*callback)(double, double)) { moveHandler = callback; }
static CGEventRef receive(CGEventTapProxy proxy, CGEventType type, CGEventRef event, void *context) {
    (void)proxy;
    (void)context;
    if (type == kCGEventTapDisabledByTimeout || type == kCGEventTapDisabledByUserInput) {
        atomic_store(&listening, false);
        inputHandler(false);
        if (eventTap) {
            CGEventTapEnable(eventTap, true);
            atomic_store(&listening, CGEventTapIsEnabled(eventTap));
        }
        return event;
    }
    if (CGEventGetIntegerValueField(event, kCGEventSourceUserData) == rdTag)
        return event;
    if (type == kCGEventMouseMoved && moveHandler) {
        moveHandler(CGEventGetDoubleValueField(event, kCGMouseEventDeltaX),
                    CGEventGetDoubleValueField(event, kCGMouseEventDeltaY));
        return event;
    }
    bool esc = type == kCGEventKeyDown && CGEventGetIntegerValueField(event, kCGKeyboardEventKeycode) == 53;
    if (esc && CGEventGetIntegerValueField(event, kCGKeyboardEventAutorepeat))
        return event;
    inputHandler(esc);
    return event;
}
void rd_listen(void (*callback)(bool)) {
    @autoreleasepool {
        // A background readiness check must not initiate an OS permission
        // request. Only a user pressing the setup shortcut should do that.
        if (!AXIsProcessTrusted() && !CGPreflightListenEventAccess())
            return;
        inputHandler = callback;
        CGEventMask mask = CGEventMaskBit(kCGEventMouseMoved) | CGEventMaskBit(kCGEventKeyDown) |
                           CGEventMaskBit(kCGEventLeftMouseDown) | CGEventMaskBit(kCGEventRightMouseDown) |
                           CGEventMaskBit(kCGEventLeftMouseDragged) | CGEventMaskBit(kCGEventOtherMouseDown) |
                           CGEventMaskBit(kCGEventScrollWheel) | CGEventMaskBit(kCGEventFlagsChanged);
        eventTap = CGEventTapCreate(kCGSessionEventTap, kCGHeadInsertEventTap, kCGEventTapOptionListenOnly,
                                    mask, receive, NULL);
        if (!eventTap)
            return;
        CFRunLoopSourceRef source = CFMachPortCreateRunLoopSource(NULL, eventTap, 0);
        if (source) {
            CFRunLoopRef loop = CFRunLoopGetCurrent();
            CFRunLoopAddSource(loop, source, kCFRunLoopCommonModes);
            CGEventTapEnable(eventTap, true);
            atomic_store(&listening, CGEventTapIsEnabled(eventTap));
            // A port invalidated across sleep or a permissions change may never
            // receive the disabled callback. Let the shell attach a fresh tap.
            while (atomic_load(&listening) && CFMachPortIsValid(eventTap) && CGEventTapIsEnabled(eventTap)) {
                @autoreleasepool {
                    SInt32 reason = CFRunLoopRunInMode(kCFRunLoopDefaultMode, 0.5, false);
                    if (reason == kCFRunLoopRunFinished || reason == kCFRunLoopRunStopped)
                        break;
                }
            }
            if (atomic_exchange(&listening, false))
                inputHandler(false);
            CFRunLoopRemoveSource(loop, source, kCFRunLoopCommonModes);
            CFRelease(source);
        }
        CFMachPortInvalidate(eventTap);
        CFRelease(eventTap);
        eventTap = NULL;
    }
}
bool rd_listening(void) { return atomic_load(&listening); }
bool rd_drive_ready(void) { return rd_listening() && AXIsProcessTrusted(); }
int rd_permissions(void) {
    @autoreleasepool {
        bool active = rd_listening();
        return (CGPreflightScreenCaptureAccess() ? 1 : 0) | (AXIsProcessTrusted() ? 2 : 0) |
               (active ? 4 : 0) | ((active || CGPreflightListenEventAccess()) ? 16 : 0) |
               ([AVCaptureDevice authorizationStatusForMediaType:AVMediaTypeAudio] ==
                        AVAuthorizationStatusAuthorized
                    ? 8
                    : 0);
    }
}
void rd_request(int kind) {
    @autoreleasepool {
        dispatch_async(dispatch_get_main_queue(), ^{
          if (kind == 1) {
              CGRequestScreenCaptureAccess();
          } else if (kind == 2) {
              AXIsProcessTrustedWithOptions((__bridge CFDictionaryRef)
                                                @{(__bridge NSString *)kAXTrustedCheckOptionPrompt : @YES});
          } else if (kind == 3) {
              CGRequestListenEventAccess();
          } else if (kind == 4) {
              [AVCaptureDevice requestAccessForMediaType:AVMediaTypeAudio
                                       completionHandler:^(BOOL ok) {
                                         (void)ok;
                                       }];
          }
        });
    }
}
static BOOL windowVisible(int pid, unsigned int wid) {
    for (NSDictionary *entry in visibleWindows()) {
        if ([entry[(id)kCGWindowOwnerPID] intValue] == pid &&
            [entry[(id)kCGWindowNumber] unsignedIntValue] == wid)
            return YES;
    }
    return NO;
}
bool rd_focus(int pid, unsigned int wid) {
    @autoreleasepool {
        if (!windowVisible(pid, wid))
            return false;
        // A closing confirmation card may still be finishing orderOut on the main
        // thread when focus restoration begins. Wait briefly for a clean handoff.
        for (int wait = 0; wait < 15; wait++) {
            NSRunningApplication *front = NSWorkspace.sharedWorkspace.frontmostApplication;
            if (!front) {
                usleep(8000);
                continue;
            }
            if (front.processIdentifier == pid)
                return [top()[@"id"] unsignedIntValue] == wid;
            if (front.processIdentifier != getpid())
                return false;
            if ([top()[@"id"] unsignedIntValue] == wid)
                break;
            usleep(8000);
        }
        if ([top()[@"id"] unsignedIntValue] != wid)
            return false;
        NSRunningApplication *front = NSWorkspace.sharedWorkspace.frontmostApplication;
        if (front.processIdentifier == pid)
            return true;
        if (front.processIdentifier != getpid())
            return false;
        NSRunningApplication *target = [NSRunningApplication runningApplicationWithProcessIdentifier:pid];
        if (!target)
            return false;
        // macOS may decline an activation that the active app did not offer.
        for (int attempt = 0; attempt < 3; attempt++) {
            if ([top()[@"id"] unsignedIntValue] != wid)
                return false;
            onMain(^{
                [NSApp yieldActivationToApplication:target];
                [target activateWithOptions:0];
            });
            for (int i = 0; i < 100; i++) {
                pid_t now = NSWorkspace.sharedWorkspace.frontmostApplication.processIdentifier;
                if (now == pid)
                    return [top()[@"id"] unsignedIntValue] == wid;
                if (now != getpid())
                    return false;
                usleep(4000);
            }
        }
        return false;
    }
}
static bool systemPlane(NSDictionary *info, CGPoint point) {
    int layer = [info[(id)kCGWindowLayer] intValue];
    if (layer != 20 && layer != 21 && layer != 23 && layer != 24)
        return false;
    CGDirectDisplayID display = 0;
    uint32_t count = 0;
    if (CGGetDisplaysWithPoint(point, 1, &display, &count) != kCGErrorSuccess || count != 1)
        return false;
    pid_t owner = [info[(id)kCGWindowOwnerPID] intValue];
    NSRunningApplication *app = [NSRunningApplication runningApplicationWithProcessIdentifier:owner];
    return requiresSystemHitTest(layer, windowRect(info), CGDisplayBounds(display),
                                 app.bundleIdentifier, app.bundleURL.path);
}

// While the pointer rests on the last target, Quartz may list its sprite as a
// window above every app. Require the system executable and the cursor layer.
// The hit still needs independent confirmation from Accessibility and AppKit.
static bool systemCursor(NSDictionary *info) {
    if ([info[(id)kCGWindowLayer] intValue] != CGWindowLevelForKey(kCGCursorWindowLevelKey) ||
        ![info[(id)kCGWindowOwnerName] isEqual:@"Window Server"])
        return false;
    pid_t owner = [info[(id)kCGWindowOwnerPID] intValue];
    if (owner <= 0)
        return false;
    static _Atomic pid_t cachedWsPid = 0;
    if (atomic_load(&cachedWsPid) == owner)
        return true;
    char path[PROC_PIDPATHINFO_MAXSIZE] = {0};
    if (proc_pidpath(owner, path, sizeof(path)) <= 0)
        return false;
    NSString *executable = [NSString stringWithUTF8String:path];
    bool ok = [executable hasPrefix:@"/System/Library/"] &&
              [executable.lastPathComponent isEqual:@"WindowServer"];
    if (ok)
        atomic_store(&cachedWsPid, owner);
    return ok;
}

// Require the other, disabled half of Finder's navigation group. A lone
// custom toolbar item with a matching name cannot establish navigation.
static bool finderHistoryPair(NSString *name, NSArray *peer) {
    if (peer.count < 11 || ![peer[0] isEqual:@"AXButton"] || ![peer[7] isEqual:@NO]) return false;
    NSString *other = validText(peer[2]);
    if (!other.length) other = validText(peer[3]);
    if (!other.length) other = validText(peer[9]);
    NSArray *back = @[@"back", @"go back"], *forward = @[@"forward", @"go forward"];
    return ([back containsObject:name.lowercaseString] && [forward containsObject:other.lowercaseString]) ||
           ([forward containsObject:name.lowercaseString] && [back containsObject:other.lowercaseString]);
}

// Quartz uses top-left coordinates. AppKit uses the lower-left corner of
// the primary screen, including for points on a secondary display.
// A window-level hit alone cannot distinguish a row from an overlapping toolbar.
bool rd_gesture_target(int pid, const char *role, const char *label, double x, double y, double w, double h, bool finderHistory) {
    @autoreleasepool {
        AXUIElementRef system = AXUIElementCreateSystemWide();
        if (!system) return false;
        AXUIElementRef hit = NULL;
        CGRect expected = CGRectMake(x, y, w, h);
        AXError status = AXUIElementCopyElementAtPosition(system, CGRectGetMidX(expected), CGRectGetMidY(expected), &hit);
        CFRelease(system);
        id node = CFBridgingRelease(hit);
        pid_t owner = -1;
        if (status != kAXErrorSuccess || !node || AXUIElementGetPid((__bridge AXUIElementRef)node, &owner) != kAXErrorSuccess || owner != pid)
            return false;
        // A label can be the deepest hit inside a row, cell or link. Never
        // climb through another actionable control to justify the gesture.
        NSArray *v = nil;
        NSString *wanted = [NSString stringWithUTF8String:role];
        for (int depth = 0; ; depth++) {
            AXUIElementRef element = (__bridge AXUIElementRef)node;
            v = readAttributes(element);
            if (v.count < 11 || ([v[7] isKindOfClass:NSNumber.class] && ![v[7] boolValue]))
                return false;
            NSString *kind = controlRole(validText(v[0]), validText(v[1]));
            if ([kind isEqual:wanted] && CGRectEqualToRect(boundsOf(v[5], v[6]), expected)) break;
            if (depth >= 8 || ![@[@"AXStaticText", @"AXImage", @"AXGroup", @"AXCell"] containsObject:kind])
                return false;
            CFArrayRef actions = NULL;
            AXError result = AXUIElementCopyActionNames(element, &actions);
            NSArray *names = CFBridgingRelease(actions);
            if (result != kAXErrorSuccess || !names || names.count) return false;
            node = attribute(element, @"AXParent");
            if (!node || CFGetTypeID((__bridge CFTypeRef)node) != AXUIElementGetTypeID() ||
                AXUIElementGetPid((__bridge AXUIElementRef)node, &owner) != kAXErrorSuccess || owner != pid)
                return false;
        }
        NSString *name = validText(v[2]);
        if (!name.length) name = validText(v[3]);
        if (!name.length) name = validText(v[10]);
        if (!name.length) name = validText(v[4]);
        if (!name.length) name = validText(v[9]);
        if (![name isEqual:[NSString stringWithUTF8String:label]]) return false;
        bool toolbar = false;
        if (finderHistory) {
            char path[PROC_PIDPATHINFO_MAXSIZE] = {0};
            if (proc_pidpath(pid, path, sizeof(path)) <= 0 ||
                strcmp(path, "/System/Library/CoreServices/Finder.app/Contents/MacOS/Finder") ||
                ![wanted isEqual:@"AXButton"] || ![v[7] isEqual:@YES]) return false;
            id group = attribute((__bridge AXUIElementRef)node, @"AXParent");
            if (!group || CFGetTypeID((__bridge CFTypeRef)group) != AXUIElementGetTypeID()) return false;
            NSArray *pair = attribute((__bridge AXUIElementRef)group, @"AXChildren");
            if (![pair isKindOfClass:NSArray.class] || pair.count != 2 || ![pair containsObject:node]) return false;
            id peer = [pair[0] isEqual:node] ? pair[1] : pair[0];
            if (CFGetTypeID((__bridge CFTypeRef)peer) != AXUIElementGetTypeID() ||
                !finderHistoryPair(name, readAttributes((__bridge AXUIElementRef)peer))) return false;
        }
        for (int depth = 0; depth < 48; depth++) {
            node = attribute((__bridge AXUIElementRef)node, @"AXParent");
            if (!node || CFGetTypeID((__bridge CFTypeRef)node) != AXUIElementGetTypeID()) return false;
            AXUIElementRef parent = (__bridge AXUIElementRef)node;
            NSString *parentRole = validText(attribute(parent, @"AXRole"));
            if (!parentRole.length) return false;
            if ([parentRole isEqual:@"AXWindow"]) return !finderHistory || toolbar;
            if (finderHistory) {
                if ([parentRole isEqual:@"AXToolbar"]) toolbar = true;
                else if (![parentRole isEqual:@"AXGroup"] && ![parentRole isEqual:@"AXSplitGroup"])
                    return false;
            }
            if (([parentRole isEqual:@"AXScrollArea"] || [parentRole isEqual:@"AXWebArea"]) &&
                !CGRectContainsRect(axBounds(parent), expected)) return false;
        }
        return false;
    }
}
static bool pointReaches(int pid, unsigned int window, CGPoint point) {
    AXUIElementRef system = AXUIElementCreateSystemWide();
    if (!system)
        return false;
    // A timeout on this reference would change the limit for every later read.
    AXUIElementRef target = NULL;
    AXError status = AXUIElementCopyElementAtPosition(system, point.x, point.y, &target);
    CFRelease(system);
    if (status != kAXErrorSuccess || !target)
        return false;
    pid_t owner = -1;
    AXError result = AXUIElementGetPid(target, &owner);
    CFRelease(target);
    if (result != kAXErrorSuccess || owner != pid)
        return false;
    __block BOOL exact = NO;
    void (^check)(void) = ^{
        (void)[NSApplication sharedApplication];
        NSPoint p = NSMakePoint(point.x, CGRectGetMaxY(CGDisplayBounds(CGMainDisplayID())) - point.y);
        exact = [NSWindow windowNumberAtPoint:p belowWindowWithWindowNumber:0] == window;
    };
    if (NSThread.isMainThread)
        check();
    else
        dispatch_sync(dispatch_get_main_queue(), check);
    return exact && NSWorkspace.sharedWorkspace.frontmostApplication.processIdentifier == pid;
}
static bool floatingPanelNeedsProof(int layer, pid_t owner, pid_t target) {
    return layer == NSFloatingWindowLevel && owner > 0 && owner != getpid() && owner != target;
}

int rd_hit(int pid, unsigned int wid, double x, double y) {
    @autoreleasepool {
        if (!atomic_load(&listening))
            return 1;
        if (NSWorkspace.sharedWorkspace.frontmostApplication.processIdentifier != pid)
            return 2;
        CGPoint p = CGPointMake(x, y);
        bool verifyPoint = false;
        for (NSDictionary *d in visibleWindows()) {
            if ([d[(id)kCGWindowAlpha] doubleValue] < .05 || !CGRectContainsPoint(windowRect(d), p))
                continue;
            if ([d[(id)kCGWindowNumber] unsignedIntValue] == wid &&
                [d[(id)kCGWindowOwnerPID] intValue] == pid)
                return verifyPoint && !pointReaches(pid, wid, p) ? 7 : 0;
            // A separate floating panel can ignore mouse events just like a
            // recorder above the status bar. Both AX and AppKit must confirm
            // the recipient. Ordinary windows and same-app panels still block.
            int layer = [d[(id)kCGWindowLayer] intValue];
            pid_t owner = [d[(id)kCGWindowOwnerPID] intValue];
            if (systemCursor(d) || systemPlane(d, p) ||
                (owner != getpid() && layer >= 25) || floatingPanelNeedsProof(layer, owner, pid)) {
                verifyPoint = true;
                continue;
            }
            if ([d[(id)kCGWindowOwnerPID] intValue] == getpid()) {
                NSInteger wnum = [d[(id)kCGWindowNumber] integerValue];
                NSInteger knownOverlay = atomic_load(&overlayWindowNumber);
                if (knownOverlay > 0 && wnum == knownOverlay)
                    continue;
                __block BOOL through = NO;
                void (^inspect)(void) = ^{
                    NSWindow *w = [NSApp windowWithWindowNumber:wnum];
                    through = w && w.ignoresMouseEvents;
                };
                if (NSThread.isMainThread)
                    inspect();
                else
                    dispatch_sync(dispatch_get_main_queue(), inspect);
                if (through)
                    continue;
                return 3;
            }
            if ([d[(id)kCGWindowLayer] intValue] >= 0)
                return [d[(id)kCGWindowOwnerPID] intValue] == pid ? 4 : 5;
        }
        return 6;
    }
}
// Keys go to the focused window of the front app, wherever the pointer is.
// 0: ready. 1: no input monitor. 2: another app is in front. 4: another window
// of this app would receive them.
static BOOL typingReaches(pid_t pid, uint32_t wid, NSArray *windows, BOOL (^focus)(CGRect *)) {
    for (NSDictionary *d in windows) {
        if ([d[(id)kCGWindowOwnerPID] intValue] != pid || !windowInfo(d)) continue;
        if ([d[(id)kCGWindowNumber] unsignedIntValue] == wid) return YES;
        CGRect focused = CGRectZero;
        if (!mayBeTransient(d, windows) || !focus(&focused)) return NO;
        return [underTransient(d, windows, focused)[(id)kCGWindowNumber] unsignedIntValue] == wid;
    }
    return NO;
}
int rd_key_ready(int pid, uint32_t wid) {
    @autoreleasepool {
        if (!atomic_load(&listening)) return 1;
        if (NSWorkspace.sharedWorkspace.frontmostApplication.processIdentifier != pid) return 2;
        if (!typingReaches(pid, wid, visibleWindows(), ^BOOL(CGRect *frame) { return focusedFrame(pid, frame); }))
            return 4;
        return NSWorkspace.sharedWorkspace.frontmostApplication.processIdentifier == pid ? 0 : 2;
    }
}
// A single accessibility edit avoids racing WebKit or Chrome when a textarea
// grows. Bind both the write and the readback to the focused Grok document.
int rd_grok_prompt(int pid, const uint16_t *chars, int count, bool insert) {
    @autoreleasepool {
        if (!atomic_load(&listening) ||
            NSWorkspace.sharedWorkspace.frontmostApplication.processIdentifier != pid)
            return -1;
        AXUIElementRef app = axApplication(pid, 0.15);
        id field = attribute(app, @"AXFocusedUIElement"), window = attribute(app, @"AXFocusedWindow");
        CFRelease(app);
        if (!field || !window)
            return 0;
        if (![documentAddress((__bridge AXUIElementRef)window) isEqual:@"https://x.com/i/grok"])
            return -1;
        AXUIElementRef el = (__bridge AXUIElementRef)field;
        if (![validText(attribute(el, @"AXRole")) isEqual:@"AXTextArea"])
            return 0;
        NSString *label = validText(attribute(el, @"AXPlaceholderValue"));
        if (!label.length)
            label = validText(attribute(el, @"AXDescription"));
        if (!label.length)
            label = validText(attribute(el, @"AXTitle"));
        if (![label.lowercaseString containsString:@"ask"] &&
            ![label.lowercaseString containsString:@"grok"] &&
            ![label.lowercaseString containsString:@"what do you want to know"])
            return -1;
        NSString *prompt = [[NSString alloc] initWithCharacters:chars length:count];
        id current = attribute(el, @"AXValue");
        if (![current isKindOfClass:NSString.class])
            return 0;
        if (!insert)
            return [prompt isEqual:validText(current)] ? 1 : 0;
        if (validText(current).length)
            return -1;
        return 1;
    }
}
// A field that already had focus proves nothing about a click elsewhere.
// Remember it before the click, then remember the field the click reached.
static os_unfair_lock focusLock = OS_UNFAIR_LOCK_INIT;
static id focusBefore, focusReached;
static void setFocusMarks(id before, id reached) {
    os_unfair_lock_lock(&focusLock);
    id oldBefore = focusBefore, oldReached = focusReached;
    focusBefore = before;
    focusReached = reached;
    os_unfair_lock_unlock(&focusLock);
    (void)oldBefore; (void)oldReached;
}
void rd_mark_focus(int pid) {
    @autoreleasepool {
        AXUIElementRef app = axApplication(pid, 0.1);
        id field = attribute(app, @"AXFocusedUIElement");
        CFRelease(app);
        setFocusMarks(field, nil);
    }
}
static BOOL fieldAccepts(id field, CGRect frame, CGPoint point) {
    os_unfair_lock_lock(&focusLock);
    id before = focusBefore, reached = focusReached;
    os_unfair_lock_unlock(&focusLock);
    // Editors such as Google Docs type into a tiny hidden field. It cannot be
    // a different field that the user can see.
    BOOL proxy = frame.size.width <= 2 || frame.size.height <= 2;
    if (![field isEqual:reached] && !proxy && !CGRectContainsPoint(CGRectInset(frame, -4, -4), point) &&
        [field isEqual:before]) return NO;
    setFocusMarks(before, field);
    return YES;
}
bool rd_text_focus(int pid, double x, double y) {
    @autoreleasepool {
        if (!atomic_load(&listening) ||
            NSWorkspace.sharedWorkspace.frontmostApplication.processIdentifier != pid)
            return false;
        AXUIElementRef app = axApplication(pid, 0.1);
        id field = attribute(app, @"AXFocusedUIElement");
        CFRelease(app);
        if (!field)
            return false;
        AXUIElementRef el = (__bridge AXUIElementRef)field;
        static NSArray *focusAttrs;
        static NSSet *textRoles, *groupRoles;
        static dispatch_once_t focusOnce;
        dispatch_once(&focusOnce, ^{
            focusAttrs = @[ @"AXSubrole", @"AXRole", @"AXPosition", @"AXSize" ];
            textRoles = [NSSet setWithArray:@[ @"AXTextField", @"AXTextArea", @"AXComboBox", @"AXSearchField" ]];
            groupRoles = [NSSet setWithArray:@[ @"AXWebArea", @"AXGroup" ]];
        });
        CFArrayRef vals = NULL;
        if (AXUIElementCopyMultipleAttributeValues(el, (__bridge CFArrayRef)focusAttrs, 0, &vals) != kAXErrorSuccess || !vals)
            return false;
        NSArray *arr = CFBridgingRelease(vals);
        if (arr.count < 4)
            return false;
        if ([validText(arr[0]) isEqualToString:@"AXSecureTextField"])
            return false;
        NSString *role = validText(arr[1]);
        if ([textRoles containsObject:role])
            return fieldAccepts(field, boundsOf(arr[2], arr[3]), CGPointMake(x, y));
        if ([groupRoles containsObject:role]) {
            CGRect r = boundsOf(arr[2], arr[3]);
            return r.size.width > 1 && r.size.height > 1 && CGRectContainsPoint(r, CGPointMake(x, y));
        }
        return false;
    }
}
static bool post(CGEventRef e) {
    if (!e)
        return false;
    CGEventSetIntegerValueField(e, kCGEventSourceUserData, rdTag);
    CGEventPost(kCGHIDEventTap, e);
    CFRelease(e);
    return true;
}
bool rd_mouse(int kind, double x, double y, int count) {
    CGEventType events[] = {kCGEventLeftMouseDown, kCGEventLeftMouseUp, kCGEventLeftMouseDragged};
    if (kind == 3 || kind == 4) {
        CGScrollEventUnit unit = kind == 4 ? kCGScrollEventUnitPixel : kCGScrollEventUnitLine;
        CGEventRef e = CGEventCreateScrollWheelEvent(NULL, unit, 1, count);
        if (e)
            CGEventSetLocation(e, CGPointMake(x, y));
        return post(e);
    }
    CGEventRef e = CGEventCreateMouseEvent(NULL, events[kind], CGPointMake(x, y), kCGMouseButtonLeft);
    if (e)
        CGEventSetIntegerValueField(e, kCGMouseEventClickState, count);
    return post(e);
}
// mods bitmask: 1=Command, 2=Control, 4=Option, 8=Shift.
bool rd_key_mods(int code, uint32_t mods, const uint16_t *value, int length) {
    CGEventRef down = CGEventCreateKeyboardEvent(NULL, code, true);
    CGEventRef up = CGEventCreateKeyboardEvent(NULL, code, false);
    if (!down || !up) {
        if (down)
            CFRelease(down);
        if (up)
            CFRelease(up);
        return false;
    }
    CGEventFlags flags = 0;
    if (mods & 1) flags |= kCGEventFlagMaskCommand;
    if (mods & 2) flags |= kCGEventFlagMaskControl;
    if (mods & 4) flags |= kCGEventFlagMaskAlternate;
    if (mods & 8) flags |= kCGEventFlagMaskShift;
    CGEventSetFlags(down, flags);
    CGEventSetFlags(up, 0);
    if (length > 0) {
        CGEventKeyboardSetUnicodeString(down, length, value);
        CGEventKeyboardSetUnicodeString(up, length, value);
    }
    post(down);
    post(up);
    return true;
}
bool rd_key(int code, bool command, const uint16_t *value, int length) {
    return rd_key_mods(code, command ? 1u : 0u, value, length);
}

static BOOL focusedBrowserMatchesWindow(int pid, uint32_t wid, id focused) {
    NSDictionary *front = browserFront();
    if ([front[@"pid"] intValue] == pid && [front[@"id"] unsignedIntValue] == wid)
        return YES;
    // A browser popover can precede its focused window in the window list.
    // Resolve the captured window and require an unambiguous AX match.
    for (NSDictionary *entry in visibleWindows()) {
        if ([entry[(id)kCGWindowNumber] unsignedIntValue] != wid ||
            [entry[(id)kCGWindowOwnerPID] intValue] != pid) continue;
        NSDictionary *pinned = windowInfo(entry);
        if (!pinned) return NO;
        AXUIElementRef app = axApplication(pid, .1);
        id expected = standardWindowForBounds(app, pinned);
        CFRelease(app);
        return [expected isEqual:focused];
    }
    return NO;
}

// Reuse the chrome tab group while the exact AX window stays focused.
// Closing tabs should never re-scan or read the selected web document.
static NSArray *focusedBrowserTabs(int pid, uint32_t wid, BOOL input) {
    static os_unfair_lock stripLock = OS_UNFAIR_LOCK_INIT;
    static id boundWindow, boundGroup;
    static pid_t boundPID;
    static uint32_t boundID;
    pid_t active = NSWorkspace.sharedWorkspace.frontmostApplication.processIdentifier;
    if ((active != pid && (active != getpid() || atomic_load(&lastExternalApp) != pid))
        || (input && !atomic_load(&listening))) return nil;
    AXUIElementRef app = axApplication(pid, .1);
    id window = attribute(app, @"AXFocusedWindow");
    CFRelease(app);
    if (!window) return nil;
    AXUIElementRef focused = (__bridge AXUIElementRef)window;
    if (input && ([attribute(focused, @"AXModal") isEqual:@YES] || [attribute(focused, @"AXSheets") count]))
        return nil;

    if (!focusedBrowserMatchesWindow(pid, wid, window)) return nil;
    NSRunningApplication *browser = [NSRunningApplication runningApplicationWithProcessIdentifier:pid];
    if (!isBrowserBundle(browser.bundleIdentifier)) return nil;
    if (atomic_load(&incognitoShieldOn) && browserWindowIsPrivate(focused)) return nil;

    os_unfair_lock_lock(&stripLock);
    id group = pid == boundPID && wid == boundID && [window isEqual:boundWindow] ? boundGroup : nil;
    os_unfair_lock_unlock(&stripLock);
    if (group) {
        NSArray *tabs = browserTabs((__bridge AXUIElementRef)group, nil);
        if (tabs.count) return tabs;
    }

    NSMutableArray *queue = [NSMutableArray arrayWithObject:window];
    CFAbsoluteTime start = CFAbsoluteTimeGetCurrent();
    for (NSUInteger i = 0; i < queue.count && i < 320 && CFAbsoluteTimeGetCurrent() - start < .25; i++) {
        id node = queue[i];
        AXUIElementRef element = (__bridge AXUIElementRef)node;
        NSArray *values = browserAttributes(element);
        if (values.count != 3) continue;
        NSString *role = validText(values[0]);
        if ([role isEqual:@"AXWebArea"] || [role isEqual:@"AXToolbar"] || [role isEqual:@"AXMenuBar"] ||
            [role isEqual:@"AXTab"] || [role isEqual:@"AXRadioButton"]) continue;
        NSArray *children = [values[1] isKindOfClass:NSArray.class] ? values[1] : @[];
        if ([role isEqual:@"AXTabGroup"]) {
            NSArray *tabs = browserTabs(element, children);
            if (tabs.count) {
                os_unfair_lock_lock(&stripLock);
                boundPID = pid;
                boundID = wid;
                boundWindow = window;
                boundGroup = node;
                os_unfair_lock_unlock(&stripLock);
                return tabs;
            }
        }
        NSUInteger room = 480 - queue.count;
        [queue addObjectsFromArray:[children subarrayWithRange:NSMakeRange(0, MIN(room, children.count))]];
    }
    return nil;
}

static BOOL browserTabSelected(id tab);

// Only inspect Chrome's native tab strip. Page buttons, keyboard focus and
// tab positions are never used to select a tab for this operation.
char *rd_chrome_close_target(int pid, uint32_t wid, const char *name, void **button) {
    @autoreleasepool {
        NSRunningApplication *app = [NSRunningApplication runningApplicationWithProcessIdentifier:pid];
        if (![app.bundleIdentifier isEqual:@"com.google.Chrome"]) return NULL;
        // A null name requests the unique selected tab, including duplicate titles.
        NSString *title = name ? [NSString stringWithUTF8String:name] : nil;
        if (name && !title.length) return NULL;
        NSArray *tabs = focusedBrowserTabs(pid, wid, YES);
        if (tabs.count < 2 || tabs.count > 256) return NULL;
        NSArray *ids = browserTabIDs(tabs, YES);
        if (ids.count != tabs.count) return NULL;
        NSUInteger match = NSNotFound;
        for (NSUInteger i = 0; i < tabs.count; ++i) {
            AXUIElementRef tab = (__bridge AXUIElementRef)tabs[i];
            if (![attribute(tab, @"AXSubrole") isEqual:@"AXTabButton"]) return NULL;
            if (!name) {
                if (browserTabSelected(tabs[i])) {
                    if (match != NSNotFound) return NULL;
                    match = i;
                }
                continue;
            }
            id label = attribute(tab, @"AXTitle");
            if (![label isKindOfClass:NSString.class] || ![label length]) return NULL;
            if ([title caseInsensitiveCompare:label] == NSOrderedSame) {
                if (match != NSNotFound) return NULL;
                match = i;
            }
        }
        if (match == NSNotFound) return NULL;
        AXUIElementRef tab = (__bridge AXUIElementRef)tabs[match];
        NSArray *children = attribute(tab, @"AXChildren");
        if (![children isKindOfClass:NSArray.class]) return NULL;
        id close = nil;
        for (id child in children) {
            if (CFGetTypeID((__bridge CFTypeRef)child) != AXUIElementGetTypeID()) return NULL;
            AXUIElementRef item = (__bridge AXUIElementRef)child;
            if (![attribute(item, @"AXRole") isEqual:@"AXButton"] ||
                ![attribute(item, @"AXTitle") isEqual:@"Close"]) continue;
            if (close || ![attribute(item, @"AXEnabled") isEqual:@YES]) return NULL;
            close = child;
        }
        if (!close) return NULL;
        CGRect rect = axBounds((__bridge AXUIElementRef)close);
        if (CGRectIsEmpty(rect) || !CGRectContainsRect(axBounds(tab), rect)) return NULL;
        char *data = encoded(@{@"tab":ids[match], @"ids":ids, @"rect":box(rect)});
        if (data && button) *button = (__bridge_retained void *)close;
        return data;
    }
}

// Consume the retained reference even if the Rust interlock rejected input.
bool rd_finish_chrome_close(void *button, int pid, bool press) {
    @autoreleasepool {
        id item = CFBridgingRelease(button);
        if (item) allowSlowAction((__bridge AXUIElementRef)item);
        return press && item && atomic_load(&listening) &&
               NSWorkspace.sharedWorkspace.frontmostApplication.processIdentifier == pid &&
               AXUIElementPerformAction((__bridge AXUIElementRef)item, kAXPressAction) == kAXErrorSuccess;
    }
}

// Bring one verified, non-private external window forward (even across
// displays or while another app like Terminal is frontmost in Voice mode).
bool rd_activate_window(int pid, uint32_t wid) {
    @autoreleasepool {
        if (!AXIsProcessTrusted() || pid <= 0 || !wid || pid == getpid()) return false;
        NSDictionary *targetInfo = nil;
        for (NSDictionary *entry in visibleWindows()) {
            if ([entry[(id)kCGWindowNumber] unsignedIntValue] == wid &&
                [entry[(id)kCGWindowOwnerPID] intValue] == pid) {
                targetInfo = windowInfo(entry);
                break;
            }
        }
        if (!targetInfo) return false;
        NSRunningApplication *target = [NSRunningApplication runningApplicationWithProcessIdentifier:pid];
        if (!target) return false;
        AXUIElementRef app = axApplication(pid, .15);
        id axWin = standardWindowForBounds(app, targetInfo);
        if (!axWin) { CFRelease(app); return false; }
        AXUIElementRef window = (__bridge AXUIElementRef)axWin;
        if (isBrowserBundle(target.bundleIdentifier) && atomic_load(&incognitoShieldOn) &&
            browserWindowIsPrivate(window)) {
            CFRelease(app);
            return false;
        }
        pid_t active = NSWorkspace.sharedWorkspace.frontmostApplication.processIdentifier;
        if (active == getpid()) {
            onMain(^{
                [NSApp yieldActivationToApplication:target];
                [target activateWithOptions:0];
            });
        } else if (active != pid) {
            NSURL *bundle = target.bundleURL;
            BOOL usedLaunchServices = NO;
            if (bundle && target.bundleIdentifier.length &&
                [NSRunningApplication runningApplicationsWithBundleIdentifier:target.bundleIdentifier].count == 1) {
                NSWorkspaceOpenConfiguration *config = [NSWorkspaceOpenConfiguration configuration];
                config.activates = YES;
                config.addsToRecentItems = NO;
                config.promptsUserIfNeeded = NO;
                dispatch_semaphore_t done = dispatch_semaphore_create(0);
                __block BOOL ok = NO;
                [NSWorkspace.sharedWorkspace openApplicationAtURL:bundle configuration:config
                    completionHandler:^(NSRunningApplication *appOut, NSError *err) {
                        ok = !err && appOut.processIdentifier == pid;
                        dispatch_semaphore_signal(done);
                    }];
                usedLaunchServices = !dispatch_semaphore_wait(done, dispatch_time(DISPATCH_TIME_NOW, NSEC_PER_SEC)) && ok;
            }
            if (!usedLaunchServices) {
                [target activateWithOptions:0];
            }
        }
        allowSlowAction(window);
        AXUIElementPerformAction(window, kAXRaiseAction);
        AXUIElementSetAttributeValue(window, kAXMainAttribute, kCFBooleanTrue);
        BOOL verified = NO;
        for (int i = 0; i < 25; i++) {
            pid_t nowPid = NSWorkspace.sharedWorkspace.frontmostApplication.processIdentifier;
            if (nowPid == pid) {
                NSDictionary *front = top();
                id focused = attribute(app, @"AXFocusedWindow");
                if ([front[@"pid"] intValue] == pid &&
                    ([front[@"id"] unsignedIntValue] == wid || [focused isEqual:axWin])) {
                    verified = YES;
                    break;
                }
                AXUIElementPerformAction(window, kAXRaiseAction);
                AXUIElementSetAttributeValue(window, kAXMainAttribute, kCFBooleanTrue);
            }
            usleep(16000);
        }
        CFRelease(app);
        return verified;
    }
}

static id findTabCloseButton(AXUIElementRef tab) {
    NSArray *children = attribute(tab, @"AXChildren");
    if (![children isKindOfClass:NSArray.class]) return nil;
    id close = nil;
    for (id child in children) {
        if (CFGetTypeID((__bridge CFTypeRef)child) != AXUIElementGetTypeID()) continue;
        AXUIElementRef item = (__bridge AXUIElementRef)child;
        if (![attribute(item, @"AXRole") isEqual:@"AXButton"]) continue;
        NSString *t = validText(attribute(item, @"AXTitle"));
        NSString *d = validText(attribute(item, @"AXDescription"));
        if (!([t isEqual:@"Close"] || [t isEqual:@"Close Tab"] ||
              [d isEqual:@"Close"] || [d isEqual:@"Close Tab"])) continue;
        if (![attribute(item, @"AXEnabled") isEqual:@YES]) continue;
        if (close) return nil;
        close = child;
    }
    return close;
}

static BOOL browserTabSelected(id tab);

// Complete ordered tab strip snapshot (local-only titles, unique IDs, selected flag, rects).
char *rd_browser_tab_strip_info(int pid, uint32_t wid) {
    @autoreleasepool {
        NSArray *tabs = focusedBrowserTabs(pid, wid, NO);
        if (!tabs.count || tabs.count > 256) return NULL;
        NSArray<NSNumber *> *ids = browserTabIDs(tabs, YES);
        if (ids.count != tabs.count) return NULL;
        NSDictionary *winInfo = nil;
        for (NSDictionary *entry in visibleWindows()) {
            if ([entry[(id)kCGWindowNumber] unsignedIntValue] == wid &&
                [entry[(id)kCGWindowOwnerPID] intValue] == pid) {
                winInfo = windowInfo(entry);
                break;
            }
        }
        if (!winInfo) return NULL;
        NSMutableArray *items = [NSMutableArray arrayWithCapacity:tabs.count];
        for (NSUInteger i = 0; i < tabs.count; i++) {
            id obj = tabs[i];
            AXUIElementRef tab = (__bridge AXUIElementRef)obj;
            NSString *title = validText(attribute(tab, @"AXTitle"));
            if (!title.length) title = validText(attribute(tab, @"AXDescription"));
            CGRect r = axBounds(tab);
            BOOL hasClose = findTabCloseButton(tab) != nil;
            [items addObject:@{
                @"id": ids[i],
                @"title": title ?: @"",
                @"selected": @(browserTabSelected(obj)),
                @"rect": box(r),
                @"has_close": @(hasClose),
            }];
        }
        return encoded(@{@"window": winInfo, @"tabs": items});
    }
}

// Dedicated non-closing tab selection via AXPress on the exact tab element.
bool rd_select_browser_tab(int pid, uint32_t wid, uint64_t tabID) {
    @autoreleasepool {
        if (!tabID || !atomic_load(&listening)) return false;
        if (NSWorkspace.sharedWorkspace.frontmostApplication.processIdentifier != pid) return false;
        NSArray *tabs = focusedBrowserTabs(pid, wid, YES);
        if (tabs.count < 2) return false;
        NSArray<NSNumber *> *ids = browserTabIDs(tabs, NO);
        NSUInteger idx = [ids indexOfObject:@(tabID)];
        if (idx == NSNotFound ||
            [ids indexOfObject:@(tabID) inRange:NSMakeRange(idx + 1, ids.count - idx - 1)] != NSNotFound)
            return false;
        AXUIElementRef tab = (__bridge AXUIElementRef)tabs[idx];
        allowSlowAction(tab);
        return AXUIElementPerformAction(tab, kAXPressAction) == kAXErrorSuccess;
    }
}

// Returns 1 if the tab's native Close button was pressed, 0 if no visible
// Close button exists on that tab (caller may fall back to verified select+Cmd+W),
// and -1 on hard error.
int rd_close_browser_tab_button(int pid, uint32_t wid, uint64_t tabID) {
    @autoreleasepool {
        if (!tabID || !atomic_load(&listening)) return -1;
        if (NSWorkspace.sharedWorkspace.frontmostApplication.processIdentifier != pid) return -1;
        NSArray *tabs = focusedBrowserTabs(pid, wid, YES);
        if (tabs.count < 2) return -1;
        NSArray<NSNumber *> *ids = browserTabIDs(tabs, NO);
        NSUInteger idx = [ids indexOfObject:@(tabID)];
        if (idx == NSNotFound ||
            [ids indexOfObject:@(tabID) inRange:NSMakeRange(idx + 1, ids.count - idx - 1)] != NSNotFound)
            return -1;
        AXUIElementRef tab = (__bridge AXUIElementRef)tabs[idx];
        id close = findTabCloseButton(tab);
        if (!close) return 0;
        CGRect rect = axBounds((__bridge AXUIElementRef)close);
        if (CGRectIsEmpty(rect)) return 0;
        if (rd_hit(pid, wid, CGRectGetMidX(rect), CGRectGetMidY(rect)) != 0) return -1;
        allowSlowAction((__bridge AXUIElementRef)close);
        return AXUIElementPerformAction((__bridge AXUIElementRef)close, kAXPressAction) == kAXErrorSuccess ? 1 : -1;
    }
}

// Centerline-locked horizontal drag to reorder a tab without detaching it.
bool rd_move_browser_tab(int pid, uint32_t wid, uint64_t tabID, uint32_t toIndex) {
    @autoreleasepool {
        if (!tabID || !atomic_load(&listening)) return false;
        if (NSWorkspace.sharedWorkspace.frontmostApplication.processIdentifier != pid) return false;
        NSArray *tabs = focusedBrowserTabs(pid, wid, YES);
        if (tabs.count < 2 || toIndex >= tabs.count) return false;
        NSArray<NSNumber *> *ids = browserTabIDs(tabs, NO);
        NSUInteger fromIndex = [ids indexOfObject:@(tabID)];
        if (fromIndex == NSNotFound || fromIndex == toIndex ||
            [ids indexOfObject:@(tabID) inRange:NSMakeRange(fromIndex + 1, ids.count - fromIndex - 1)] != NSNotFound)
            return false;
        CGRect srcRect = axBounds((__bridge AXUIElementRef)tabs[fromIndex]);
        CGRect dstRect = axBounds((__bridge AXUIElementRef)tabs[toIndex]);
        if (CGRectIsEmpty(srcRect) || CGRectIsEmpty(dstRect)) return false;
        double sy = CGRectGetMidY(srcRect);
        if (fabs(CGRectGetMidY(dstRect) - sy) > MAX(srcRect.size.height, 24.0)) return false;
        double sx = CGRectGetMidX(srcRect);
        double dx = (toIndex > fromIndex)
            ? (CGRectGetMaxX(dstRect) - MIN(8.0, dstRect.size.width * 0.2))
            : (CGRectGetMinX(dstRect) + MIN(8.0, dstRect.size.width * 0.2));
        if (rd_hit(pid, wid, sx, sy) != 0 || rd_hit(pid, wid, dx, sy) != 0) return false;

        CGEventRef move = CGEventCreateMouseEvent(NULL, kCGEventMouseMoved, CGPointMake(sx, sy), kCGMouseButtonLeft);
        if (!post(move)) return false;
        usleep(25000);
        if (!atomic_load(&listening) || NSWorkspace.sharedWorkspace.frontmostApplication.processIdentifier != pid) return false;
        if (!rd_mouse(0, sx, sy, 1)) return false;
        usleep(45000);
        const int steps = 18;
        double lastX = sx;
        BOOL interrupted = NO;
        for (int i = 1; i <= steps; i++) {
            if (!atomic_load(&listening) || NSWorkspace.sharedWorkspace.frontmostApplication.processIdentifier != pid) {
                interrupted = YES;
                break;
            }
            double f = (double)i / (double)steps;
            double nx = sx + (dx - sx) * f;
            if (!rd_mouse(2, nx, sy, 1)) {
                interrupted = YES;
                break;
            }
            lastX = nx;
            usleep(10000);
        }
        usleep(45000);
        rd_mouse(1, lastX, sy, 1);
        return !interrupted;
    }
}

// Detach the verified active tab using the browser's native menu item.
bool rd_detach_browser_tab(int pid, uint32_t wid, uint64_t tabID) {
    @autoreleasepool {
        if (!tabID || !atomic_load(&listening)) return false;
        if (NSWorkspace.sharedWorkspace.frontmostApplication.processIdentifier != pid) return false;
        NSArray *tabs = focusedBrowserTabs(pid, wid, YES);
        if (tabs.count < 2) return false;
        NSArray<NSNumber *> *ids = browserTabIDs(tabs, NO);
        NSUInteger idx = [ids indexOfObject:@(tabID)];
        if (idx == NSNotFound || !browserTabSelected(tabs[idx])) return false;

        AXUIElementRef app = axApplication(pid, .2);
        id menuBar = attribute(app, @"AXMenuBar");
        CFRelease(app);
        if (!menuBar) return false;
        NSArray *menus = attribute((__bridge AXUIElementRef)menuBar, @"AXChildren");
        if (![menus isKindOfClass:NSArray.class]) return false;
        for (id barItem in menus) {
            NSString *barTitle = validText(attribute((__bridge AXUIElementRef)barItem, @"AXTitle"));
            if (!([barTitle isEqual:@"Tab"] || [barTitle isEqual:@"Window"])) continue;
            NSArray *submenus = attribute((__bridge AXUIElementRef)barItem, @"AXChildren");
            for (id submenu in submenus) {
                NSArray *items = attribute((__bridge AXUIElementRef)submenu, @"AXChildren");
                if (![items isKindOfClass:NSArray.class]) continue;
                for (id item in items) {
                    AXUIElementRef el = (__bridge AXUIElementRef)item;
                    NSString *title = validText(attribute(el, @"AXTitle"));
                    if ([title isEqual:@"Move Tab to New Window"] &&
                        [attribute(el, @"AXEnabled") isEqual:@YES]) {
                        allowSlowAction(el);
                        return AXUIElementPerformAction(el, kAXPressAction) == kAXErrorSuccess;
                    }
                }
            }
        }
        return false;
    }
}

char *rd_browser_tab_strip(int pid, uint32_t wid) {
    @autoreleasepool {
        NSArray *tabs = focusedBrowserTabs(pid, wid, NO);
        return tabs.count ? encoded(browserTabIDs(tabs, YES)) : NULL;
    }
}

static id browserTabForClose(int pid, uint32_t wid, uint64_t tabID) {
    if (!tabID) return nil;
    NSArray *tabs = focusedBrowserTabs(pid, wid, YES);
    if (tabs.count < 2) return nil;
    NSArray *ids = browserTabIDs(tabs, NO);
    NSUInteger index = [ids indexOfObject:@(tabID)];
    if (index == NSNotFound || [ids indexOfObject:@(tabID) inRange:NSMakeRange(index + 1, ids.count - index - 1)] != NSNotFound)
        return nil;
    return tabs[index];
}

static BOOL browserTabSelected(id tab) {
    if (!tab) return NO;
    AXUIElementRef element = (__bridge AXUIElementRef)tab;
    return [attribute(element, @"AXValue") isEqual:@YES] ||
           [attribute(element, @"AXSelected") isEqual:@YES];
}

bool rd_select_browser_tab_for_close(int pid, uint32_t wid, uint64_t tabID) {
    @autoreleasepool {
        id tab = browserTabForClose(pid, wid, tabID);
        if (!tab) return false;
        pid_t active = NSWorkspace.sharedWorkspace.frontmostApplication.processIdentifier;
        if (active != pid) {
            if (!rd_activate_window(pid, wid)) return false;
            tab = browserTabForClose(pid, wid, tabID);
            if (!tab) return false;
        }
        if (NSWorkspace.sharedWorkspace.frontmostApplication.processIdentifier != pid) return false;
        allowSlowAction((__bridge AXUIElementRef)tab);
        if (!browserTabSelected(tab) &&
            AXUIElementPerformAction((__bridge AXUIElementRef)tab, kAXPressAction) != kAXErrorSuccess)
            return false;
        for (unsigned i = 0; i < 16; i++) {
            if (NSWorkspace.sharedWorkspace.frontmostApplication.processIdentifier != pid) return false;
            if (browserTabSelected(tab)) return true;
            usleep(10000);
        }
        return false;
    }
}

bool rd_verify_selected_browser_tab(int pid, uint32_t wid, uint64_t tabID) {
    @autoreleasepool {
        id tab = browserTabForClose(pid, wid, tabID);
        if (!browserTabSelected(tab)) return false;
        return NSWorkspace.sharedWorkspace.frontmostApplication.processIdentifier == pid;
    }
}

static NSURL *findAppURL(NSString *name) {
    NSString *clean = [name stringByTrimmingCharactersInSet:NSCharacterSet.whitespaceAndNewlineCharacterSet];
    if (!clean.length) return nil;
    NSFileManager *fm = NSFileManager.defaultManager;
    NSString *withExt = [clean.lowercaseString hasSuffix:@".app"] ? clean : [clean stringByAppendingString:@".app"];
    NSArray<NSString *> *roots = @[
        @"/Applications",
        @"/System/Applications",
        @"/System/Applications/Utilities",
        [NSHomeDirectory() stringByAppendingPathComponent:@"Applications"],
        @"/System/Library/CoreServices/Applications"
    ];
    for (NSString *root in roots) {
        NSString *direct = [root stringByAppendingPathComponent:withExt];
        if ([fm fileExistsAtPath:direct])
            return [NSURL fileURLWithPath:direct];
    }
    for (NSRunningApplication *app in NSWorkspace.sharedWorkspace.runningApplications) {
        if (app.localizedName && [app.localizedName caseInsensitiveCompare:clean] == NSOrderedSame && app.bundleURL)
            return app.bundleURL;
    }
    return nil;
}
bool rd_open_browser_tab(int pid, uint32_t wid, const char *urlStr) {
    @autoreleasepool {
        pid_t active = NSWorkspace.sharedWorkspace.frontmostApplication.processIdentifier;
        NSDictionary *front = browserFront();
        if ((active != pid && active != getpid()) || [front[@"pid"] intValue] != pid ||
            [front[@"id"] unsignedIntValue] != wid) return false;
        NSRunningApplication *browser = [NSRunningApplication runningApplicationWithProcessIdentifier:pid];
        NSURL *app = browser.bundleURL;
        NSURL *url = [NSURL URLWithString:[NSString stringWithUTF8String:urlStr]];
        if (!url || !app || !isBrowserBundle(browser.bundleIdentifier) ||
            [NSRunningApplication runningApplicationsWithBundleIdentifier:browser.bundleIdentifier].count != 1)
            return false;
        dispatch_semaphore_t completion = dispatch_semaphore_create(0);
        __block BOOL opened = NO;
        [NSWorkspace.sharedWorkspace openURLs:@[url] withApplicationAtURL:app
                                configuration:[NSWorkspaceOpenConfiguration configuration]
                            completionHandler:^(NSRunningApplication *target, NSError *error) {
                                opened = !error && target.processIdentifier == pid;
                                dispatch_semaphore_signal(completion);
                            }];
        // A delayed callback can still open the tab. Never retry the request.
        if (dispatch_semaphore_wait(completion, dispatch_time(DISPATCH_TIME_NOW, 2 * NSEC_PER_SEC)))
            return false;
        return opened;
    }
}
// 0 permits the command-line fallback, 1 accepted, -1 still pending.
int rd_open_url(const char *urlStr, const char *appName, bool background) {
    @autoreleasepool {
        NSURL *target = [NSURL URLWithString:[NSString stringWithUTF8String:urlStr]];
        if (!target) return false;
        if (!appName || !appName[0]) {
            if (!background)
                return [NSWorkspace.sharedWorkspace openURL:target];
            NSURL *defaultApp = [NSWorkspace.sharedWorkspace URLForApplicationToOpenURL:target];
            if (!defaultApp) return false;
            NSWorkspaceOpenConfiguration *cfg = [NSWorkspaceOpenConfiguration configuration];
            cfg.activates = NO;
            dispatch_semaphore_t sem = dispatch_semaphore_create(0);
            __block BOOL ok = NO;
            [NSWorkspace.sharedWorkspace openURLs:@[target]
                             withApplicationAtURL:defaultApp
                                    configuration:cfg
                                completionHandler:^(NSRunningApplication *a, NSError *e) {
                                    ok = (e == nil && a != nil);
                                    dispatch_semaphore_signal(sem);
                                }];
            if (dispatch_semaphore_wait(sem, dispatch_time(DISPATCH_TIME_NOW, 3 * NSEC_PER_SEC))) return -1;
            return ok;
        }
        NSURL *appURL = findAppURL([NSString stringWithUTF8String:appName]);
        if (!appURL) return false;
        NSWorkspaceOpenConfiguration *cfg = [NSWorkspaceOpenConfiguration configuration];
        cfg.activates = !background;
        dispatch_semaphore_t sem = dispatch_semaphore_create(0);
        __block BOOL ok = NO;
        [NSWorkspace.sharedWorkspace openURLs:@[target]
                         withApplicationAtURL:appURL
                                configuration:cfg
                            completionHandler:^(NSRunningApplication *a, NSError *e) {
                                ok = (e == nil && a != nil);
                                dispatch_semaphore_signal(sem);
                            }];
        if (dispatch_semaphore_wait(sem, dispatch_time(DISPATCH_TIME_NOW, 3 * NSEC_PER_SEC))) return -1;
        return ok;
    }
}
bool rd_open_app(const char *appName) {
    @autoreleasepool {
        NSString *name = [NSString stringWithUTF8String:appName];
        for (NSRunningApplication *app in NSWorkspace.sharedWorkspace.runningApplications) {
            if (app.localizedName && [app.localizedName caseInsensitiveCompare:name] == NSOrderedSame &&
                app.activationPolicy == NSApplicationActivationPolicyRegular) {
                if ([app activateWithOptions:0])
                    return true;
            }
        }
        NSURL *appURL = findAppURL(name);
        if (!appURL) return false;
        NSWorkspaceOpenConfiguration *cfg = [NSWorkspaceOpenConfiguration configuration];
        cfg.activates = YES;
        dispatch_semaphore_t sem = dispatch_semaphore_create(0);
        __block BOOL ok = NO;
        [NSWorkspace.sharedWorkspace openApplicationAtURL:appURL
                                            configuration:cfg
                                        completionHandler:^(NSRunningApplication *a, NSError *e) {
                                            ok = (e == nil && a != nil);
                                            dispatch_semaphore_signal(sem);
                                        }];
        dispatch_semaphore_wait(sem, dispatch_time(DISPATCH_TIME_NOW, 3 * NSEC_PER_SEC));
        return ok;
    }
}
bool rd_hide_app(const char *appName) {
    @autoreleasepool {
        NSString *name = [NSString stringWithUTF8String:appName];
        for (NSRunningApplication *app in NSWorkspace.sharedWorkspace.runningApplications) {
            if (app.localizedName && [app.localizedName caseInsensitiveCompare:name] == NSOrderedSame) {
                return [app hide];
            }
        }
        return false;
    }
}
// mode: 0 = set mute (percent != 0 -> muted), 1 = set absolute percent (0..100), 2 = step delta (percent = -10..+10)
int rd_set_volume(int mode, int value) {
    AudioObjectID device = kAudioObjectUnknown;
    UInt32 size = sizeof(device);
    AudioObjectPropertyAddress defaultAddr = {
        kAudioHardwarePropertyDefaultOutputDevice,
        kAudioObjectPropertyScopeGlobal,
        kAudioObjectPropertyElementMain
    };
    if (AudioObjectGetPropertyData(kAudioObjectSystemObject, &defaultAddr, 0, NULL, &size, &device) != noErr ||
        device == kAudioObjectUnknown)
        return -1;
    if (mode == 0) {
        UInt32 muted = value ? 1 : 0;
        AudioObjectPropertyAddress muteAddr = {
            kAudioDevicePropertyMute,
            kAudioDevicePropertyScopeOutput,
            kAudioObjectPropertyElementMain
        };
        if (AudioObjectHasProperty(device, &muteAddr)) {
            if (AudioObjectSetPropertyData(device, &muteAddr, 0, NULL, sizeof(muted), &muted) == noErr)
                return (int)muted;
        }
        return -1;
    }
    AudioObjectPropertyAddress volAddr = {
        kAudioHardwareServiceDeviceProperty_VirtualMainVolume,
        kAudioDevicePropertyScopeOutput,
        kAudioObjectPropertyElementMain
    };
    if (!AudioObjectHasProperty(device, &volAddr))
        return -1;
    Float32 current = 0.5f;
    UInt32 vsize = sizeof(current);
    AudioObjectGetPropertyData(device, &volAddr, 0, NULL, &vsize, &current);
    Float32 next = mode == 1
        ? ((Float32)MAX(0, MIN(100, value)) / 100.0f)
        : MAX(0.0f, MIN(1.0f, current + ((Float32)value / 100.0f)));
    if (AudioObjectSetPropertyData(device, &volAddr, 0, NULL, sizeof(next), &next) != noErr)
        return -1;
    if (next > 0.0f) {
        UInt32 unmute = 0;
        AudioObjectPropertyAddress muteAddr = {
            kAudioDevicePropertyMute,
            kAudioDevicePropertyScopeOutput,
            kAudioObjectPropertyElementMain
        };
        if (AudioObjectHasProperty(device, &muteAddr))
            AudioObjectSetPropertyData(device, &muteAddr, 0, NULL, sizeof(unmute), &unmute);
    }
    return (int)roundf(next * 100.0f);
}
// action: 1=left, 2=right, 3=maximize, 4=center, 5=minimize, 6=move_display
bool rd_window_action(int pid, uint32_t wid, int action, uint32_t targetDisplay,
                      bool (*live)(const void *), const void *context) {
    @autoreleasepool {
        if (!AXIsProcessTrusted() || pid <= 0 || !wid)
            return false;
        NSDictionary *front = top();
        if ([front[@"id"] unsignedIntValue] != wid || [front[@"pid"] intValue] != pid) return false;
        AXUIElementRef app = axApplication(pid, .12);
        id target = standardWindowForBounds(app, front);
        if (!target || [top()[@"id"] unsignedIntValue] != wid) { CFRelease(app); return false; }
        AXUIElementRef window = (__bridge AXUIElementRef)target;
        allowSlowAction(window);
        BOOL (^current)(void) = ^BOOL{
            NSDictionary *now = top();
            return [now[@"pid"] intValue] == pid && [now[@"id"] unsignedIntValue] == wid &&
                   [attribute(app, @"AXFocusedWindow") isEqual:target] && live(context);
        };
        if (action == 5) {
            bool ok = current() && AXUIElementSetAttributeValue(window, kAXMinimizedAttribute, kCFBooleanTrue) == kAXErrorSuccess;
            CFRelease(app);
            return ok;
        }
        CGRect bounds = axBounds(window);
        if (CGRectIsEmpty(bounds)) { CFRelease(app); return false; }
        CGDirectDisplayID disp = targetDisplay ? targetDisplay : displayForRect(bounds);
        if (!disp) disp = CGMainDisplayID();
        __block CGRect work = CGRectNull;
        onMain(^{
            CGFloat mainH = CGRectGetHeight(CGDisplayBounds(CGMainDisplayID()));
            for (NSScreen *screen in NSScreen.screens) {
                if (screenID(screen) != disp) continue;
                NSRect usable = screen.visibleFrame;
                work = CGRectMake(NSMinX(usable), mainH - NSMaxY(usable), NSWidth(usable), NSHeight(usable));
                break;
            }
        });
        if (CGRectIsNull(work)) { CFRelease(app); return false; }
        CGPoint pos = bounds.origin;
        CGSize sz = bounds.size;
        bool setSize = true;
        if (action == 1) {
            pos = work.origin;
            sz = CGSizeMake(floor(work.size.width / 2.0), work.size.height);
        } else if (action == 2) {
            double half = floor(work.size.width / 2.0);
            pos = CGPointMake(work.origin.x + half, work.origin.y);
            sz = CGSizeMake(work.size.width - half, work.size.height);
        } else if (action == 3) {
            pos = work.origin;
            sz = work.size;
        } else if (action == 4 || action == 6) {
            double clampedW = MIN(sz.width, work.size.width);
            double clampedH = MIN(sz.height, work.size.height);
            pos = CGPointMake(work.origin.x + MAX(0, (work.size.width - clampedW) / 2.0),
                              work.origin.y + MAX(0, (work.size.height - clampedH) / 2.0));
            setSize = (clampedW < sz.width || clampedH < sz.height);
            sz = CGSizeMake(clampedW, clampedH);
        } else {
            CFRelease(app);
            return false;
        }
        // macOS may acknowledge a move before applying it, or constrain a
        // resize at the old position. Keep the original window and work area.
        CGRect goal = {pos, sz};
        AXValueRef posVal = AXValueCreate(kAXValueCGPointType, &pos);
        AXValueRef szVal = setSize ? AXValueCreate(kAXValueCGSizeType, &sz) : NULL;
        bool ok = false;
        for (int attempt = 0; attempt < 3 && posVal && (!setSize || szVal); attempt++) {
            if (!current() || AXUIElementSetAttributeValue(window, kAXPositionAttribute, posVal) != kAXErrorSuccess)
                break;
            if (setSize && (!current() ||
                AXUIElementSetAttributeValue(window, kAXSizeAttribute, szVal) != kAXErrorSuccess))
                break;
            int stable = 0;
            for (int poll = 0; poll < 5; poll++) {
                usleep(40000);
                if (!current()) goto finished;
                // Missing position is not evidence of a window at (0, 0).
                id point = attribute(window, @"AXPosition");
                id size = attribute(window, @"AXSize");
                CGRect actual;
                if (!point || !size ||
                    CFGetTypeID((__bridge CFTypeRef)point) != AXValueGetTypeID() ||
                    CFGetTypeID((__bridge CFTypeRef)size) != AXValueGetTypeID() ||
                    !AXValueGetValue((__bridge AXValueRef)point, kAXValueCGPointType, &actual.origin) ||
                    !AXValueGetValue((__bridge AXValueRef)size, kAXValueCGSizeType, &actual.size) ||
                    CGRectIsEmpty(actual)) goto finished;
                stable = nearlySameFrame(actual, goal) ? stable + 1 : 0;
                if (stable == 2) {
                    ok = true;
                    goto finished;
                }
            }
        }
    finished:
        if (posVal) CFRelease(posVal);
        if (szVal) CFRelease(szVal);
        CFRelease(app);
        return ok;
    }
}

// A background-only standard window so the monitored pick uses the same
// AXStandardWindow and sole-peer checks as a normal read-only observation.
@interface RDProbeWindow : NSWindow
@end
@implementation RDProbeWindow
- (BOOL)canBecomeKeyWindow { return NO; }
- (BOOL)canBecomeMainWindow { return YES; }
@end

static bool sameProbeImage(pid_t pid) {
    char selfPath[PROC_PIDPATHINFO_MAXSIZE], peerPath[PROC_PIDPATHINFO_MAXSIZE];
    return pid > 1 && pid != getpid() &&
        proc_pidpath(getpid(), selfPath, sizeof selfPath) > 0 &&
        proc_pidpath(pid, peerPath, sizeof peerPath) > 0 && !strcmp(selfPath, peerPath);
}

// Probe processes exit directly. Cap even a stalled system AX call.
static bool armProbeDeadline(unsigned seconds) {
    sigset_t mask;
    sigemptyset(&mask);
    sigaddset(&mask, SIGALRM);
    if (signal(SIGALRM, SIG_DFL) == SIG_ERR || pthread_sigmask(SIG_UNBLOCK, &mask, NULL)) return false;
    alarm(seconds);
    return true;
}

bool rd_ax_probe_ready(void) {
    if (!armProbeDeadline(8)) return false;
    return AXIsProcessTrusted() && CGMainDisplayID() != 0;
}

void rd_ax_fixture(void) {
    @autoreleasepool {
        // Bound the lifetime even if the controller dies or AppKit stalls.
        if (!armProbeDeadline(6) || !sameProbeImage(getppid())) return;
        NSApplication *app = NSApplication.sharedApplication;
        if (![app setActivationPolicy:NSApplicationActivationPolicyAccessory]) return;
        NSRect frame = NSMakeRect(80, NSMaxY(NSScreen.screens.firstObject.frame) - 370, 480, 280);
        NSUInteger style = NSWindowStyleMaskTitled;
        __attribute__((objc_precise_lifetime)) RDProbeWindow *window = [[RDProbeWindow alloc]
            initWithContentRect:[NSWindow contentRectForFrameRect:frame styleMask:style]
            styleMask:style backing:NSBackingStoreBuffered defer:NO];
        window.title = @"Hover AX Fixture";
        window.ignoresMouseEvents = YES;
        window.animationBehavior = NSWindowAnimationBehaviorNone;
        for (NSString *name in @[@"Amber", @"Indigo"]) {
            NSButton *button = [NSButton buttonWithTitle:name target:nil action:NULL];
            button.frame = NSMakeRect([name isEqual:@"Amber"] ? 40 : 300, 80, 140, 36);
            [window.contentView addSubview:button];
        }
        dispatch_async(dispatch_get_main_queue(), ^{
            [window orderBack:nil];
            [window makeMainWindow];
        });
        [app run];
    }
}

char *rd_ax_fixture_read(pid_t pid) {
    if (!sameProbeImage(pid)) return NULL;
    // pickedWindow and the final nearlySameFrame check validate the real AX
    // frame. The JSON bounds only echo this request.
    return rd_ax(pid, 80, 90, 480, 280, NULL, true, true);
}
