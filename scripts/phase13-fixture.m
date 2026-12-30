#import <Cocoa/Cocoa.h>

@interface VisionFixtureView : NSView
@end

@implementation VisionFixtureView
- (BOOL)isOpaque {
    return YES;
}

- (void)drawRect:(NSRect)dirtyRect {
    [NSColor.whiteColor setFill];
    NSRectFill(dirtyRect);
    NSString *phrase = @"River Road";
    NSDictionary *attributes = @{
        NSFontAttributeName: [NSFont boldSystemFontOfSize:30],
        NSForegroundColorAttributeName: NSColor.blackColor
    };
    NSSize size = [phrase sizeWithAttributes:attributes];
    CGFloat halfWidth = NSWidth(self.bounds) / 2;
    CGFloat y = NSMidY(self.bounds) - size.height / 2;
    CGFloat x = (halfWidth - size.width) / 2;
    [phrase drawAtPoint:NSMakePoint(x, y) withAttributes:attributes];
    [phrase drawAtPoint:NSMakePoint(x + halfWidth, y) withAttributes:attributes];
}
@end

static void addButton(NSView *view, NSString *title, CGFloat x, CGFloat y) {
    NSButton *button = [NSButton buttonWithTitle:title target:nil action:NULL];
    button.frame = NSMakeRect(x, y, 140, 36);
    [view addSubview:button];
}

int main(void) {
    @autoreleasepool {
        NSApplication *app = [NSApplication sharedApplication];
        [app setActivationPolicy:NSApplicationActivationPolicyAccessory];
        NSRect content = [NSWindow contentRectForFrameRect:NSMakeRect(0, 0, 720, 420)
                                                 styleMask:NSWindowStyleMaskTitled];
        NSWindow *window = [[NSWindow alloc] initWithContentRect:content
                                                      styleMask:NSWindowStyleMaskTitled
                                                        backing:NSBackingStoreBuffered
                                                          defer:NO];
        window.title = @"Hover Navigation Fixture";
        window.animationBehavior = NSWindowAnimationBehaviorNone;
        window.movable = NO;
        window.ignoresMouseEvents = YES;
        NSProcessInfo *process = NSProcessInfo.processInfo;
        if ([process.arguments containsObject:@"--vision"]) {
            window.contentView = [[VisionFixtureView alloc] initWithFrame:window.contentView.bounds];
        }
        CGFloat top = NSHeight(content) - 68;
        addButton(window.contentView, @"Export", 32, top);
        addButton(window.contentView, @"Export", 548, top);
        addButton(window.contentView, @"Preview", 548, 32);
        if (![process.arguments containsObject:@"--vision"]) {
            addButton(window.contentView, @"⚙", 290, top);
            NSTextField *status = [NSTextField labelWithString:@"Loading…"];
            status.frame = NSMakeRect(40, 80, 100, 24);
            [window.contentView addSubview:status];
            NSTextField *field = [[NSTextField alloc] initWithFrame:NSMakeRect(280, 175, 160, 24)];
            field.placeholderString = @"Subject";
            field.stringValue = @"PrivateDraft";
            [window.contentView addSubview:field];
            NSPopUpButton *menu = [[NSPopUpButton alloc] initWithFrame:NSMakeRect(40, 175, 130, 28)
                                                            pullsDown:NO];
            [menu addItemWithTitle:@"Format"];
            [window.contentView addSubview:menu];
        }
        [window center];

        dispatch_async(dispatch_get_main_queue(), ^{
            if ([process.arguments containsObject:@"--overlay"]) [window orderFrontRegardless];
            else [window orderBack:nil];
            [window makeMainWindow];
            NSRect frame = window.frame;
            CGFloat y = NSMaxY(NSScreen.screens.firstObject.frame) - NSMaxY(frame);
            printf("{\"ready\":true,\"wid\":%ld,\"pid\":%d,\"x\":%g,\"y\":%g,\"w\":%g,\"h\":%g}\n",
                   (long)window.windowNumber, process.processIdentifier,
                   NSMinX(frame), y, NSWidth(frame), NSHeight(frame));
            fflush(stdout);
            [app performSelector:@selector(terminate:) withObject:nil afterDelay:20];
        });
        [app run];
    }
    return 0;
}
