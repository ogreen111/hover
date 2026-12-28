#import <Cocoa/Cocoa.h>
#import "../src-rust/native/vision-words.h"

// Draw a 2x image in memory. No display, screen capture or user content.
int main(void) {
    @autoreleasepool {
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
