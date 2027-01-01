#import <Cocoa/Cocoa.h>
#import "../../native/vision-words.h"

static void symbol(int x, int y, NSString *kind) {
    NSRect bounds = NSMakeRect(x-14, y-14, 28, 28);
    if ([kind isEqual:@"square"]) { NSFrameRect(bounds); return; }
    if (![kind isEqual:@"bare"]) {
        NSBezierPath *circle = [NSBezierPath bezierPathWithOvalInRect:NSInsetRect(bounds, 1, 1)];
        circle.lineWidth = 2;
        [circle stroke];
    }
    if ([kind isEqual:@"ring"]) return;
    if ([kind isEqual:@"twoTone"]) [[NSColor colorWithWhite:.4 alpha:1] setFill];
    if ([kind isEqual:@"broken"] || [kind isEqual:@"gap"]) {
        [NSColor.whiteColor setFill];
        if ([kind isEqual:@"broken"]) NSRectFill(NSMakeRect(x-2, y+10, 4, 6));
        else NSRectFill(NSMakeRect(x+7, y+7, 6, 6));
        [NSColor.blackColor setFill];
    }
    if ([kind isEqual:@"offset"]) x += 3;
    if ([kind isEqual:@"short"]) {
        NSRectFill(NSMakeRect(x-7, y-1, 14, 2));
        NSRectFill(NSMakeRect(x-1, y-3, 2, 6));
        return;
    }
    NSRectFill(NSMakeRect(x-7, y-1, 14, 2));
    if (![kind isEqual:@"minus"]) NSRectFill(NSMakeRect(x-1, y-7, 2, 14));
}

// Compare ordinary centered labels with fractional and biased OCR boxes.
// Move only the symbols, independently of the label and its box.
static BOOL alignmentSamples(void) {
    int errors = 0;
    for (int dark = 0; dark < 2; dark++) {
        NSColor *fg = dark ? NSColor.whiteColor : NSColor.blackColor;
        NSColor *bg = dark ? NSColor.blackColor : NSColor.whiteColor;
        for (NSNumber *weight in @[@(NSFontWeightBold), @(NSFontWeightRegular), @(NSFontWeightLight), @(NSFontWeightThin)]) {
            NSDictionary *style = @{NSFontAttributeName:[NSFont systemFontOfSize:20 weight:weight.doubleValue],
                                    NSForegroundColorAttributeName:fg};
            for (NSString *word in @[@"Layers", @"Apply", @"Notes", @"Query", @"Edit", @"Text", @"File",
                                     @"Tags", @"Export", @"ADD", @"NEW", @"view", @"Accounts"]) {
                NSSize size = [word sizeWithAttributes:style];
                for (int offset = -8; offset <= 8; offset++) @autoreleasepool {
                    NSBitmapImageRep *canvas = [[NSBitmapImageRep alloc]
                        initWithBitmapDataPlanes:NULL pixelsWide:360 pixelsHigh:360
                        bitsPerSample:8 samplesPerPixel:4 hasAlpha:YES isPlanar:NO
                        colorSpaceName:NSDeviceRGBColorSpace bytesPerRow:0 bitsPerPixel:0];
                    [NSGraphicsContext saveGraphicsState];
                    NSGraphicsContext.currentContext = [NSGraphicsContext graphicsContextWithBitmapImageRep:canvas];
                    [bg setFill];
                    NSRectFill(NSMakeRect(0, 0, 360, 360));
                    [word drawAtPoint:NSMakePoint(180-size.width/2, 180-size.height/2) withAttributes:style];
                    [fg set];
                    for (int side = -1; side <= 1; side += 2) {
                        symbol(180+side*96, 180-offset, @"ringPlus");
                        symbol(180+offset, 180+side*96, @"ringPlus");
                    }
                    [NSGraphicsContext restoreGraphicsState];
                    NSMutableData *gray = [NSMutableData dataWithLength:360*360];
                    CGColorSpaceRef space = CGColorSpaceCreateDeviceGray();
                    CGContextRef ctx = CGBitmapContextCreate(gray.mutableBytes, 360, 360, 8, 360, space,
                                                             (CGBitmapInfo)kCGImageAlphaNone);
                    CGColorSpaceRelease(space);
                    if (!ctx) return NO;
                    CGContextDrawImage(ctx, CGRectMake(0, 0, 360, 360), canvas.CGImage);
                    CGContextRelease(ctx);
                    CGRect label = CGRectMake(180-size.width/2, 169, size.width, 22);
                    for (int mode = PlusRight; mode <= PlusLeft; mode++) {
                        for (int quarter = -20; quarter <= 20; quarter++) {
                            CGFloat bias = quarter*.25;
                            CGRect text = CGRectOffset(label, 0, bias);
                            BOOL found = !CGRectIsEmpty(circledPlus(gray.bytes, 360, 360, text, mode));
                            BOOL base = fabs(bias-offset) <= 4;
                            if (base && !found) errors++;
                            if (found && !base && (bias-offset <= 4 || bias-offset >= 5 || abs(offset) > 2)) errors++;
                            if (bias == 4.5 && !offset && [word isEqual:@"Layers"] &&
                                weight.doubleValue == NSFontWeightBold && !found) errors++;
                        }
                    }
                    if (offset) continue;
                    CGRect text = CGRectOffset(label, 0, 4.5);
                    uint8_t *pixels = gray.mutableBytes;
                    NSData *original = [gray copy];
                    for (int variant = 0; variant < 3; variant++) {
                        memcpy(pixels, original.bytes, gray.length);
                        for (int j = 168; j < 198; j++)
                            for (int i = 140; i < 220; i++)
                                if (!variant || pixels[j*360+i] == pixels[0])
                                    pixels[j*360+i] = variant == 0 ? pixels[0] : variant == 1 ? 128 : i;
                        if (!CGRectIsEmpty(circledPlus(pixels, 360, 360, text, PlusRight))) errors++;
                    }
                }
            }
        }
    }
    fprintf(stderr, "alignment errors %d\n", errors);
    return errors == 0;
}

