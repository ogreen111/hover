#import <Cocoa/Cocoa.h>
#import "../src-rust/native/vision-words.h"

// The same local Vision and edge detector used by visual pointing.
static BOOL checkButtonWords(void) {
    NSBitmapImageRep *bm = [[NSBitmapImageRep alloc]
        initWithBitmapDataPlanes:NULL pixelsWide:640 pixelsHigh:400
        bitsPerSample:8 samplesPerPixel:4 hasAlpha:YES isPlanar:NO
        colorSpaceName:NSDeviceRGBColorSpace bytesPerRow:0 bitsPerPixel:0];
    for (int i = 0; i < 5; i++) {
        [NSGraphicsContext saveGraphicsState];
        NSGraphicsContext.currentContext = [NSGraphicsContext graphicsContextWithBitmapImageRep:bm];
        [NSColor.whiteColor setFill];
        NSRectFill(NSMakeRect(0, 0, 640, 400));
        // Two stable reads, plain text, a faint background and an open edge.
        if (i != 2) {
            [[NSColor colorWithWhite:i == 3 ? .89 : .15 alpha:1] setFill];
            NSRectFill(NSMakeRect(80, 260, 156, 44));
        }
        if (i == 4) {
            [NSColor.whiteColor setFill];
            NSRectFill(NSMakeRect(90, 260, 16, 6));
        }
        NSDictionary *style = @{NSFontAttributeName:[NSFont boldSystemFontOfSize:20],
            NSForegroundColorAttributeName:(i == 2 || i == 3) ? NSColor.blackColor : NSColor.whiteColor};
        NSSize size = [@"Refresh" sizeWithAttributes:style];
        [@"Refresh" drawAtPoint:NSMakePoint(158 - size.width/2, 282 - size.height/2) withAttributes:style];
        [NSGraphicsContext restoreGraphicsState];
        NSArray *a = buttonWords(bm.CGImage, CGRectMake(-640, 25, 640, 400));
        if (a.count != 1 || ![a[0][0][@"label"] isEqual:@"Refresh"]) return NO;
        if (i < 2) {
            if (![a[0][1] isEqual:box(CGRectMake(-560, 121, 156, 44))]) return NO;
        } else if (a[0][1] != NSNull.null) return NO;
    }
    return YES;
}

// Draw a 2x image in memory. No display, screen capture or user content.
int main(void) {
    @autoreleasepool {
        prepareButtonVision();
        if (!checkButtonWords()) return 2;
        NSBitmapImageRep *bitmap = [[NSBitmapImageRep alloc]
            initWithBitmapDataPlanes:NULL pixelsWide:2400 pixelsHigh:1440
            bitsPerSample:8 samplesPerPixel:4 hasAlpha:YES isPlanar:NO
            colorSpaceName:NSDeviceRGBColorSpace bytesPerRow:0 bitsPerPixel:0];
        NSGraphicsContext *context = [NSGraphicsContext graphicsContextWithBitmapImageRep:bitmap];
        if (!context) return 1;
        [NSGraphicsContext saveGraphicsState];
        NSGraphicsContext.currentContext = context;
        [NSColor.whiteColor setFill];
        NSRectFill(NSMakeRect(0, 0, 2400, 1440));
        NSDictionary *style = @{NSFontAttributeName: [NSFont boldSystemFontOfSize:64],
                                NSForegroundColorAttributeName: NSColor.blackColor};
        [@"River Road" drawAtPoint:NSMakePoint(120, 140) withAttributes:style];
        [@"River Road" drawAtPoint:NSMakePoint(1900, 140) withAttributes:style];
        [NSGraphicsContext restoreGraphicsState];

        CGImageRef image = bitmap.CGImage;
        if (!image) return 1;
        NSMutableArray *scans = [NSMutableArray new];
        for (int i = 0; i < 2; i++)
            [scans addObject:visionWords(image, -1200, 75, 1200, 720)];
        NSData *json = [NSJSONSerialization dataWithJSONObject:scans options:0 error:NULL];
        if (!json) return 1;
        [NSFileHandle.fileHandleWithStandardOutput writeData:json];
    }
    return 0;
}
