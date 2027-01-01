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

// Values cross the rd_visual_sample ABI. Keep NO/YES for button/square probes.
enum { PointButton, PointSquare, PlusRight, PlusLeft, PlusAbove, PlusBelow };

// Vision may include descenders and extra space below the label. Measure from
// the cap top to the last dense row, excluding a sparse descender tail.
static BOOL confirmsLowLabel(const uint8_t *gray, int w, int h, CGRect text, int bg, CGFloat center) {
    int left = MAX(0, (int)floor(CGRectGetMinX(text))-2);
    int right = MIN(w, (int)ceil(CGRectGetMaxX(text))+2);
    int top = MAX(0, (int)floor(CGRectGetMinY(text))-2);
    int bottom = MIN(h, (int)ceil(CGRectGetMaxY(text))+2);
    int rows[37] = {0}; // At most 32 pixels plus rounding and two on each side.
    if (right <= left || bottom <= top || bottom-top > 37) return NO;
    // A different background behind the text can look like a solid label.
    // Require some background in each row, including inside the OCR box.
    int peak = 0, first = bottom;
    for (int j = top; j < bottom; j++) {
        int count = 0;
        int background = 0;
        for (int i = left; i < right; i++) {
            int contrast = abs(gray[j*w+i]-bg);
            count += contrast >= 80;
            background += contrast <= 8;
        }
        if (background <= 4 || ((j == top || j == bottom-1) && background != right-left)) return NO;
        rows[j-top] = count;
        if (count) first = MIN(first,j);
        peak = MAX(peak,count);
    }
    if (peak < 3) return NO;
    int last = bottom-1;
    while (rows[last-top]*2 < peak) last--;
    int dense = last;
    while (dense > top && rows[dense-1-top]*2 >= peak) dense--;
    if (last-dense+1 < 6) return NO;
    // An isolated speck or a second dense band cannot establish a cap top.
    for (int j = first; j < dense; j++)
        if (rows[j-top] < 2 || rows[j-top]*2 >= peak) return NO;
    CGFloat mid = (first+last+1)*.5;
    CGFloat bias = CGRectGetMidY(text)-mid;
    return bias > 2 && bias <= 5 && fabs(center-mid) <= 1;
}

// Expect an outlined ring and a separate centered plus on a flat background.
// Inspect the whole strip, including intervening ink and competing candidates.
static CGRect circledPlus(const uint8_t *gray, int w, int h, CGRect text, uint8_t mode) {
    if (text.size.height < 10 || text.size.height > 32) return CGRectZero;
    BOOL horizontal = mode == PlusLeft || mode == PlusRight;
    CGFloat mid = horizontal ? CGRectGetMidY(text) : CGRectGetMidX(text);
    int x = floor(mid)-42, y = x;
    switch (mode) {
        case PlusRight: x = ceil(CGRectGetMaxX(text))+1; break;
        case PlusLeft: x = floor(CGRectGetMinX(text))-127; break;
        case PlusAbove: y = floor(CGRectGetMinY(text))-127; break;
        case PlusBelow: y = ceil(CGRectGetMaxY(text))+1; break;
        default: return CGRectZero;
    }
    int endX = x+(horizontal ? 126 : 84), endY = y+(horizontal ? 84 : 126);
    if (x < 1 || y < 1 || endX >= w || endY >= h) return CGRectZero;
    int bg = gray[y*w+x], l = endX, r = x, t = endY, b = y;
    for (int j = y; j < endY; j++) {
        for (int i = x; i < endX; i++) {
            if (abs(gray[j*w+i]-bg) <= 8) continue;
            l = MIN(l,i); r = MAX(r,i);
            t = MIN(t,j); b = MAX(b,j);
        }
    }
    int side = r-l+1;
    // Preserve the usual four-pixel alignment. Only a slightly low OCR box
    // beside the symbol can be reconsidered, never a full five-pixel miss.
    CGFloat delta = mid-((horizontal ? t : l)+side*.5);
    if (side < 24 || side > 36 || b-t+1 != side || l == x || t == y ||
        r == endX-1 || b == endY-1 || delta < -4 || delta >= 5 || (!horizontal && delta > 4))
        return CGRectZero;
    CGFloat gap = mode == PlusRight ? l-CGRectGetMaxX(text) :
                  mode == PlusLeft ? CGRectGetMinX(text)-r-1 :
                  mode == PlusAbove ? CGRectGetMinY(text)-b-1 : t-CGRectGetMaxY(text);
    if (gap < 6 || gap > 80) return CGRectZero;
    CGFloat radius = side*.5;
    // Require continuous ink around the circumference, allowing the native
    // stroke to grow with symbol size. Check every pixel in the core annulus.
    CGFloat stroke = radius*.18;
    for (int j = t; j <= b; j++) {
        for (int i = l; i <= r; i++) {
            CGFloat dx = fabs(i-l+.5-radius), dy = fabs(j-t+.5-radius);
            CGFloat distance = hypot(dx,dy);
            CGFloat arm = MAX(dx,dy), width = MIN(dx,dy);
            int contrast = abs(gray[j*w+i]-bg);
            BOOL ring = fabs(distance-(radius-stroke*.5)) <= .7;
            BOOL cross = width <= .5 && arm <= radius*.38;
            if (ring || cross) {
                if (contrast < 80) return CGRectZero;
            } else if (distance > radius+.7 || (distance < radius-stroke-1 &&
                       (width > stroke*.5+.7 || arm > radius*.55))) {
                if (contrast > 8) return CGRectZero;
            }
        }
    }
    if (delta > 4 && !confirmsLowLabel(gray, w, h, text, bg, t+radius)) return CGRectZero;
    return CGRectMake(l,t,side,side);
}

static NSArray *pointWords(CGImageRef image, CGRect bounds, uint8_t mode) {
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
    if (mode != PointButton && req.results.count > 64) return nil;
    NSMutableArray *out = [NSMutableArray new];
    for (VNRecognizedTextObservation *v in req.results) {
        VNRecognizedText *text = [v topCandidates:1].firstObject;
        if (!text.string.length) return nil;
        CGRect b = v.boundingBox;
        CGRect label = CGRectMake(b.origin.x*w, (1-CGRectGetMaxY(b))*h, b.size.width*w, b.size.height*h);
        CGRect rect = CGRectZero;
        if (text.confidence >= .8 && (mode == PointButton ||
            [text.string rangeOfCharacterFromSet:NSCharacterSet.alphanumericCharacterSet.invertedSet].location == NSNotFound))
            rect = mode == PointButton ? buttonBorder(gray.bytes, w, h, label) :
                   mode == PointSquare ? rightSquare(gray.bytes, w, h, label) :
                   circledPlus(gray.bytes, w, h, label, mode);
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
