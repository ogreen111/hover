#import <Cocoa/Cocoa.h>
#import "../../native/vision-words.h"

// AppKit stays on the helper's main thread. Each read starts with fresh pixels.
int main(void) {
    @autoreleasepool {
        NSMutableArray *samples = [NSMutableArray new];
        NSDictionary *style = @{NSFontAttributeName:[NSFont boldSystemFontOfSize:20],
                                NSForegroundColorAttributeName:NSColor.blackColor};
        NSSize size = [@"Layers" sizeWithAttributes:style];
        // Stable pair, ambiguous first read, then movement and a repeat at the new position.
        for (int i = 0; i < 6; i++) {
            NSBitmapImageRep *canvas = [[NSBitmapImageRep alloc]
                initWithBitmapDataPlanes:NULL pixelsWide:960 pixelsHigh:600
                bitsPerSample:8 samplesPerPixel:4 hasAlpha:YES isPlanar:NO
                colorSpaceName:NSDeviceRGBColorSpace bytesPerRow:0 bitsPerPixel:0];
            if (!canvas) return 1;
            NSGraphicsContext *drawing = [NSGraphicsContext graphicsContextWithBitmapImageRep:canvas];
            if (!drawing) return 1;
            [NSGraphicsContext saveGraphicsState];
            NSGraphicsContext.currentContext = drawing;
            [NSColor.whiteColor setFill];
            NSRectFill(NSMakeRect(0, 0, 960, 600));
            [@"Layers" drawAtPoint:NSMakePoint(80, 400-size.height/2) withAttributes:style];
            [NSColor.blackColor setFill];
            NSRectFill(NSMakeRect(i >= 4 ? 192 : 200, 386, 28, 28));
            if (i == 2) NSRectFill(NSMakeRect(165, 386, 28, 28));
            [NSGraphicsContext restoreGraphicsState];
            if (i == 2) {
                for (NSInteger x = 179; x <= 214; x += 35) {
                    NSColor *pixel = [[canvas colorAtX:x y:200] colorUsingColorSpace:NSColorSpace.deviceRGBColorSpace];
                    if (!pixel || pixel.redComponent > .1) return 2;
                }
            }
            CGImageRef image = canvas.CGImage;
            if (!image) return 3;
            NSArray *words = pointWords(image, CGRectMake(0, 0, 960, 600), YES);
            if (!words) return 3;
            [samples addObject:words];
        }
        NSData *data = [NSJSONSerialization dataWithJSONObject:samples options:0 error:NULL];
        if (!data) return 4;
        [[NSFileHandle fileHandleWithStandardOutput] writeData:data];
    }
    return 0;
}
