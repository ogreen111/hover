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

// Offscreen positive plus text, decoration, noise, duplicate and clipping negatives.
static BOOL checkSquareWords(void) {
    NSBitmapImageRep *bm = [[NSBitmapImageRep alloc]
        initWithBitmapDataPlanes:NULL pixelsWide:1560 pixelsHigh:900
        bitsPerSample:8 samplesPerPixel:4 hasAlpha:YES isPlanar:NO
        colorSpaceName:NSDeviceRGBColorSpace bytesPerRow:0 bitsPerPixel:0];
    NSDictionary *style = @{NSFontAttributeName:[NSFont boldSystemFontOfSize:20],
        NSForegroundColorAttributeName:NSColor.blackColor};
    // Time just the added detector on the existing grayscale buffer, at the word cap.
    NSMutableData *gray = [NSMutableData dataWithLength:1560*900];
    NSMutableArray *times = [NSMutableArray new];
    volatile int found = 0;
    for (int pass = 0; pass < 100; pass++) {
        double start = NSProcessInfo.processInfo.systemUptime;
        for (int n = 0; n < 64; n++) {
            CGRect label = CGRectMake(20 + (n%8)*180, 50 + (n/8)*100, 60, 20);
            if (!CGRectIsEmpty(rightSquare(gray.bytes, 1560, 900, label))) found++;
        }
        [times addObject:@((NSProcessInfo.processInfo.systemUptime-start)*1000)];
    }
    [times sortUsingSelector:@selector(compare:)];
    fprintf(stderr, "Square detector 64 labels p95 %.3f ms, blank false marks %d\n", [times[94] doubleValue], found);
    if (found) return NO;
    int positives = 0, falseMarks = 0;
    for (int i = 0; i < 8; i++) {
        [NSGraphicsContext saveGraphicsState];
        NSGraphicsContext.currentContext = [NSGraphicsContext graphicsContextWithBitmapImageRep:bm];
        [NSColor.whiteColor setFill];
        NSRectFill(NSMakeRect(0, 0, 1560, 900));
        CGFloat x = i == 7 ? 1410 : 80;
        NSSize size = [@"Layers" sizeWithAttributes:style];
        [@"Layers" drawAtPoint:NSMakePoint(x, 600-size.height/2) withAttributes:style];
        [NSColor.blackColor setFill];
        NSRect square = NSMakeRect(x+120, 586, 28, 28);
        if (i == 0 || i >= 5) NSRectFill(square);
        if (i == 1) [@"More" drawAtPoint:NSMakePoint(x+115, 590) withAttributes:style];
        if (i == 2) NSFrameRect(square);
        if (i == 3) NSRectFill(NSMakeRect(x+110, 600, 36, 3));
        if (i == 4) for (int k = 0; k < 300; k++)
            NSRectFill(NSMakeRect(x+82+k*17%96, 568+k*31%67, 2, 2));
        if (i == 5) NSRectFill(NSMakeRect(x+85, 586, 28, 28));
        if (i == 6) [@"I" drawAtPoint:NSMakePoint(x+90, 590) withAttributes:style];
        [NSGraphicsContext restoreGraphicsState];
        NSArray *words = pointWords(bm.CGImage, CGRectMake(-1560, 20, 1560, 900), YES);
        if (!words) return NO;
        for (NSArray *item in words) {
            if (item[1] == NSNull.null) continue;
            if (!i && [item[0][@"label"] isEqual:@"Layers"] &&
                [item[1] isEqual:box(CGRectMake(-1360, 306, 28, 28))]) positives++;
            else falseMarks++;
        }
    }
    fprintf(stderr, "Square fixture %d/1 positive, %d false marks across 7 negatives\n", positives, falseMarks);
    return positives == 1 && !falseMarks;
}

// Draw a 2x image in memory. No display, screen capture or user content.
int main(void) {
    @autoreleasepool {
        prepareButtonVision();
        if (!checkSquareWords()) return 3;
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
