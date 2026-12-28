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