// Render installed symbols at their natural size. Select by actual ink bounds,
// since a font point size does not specify the diameter of its visible ring.
static NSArray *systemSamples(void) {
    NSMutableArray *cases = [NSMutableArray new];
    for (int dark = 0; dark < 2; dark++) {
        NSColor *fg = dark ? NSColor.whiteColor : NSColor.blackColor;
        NSColor *bg = dark ? NSColor.blackColor : NSColor.whiteColor;
        NSDictionary *style = @{NSFontAttributeName:[NSFont boldSystemFontOfSize:20],
                                NSForegroundColorAttributeName:fg};
        NSSize size = [@"Layers" sizeWithAttributes:style];
        for (NSString *name in @[@"plus.circle", @"minus.circle", @"xmark.circle", @"plus.circle.fill",
                                 @"circle", @"plus.square", @"arrow.up.circle", @"checkmark.circle"]) {
            NSMutableSet *seen = [NSMutableSet set];
            for (int pt = 19; pt <= 48; pt++) @autoreleasepool {
                NSImage *image = [NSImage imageWithSystemSymbolName:name accessibilityDescription:nil];
                NSImageSymbolConfiguration *config = [NSImageSymbolConfiguration
                    configurationWithPointSize:pt weight:NSFontWeightRegular];
                config = [config configurationByApplyingConfiguration:
                    [NSImageSymbolConfiguration configurationWithPaletteColors:@[fg]]];
                image = [image imageWithSymbolConfiguration:config];
                if (!image) return nil;
                NSBitmapImageRep *canvas = [[NSBitmapImageRep alloc]
                    initWithBitmapDataPlanes:NULL pixelsWide:960 pixelsHigh:600
                    bitsPerSample:8 samplesPerPixel:4 hasAlpha:YES isPlanar:NO
                    colorSpaceName:NSDeviceRGBColorSpace bytesPerRow:0 bitsPerPixel:0];
                if (!canvas) return nil;
                NSGraphicsContext *drawing = [NSGraphicsContext graphicsContextWithBitmapImageRep:canvas];
                if (!drawing) return nil;
                [NSGraphicsContext saveGraphicsState];
                NSGraphicsContext.currentContext = drawing;
                [bg setFill];
                NSRectFill(NSMakeRect(0, 0, 960, 600));
                [@"Layers" drawAtPoint:NSMakePoint(400-size.width/2, 300-size.height/2) withAttributes:style];
                NSSize z = image.size;
                [image drawInRect:NSMakeRect(round(496-z.width/2), round(300-z.height/2), z.width, z.height)
                         fromRect:NSZeroRect operation:NSCompositingOperationSourceOver fraction:1];
                [NSGraphicsContext restoreGraphicsState];
                CGImageRef raw = canvas.CGImage;
                if (!raw) return nil;
                NSMutableData *gray = [NSMutableData dataWithLength:960*600];
                CGColorSpaceRef space = CGColorSpaceCreateDeviceGray();
                CGContextRef ctx = CGBitmapContextCreate(gray.mutableBytes, 960, 600, 8, 960, space,
                                                         (CGBitmapInfo)kCGImageAlphaNone);
                CGColorSpaceRelease(space);
                if (!ctx) return nil;
                CGContextDrawImage(ctx, CGRectMake(0, 0, 960, 600), raw);
                CGContextRelease(ctx);
                const uint8_t *p = gray.bytes;
                int l = 530, r = 460, t = 340, b = 260;
                for (int j = 260; j < 340; j++) for (int i = 460; i < 530; i++) {
                    if (abs(p[j*960+i]-p[0]) <= 8) continue;
                    l = MIN(l,i); r = MAX(r,i);
                    t = MIN(t,j); b = MAX(b,j);
                }
                int w = r-l+1, h = b-t+1;
                if (w < 24 || w > 36 || h < 24 || h > 36) continue;
                if ([seen containsObject:@(w)]) continue;
                [seen addObject:@(w)];
                CGRect direct = circledPlus(p, 960, 600, CGRectMake(368,290,64,20), PlusRight);
                BOOL positive = [name isEqual:@"plus.circle"];
                if (!positive && !CGRectIsEmpty(direct)) return nil;
                NSArray *words = pointWords(raw, CGRectMake(0,0,960,600), PlusRight);
                NSArray *second = positive ? pointWords(raw, CGRectMake(0,0,960,600), PlusRight) : @[];
                if (!words || !second) return nil;
                [cases addObject:@[name, [NSNumber numberWithBool:dark], box(CGRectMake(l,t,w,h)), [NSNumber numberWithBool:!CGRectIsEmpty(direct)], words, second]];
            }
            if (seen.count < 5) return nil;
        }
    }
    return cases;
}

