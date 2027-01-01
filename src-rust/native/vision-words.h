#import <Vision/Vision.h>

static NSDictionary *box(CGRect r) {
    return @{@"x" : @(r.origin.x), @"y" : @(r.origin.y), @"w" : @(r.size.width), @"h" : @(r.size.height)};
}

static NSArray *visionWords(CGImageRef image, double x, double y, double w, double h) {
    NSMutableArray *words = [NSMutableArray new];
    VNRecognizeTextRequest *req = [VNRecognizeTextRequest new];
    req.recognitionLevel = VNRequestTextRecognitionLevelFast;
    req.usesLanguageCorrection = NO;
    VNImageRequestHandler *handler = [[VNImageRequestHandler alloc] initWithCGImage:image
                                                                            options:@{}];
    if (![handler performRequests:@[ req ] error:NULL]) return nil;
    for (VNRecognizedTextObservation *v in req.results) {
        VNRecognizedText *text = [v topCandidates:1].firstObject;
        if (!text.string.length || text.confidence < .24)
            continue;
        CGRect b = v.boundingBox;
        CGRect r = CGRectMake(x + b.origin.x * w, y + (1 - CGRectGetMaxY(b)) * h,
                              b.size.width * w, b.size.height * h);
        [words addObject:@{@"role" : @"ocr", @"label" : text.string, @"rect" : box(r)}];
    }
    return words;
}

// Accept only a solid, contrasting button with a centered label and four
// continuous edges. All coordinates here are top-down image pixels.
static CGRect buttonBorder(const uint8_t *gray, int w, int h, CGRect text) {
    int x = floor(CGRectGetMinX(text)) - 4, y = floor(CGRectGetMidY(text));
    if (x < 2 || y < 2 || x >= w - 2 || y >= h - 2) return CGRectZero;
    int fill = gray[y*w+x], l = x, r = ceil(CGRectGetMaxX(text)) + 4, t = y, b = y;
    if (r >= w - 2 || r <= x) return CGRectZero;
    while (l > 1 && abs(gray[y*w+l-1] - fill) <= 16) l--;
    while (r < w-2 && abs(gray[y*w+r+1] - fill) <= 16) r++;
    while (t > 1 && abs(gray[(t-1)*w+x] - fill) <= 16) t--;
    while (b < h-2 && abs(gray[(b+1)*w+x] - fill) <= 16) b++;
    CGRect rect = CGRectMake(l, t, r-l+1, b-t+1);
    if (l < 2 || r >= w-2 || t < 2 || b >= h-2 ||
        rect.size.height < 22 || rect.size.height > 72 ||
        rect.size.width < 44 || rect.size.width > 320 ||
        rect.size.width < 1.3 * rect.size.height ||
        !CGRectContainsRect(CGRectInset(rect, 4, 3), text) ||
        fabs(CGRectGetMidX(rect)-CGRectGetMidX(text)) > 6 ||
        fabs(CGRectGetMidY(rect)-CGRectGetMidY(text)) > 5) return CGRectZero;
    for (int i = l+6; i <= r-6; i++) {
        if (abs(gray[(t+1)*w+i]-fill) > 20 || abs(gray[(b-1)*w+i]-fill) > 20 ||
            abs(gray[(t-2)*w+i]-fill) < 48 || abs(gray[(b+2)*w+i]-fill) < 48) return CGRectZero;
    }
    for (int j = t+6; j <= b-6; j++) {
        if (abs(gray[j*w+l+1]-fill) > 20 || abs(gray[j*w+r-1]-fill) > 20 ||
            abs(gray[j*w+l-2]-fill) < 48 || abs(gray[j*w+r+2]-fill) < 48) return CGRectZero;
    }
    int ink = 0;
    for (int j = t+2; j < b-1; j++)
        for (int i = l+2; i < r-1; i++)
            if (abs(gray[j*w+i]-fill) >= 72 && CGRectContainsPoint(text, CGPointMake(i,j))) ink++;
    return ink >= 20 ? rect : CGRectZero;
}