int main(void) {
    @autoreleasepool {
        if (!alignmentSamples()) return 7;
        NSMutableData *blank = [NSMutableData dataWithLength:960*600];
        double start = NSProcessInfo.processInfo.systemUptime;
        for (int i = 0; i < 64; i++) {
            CGRect text = CGRectMake(200+i*6, 280, 60, 20);
            if (!CGRectIsEmpty(circledPlus(blank.bytes, 960, 600, text, PlusRight+i%4))) return 5;
        }
        fprintf(stderr, "64 blank label strips %.3f ms\n", (NSProcessInfo.processInfo.systemUptime-start)*1000);
        NSMutableDictionary *samples = [NSMutableDictionary new];
        NSDictionary *style = @{NSFontAttributeName:[NSFont boldSystemFontOfSize:20],
                                NSForegroundColorAttributeName:NSColor.blackColor};
        NSSize size = [@"Layers" sizeWithAttributes:style];
        for (NSString *kind in @[@"right", @"right2", @"left", @"left2", @"above", @"above2",
                @"below", @"below2", @"twoTone", @"twoTone2", @"moved", @"double", @"ring",
                @"square", @"bare", @"broken", @"gap", @"offset", @"short", @"minus", @"faint", @"wrong", @"clipped", @"duplicate", @"between"]) {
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
            int x = [kind isEqual:@"clipped"] ? 860 : 400;
            [@"Layers" drawAtPoint:NSMakePoint(x-size.width/2, 300-size.height/2) withAttributes:style];
            if ([kind isEqual:@"duplicate"]) [@"Layers" drawAtPoint:NSMakePoint(150, 90) withAttributes:style];
            if ([kind isEqual:@"between"]) [@"Hi" drawAtPoint:NSMakePoint(447, 288) withAttributes:style];
            [NSColor.blackColor set];
            if ([kind isEqual:@"faint"]) [[NSColor colorWithWhite:.85 alpha:1] set];
            uint8_t mode = PlusRight;
            if ([kind hasPrefix:@"left"]) mode = PlusLeft;
            if ([kind hasPrefix:@"above"]) mode = PlusAbove;
            if ([kind hasPrefix:@"below"]) mode = PlusBelow;
            if (mode == PlusAbove || mode == PlusBelow) symbol(x, mode == PlusAbove ? 375 : 225, kind);
            else if (mode == PlusLeft || [kind isEqual:@"wrong"]) symbol(x-96, 300, kind);
            else symbol(x+([kind isEqual:@"moved"] ? 104 : 96), 300,
                        [kind hasPrefix:@"twoTone"] ? @"twoTone" : kind);
            if ([kind isEqual:@"double"]) symbol(x+56, 300, kind);
            [NSGraphicsContext restoreGraphicsState];
            CGImageRef image = canvas.CGImage;
            if (!image) return 2;
            NSArray *words = pointWords(image, CGRectMake(0, 0, 960, 600), mode);
            if (!words) return 3;
            samples[kind] = words;
        }
        NSArray *symbols = systemSamples();
        if (!symbols) return 6;
        NSData *data = [NSJSONSerialization dataWithJSONObject:@[samples, symbols] options:0 error:NULL];
        if (!data) return 4;
        [[NSFileHandle fileHandleWithStandardOutput] writeData:data];
    }
    return 0;
}