// Require an isolated filled square on an otherwise flat strip. Inspect the
// whole search area so a clipped edge, second mark or intervening ink vetoes it.
static CGRect rightSquare(const uint8_t *gray, int w, int h, CGRect text) {
    int x = ceil(CGRectGetMaxX(text)) + 1, y = floor(CGRectGetMidY(text));
    if (x < 2 || x + 126 >= w || y < 44 || y + 44 >= h ||
        text.size.height < 10 || text.size.height > 32) return CGRectZero;
    int bg = gray[(y-42)*w+x], left = x+126, right = x, top = y+42, bottom = y-42;
    int ink = 0, fill = 0;
    for (int j = y-42; j <= y+42; j++) {
        for (int i = x; i < x+126; i++) {
            int pixel = gray[j*w+i];
            if (abs(pixel-bg) <= 8) continue;
            if (!ink) fill = pixel;
            if (abs(pixel-bg) < 80 || abs(pixel-fill) > 8) return CGRectZero;
            ink++;
            left = MIN(left, i);
            right = MAX(right, i);
            top = MIN(top, j);
            bottom = MAX(bottom, j);
        }
    }
    int side = right-left+1;
    if (side < 20 || side > 40 || side != bottom-top+1 || ink != side*side ||
        left-x < 6 || left-CGRectGetMaxX(text) > 80 ||
        fabs((top+bottom+1)*.5-CGRectGetMidY(text)) > 4) return CGRectZero;
    return CGRectMake(left, top, side, side);
}

static NSArray *pointWords(CGImageRef image, CGRect bounds, BOOL square) {
    int w = (int)CGImageGetWidth(image), h = (int)CGImageGetHeight(image);
    if (w < 44 || h < 22 || w > 4096 || h > 4096 || w != bounds.size.width || h != bounds.size.height)
        return nil;
    NSMutableData *gray = [NSMutableData dataWithLength:(size_t)w*h];
    CGColorSpaceRef space = CGColorSpaceCreateDeviceGray();
    CGContextRef ctx = CGBitmapContextCreate(gray.mutableBytes, w, h, 8, w, space, (CGBitmapInfo)kCGImageAlphaNone);
    CGColorSpaceRelease(space);
    if (!ctx) return nil;
    CGContextDrawImage(ctx, CGRectMake(0, 0, w, h), image);
    CGContextRelease(ctx);
    VNRecognizeTextRequest *req = [VNRecognizeTextRequest new];
    req.recognitionLevel = VNRequestTextRecognitionLevelAccurate;
    req.usesLanguageCorrection = NO;
    VNImageRequestHandler *handler = [[VNImageRequestHandler alloc] initWithCGImage:image options:@{}];
    if (![handler performRequests:@[req] error:NULL] || req.results.count > 256) return nil;
    if (square && req.results.count > 64) return nil;
    NSMutableArray *out = [NSMutableArray new];
    for (VNRecognizedTextObservation *v in req.results) {
        VNRecognizedText *text = [v topCandidates:1].firstObject;
        if (!text.string.length) return nil;
        CGRect b = v.boundingBox;
        CGRect label = CGRectMake(b.origin.x*w, (1-CGRectGetMaxY(b))*h, b.size.width*w, b.size.height*h);
        CGRect rect = CGRectZero;
        if (text.confidence >= .8 && (!square ||
            [text.string rangeOfCharacterFromSet:NSCharacterSet.alphanumericCharacterSet.invertedSet].location == NSNotFound))
            rect = square ? rightSquare(gray.bytes, w, h, label) : buttonBorder(gray.bytes, w, h, label);
        // A missing border may still be corroborated by a native button.
        // Preserve low-confidence words for duplicate and safety checks only.
        NSDictionary *word = @{@"label":text.string, @"role":@"ocr",
            @"context":text.confidence >= .8 ? @"" : @"uncertain",
            @"rect":box(CGRectOffset(label, bounds.origin.x, bounds.origin.y))};
        [out addObject:@[word, CGRectIsEmpty(rect) ? NSNull.null :
            box(CGRectOffset(rect, bounds.origin.x, bounds.origin.y))]];
    }
    return out;
}

static NSArray *buttonWords(CGImageRef image, CGRect bounds) {
    return pointWords(image, bounds, NO);
}

// Cold Vision model initialization can outlast the freshness budget. Do it
// once on synthetic pixels, without holding any user image during startup.
static void prepareButtonVision(void) {
    static dispatch_once_t once;
    dispatch_once(&once, ^{
        CGColorSpaceRef space = CGColorSpaceCreateDeviceGray();
        CGContextRef ctx = CGBitmapContextCreate(NULL, 320, 120, 8, 320, space,
                                                 (CGBitmapInfo)kCGImageAlphaNone);
        CGColorSpaceRelease(space);
        if (!ctx) return;
        CGContextSetGrayFillColor(ctx, 1, 1);
        CGContextFillRect(ctx, CGRectMake(0, 0, 320, 120));
        CGImageRef image = CGBitmapContextCreateImage(ctx);
        CGContextRelease(ctx);
        if (image) {
            buttonWords(image, CGRectMake(0, 0, 320, 120));
            CGImageRelease(image);
        }
    });
}
