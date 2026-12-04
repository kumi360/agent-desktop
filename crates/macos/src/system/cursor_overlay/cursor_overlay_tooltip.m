#import "cursor_overlay_chrome.h"

static NSPanel *ADTooltipWindow;
static NSDictionary *ADTooltipData;
static CGPoint ADTooltipAnchor;
static CGPoint ADTooltipOffset;
static CFTimeInterval ADTooltipStoppedAt;
static bool ADTooltipHovered;
static bool ADTooltipCollapsed;
static CFTimeInterval ADTooltipUpdated;

static NSColor *ADTooltipColor(unsigned rgb, CGFloat alpha) {
    return [NSColor colorWithSRGBRed:((rgb>>16)&255)/255.0 green:((rgb>>8)&255)/255.0 blue:(rgb&255)/255.0 alpha:alpha];
}

@interface ADTooltipPanel : NSPanel
@end
@implementation ADTooltipPanel
- (BOOL)canBecomeKeyWindow { return NO; }
- (BOOL)canBecomeMainWindow { return NO; }
@end

static BOOL ADReadSealCoord(const char **cursor, int *outVal) {
    const char *p = *cursor;
    if (p[0] == '1' && p[1] == '2') { *outVal = 12; *cursor = p + 2; return YES; }
    if (p[0] == '1' && p[1] == '7') { *outVal = 17; *cursor = p + 2; return YES; }
    if (p[0] == '7') { *outVal = 7; *cursor = p + 1; return YES; }
    return NO;
}

static NSArray<NSNumber *> *ADParseSealPath(NSString *raw) {
    if (![raw isKindOfClass:NSString.class]) return nil;
    NSUInteger utf8Len = [raw lengthOfBytesUsingEncoding:NSUTF8StringEncoding];
    if (utf8Len < 10 || utf8Len > 64 || utf8Len != raw.length) return nil;
    const char *start = raw.UTF8String;
    const char *p = start;
    if (!p || *p != 'M') return nil;
    p++;
    int x = 0, y = 0;
    if (!ADReadSealCoord(&p, &x) || *p != ' ') return nil;
    p++;
    if (!ADReadSealCoord(&p, &y)) return nil;
    int xs[9], ys[9];
    size_t count = 1;
    xs[0] = x; ys[0] = y;
    char prevCmd = 0;
    while (*p != '\0') {
        char cmd = *p++;
        if (cmd == prevCmd) return nil;
        int next = 0;
        if (!ADReadSealCoord(&p, &next)) return nil;
        if (cmd == 'H' && next != x) { x = next; }
        else if (cmd == 'V' && next != y) { y = next; }
        else { return nil; }
        if (count >= 9) return nil;
        for (size_t i = 0; i < count; i++) {
            if (xs[i] == x && ys[i] == y) return nil;
        }
        xs[count] = x; ys[count] = y;
        count++;
        prevCmd = cmd;
    }
    if ((NSUInteger)(p - start) != utf8Len || count < 4) return nil;
    NSMutableArray<NSNumber *> *coords = [NSMutableArray arrayWithCapacity:count * 2];
    for (size_t i = 0; i < count; i++) {
        [coords addObject:@(xs[i])];
        [coords addObject:@(ys[i])];
    }
    return coords;
}

bool agent_desktop_cursor_parse_seal_path_bytes(
    const uint8_t *raw,
    size_t raw_len,
    double *out_xy,
    size_t max_pairs,
    size_t *out_pairs
) {
    @autoreleasepool {
        if (!raw) return false;
        NSString *text = [[NSString alloc] initWithBytes:raw length:raw_len encoding:NSUTF8StringEncoding];
        NSArray<NSNumber *> *coords = ADParseSealPath(text);
        if (!coords) return false;
        size_t pairs = coords.count / 2;
        if (out_pairs) *out_pairs = pairs;
        if (out_xy) {
            size_t limit = pairs < max_pairs ? pairs : max_pairs;
            for (size_t i = 0; i < limit * 2; i++) out_xy[i] = [coords[i] doubleValue];
        }
        return true;
    }
}

bool agent_desktop_cursor_parse_seal_path(const char *raw, double *out_xy, size_t max_pairs, size_t *out_pairs) {
    if (!raw) return false;
    return agent_desktop_cursor_parse_seal_path_bytes((const uint8_t *)raw, strlen(raw), out_xy, max_pairs, out_pairs);
}

@interface ADSealView : NSView
@property NSString *seal;
@property NSString *sealPath;
@property NSString *name;
@property NSString *state;
@end
@implementation ADSealView
- (BOOL)isFlipped { return YES; }
- (void)drawRect:(NSRect)dirty {
    (void)dirty;
    CGContextRef ctx=NSGraphicsContext.currentContext.CGContext;
    CGContextSaveGState(ctx);
    CGContextScaleCTM(ctx,self.bounds.size.width/24,self.bounds.size.height/24);
    BOOL waiting=[self.state isEqual:@"waiting_permission"];
    BOOL acting=[@[@"starting",@"moving",@"clicking",@"typing",@"reading"] containsObject:self.state];
    NSColor *cream=ADTooltipColor(waiting ? 0x1E1813 : acting ? 0xFFB547 : 0xF6EFE2,1);
    [cream setStroke];
    CGContextSetLineWidth(ctx,1.4);
    CGContextSetLineJoin(ctx,kCGLineJoinRound);
    NSBezierPath *rim=[NSBezierPath bezierPathWithRoundedRect:NSMakeRect(2,2,20,20) xRadius:6 yRadius:6];
    rim.lineWidth=1.4;
    if (waiting) { [ADTooltipColor(0xFFB547,1) setFill]; [rim fill]; }
    [ADTooltipColor(acting ? 0xFFB547 : 0xF6EFE2,acting ? .55 : 1) setStroke];
    [rim stroke];
    NSDictionary *paths=@{@"kite":@[@7,@7,@7,@17,@12,@17,@12,@12,@17,@12,@17,@7],
        @"monk":@[@7,@17,@7,@7,@12,@7,@12,@17,@17,@17,@17,@12],
        @"juno":@[@7,@7,@7,@12,@12,@12,@12,@7,@17,@7,@17,@17,@12,@17],
        @"orin":@[@7,@7,@17,@7,@17,@17,@7,@17,@7,@12],
        @"rook":@[@7,@7,@12,@7,@12,@12,@17,@12,@17,@17,@7,@17,@7,@12],
        @"vex":@[@7,@7,@17,@7,@17,@12,@7,@12,@7,@17],
        @"maren":@[@7,@12,@7,@17,@17,@17,@17,@7,@12,@7,@12,@12],
        @"iris":@[@7,@7,@12,@7,@12,@12,@7,@12,@7,@17,@12,@17]};
    NSString *key=[self.seal isKindOfClass:NSString.class] ? self.seal.lowercaseString : @"";
    NSArray *line=paths[key];
    if (!line) {
        NSString *rawPath=[self.sealPath isKindOfClass:NSString.class] && self.sealPath.length
            ? self.sealPath
            : NSProcessInfo.processInfo.environment[@"AGENT_DESKTOP_AGENT_SEAL_PATH"];
        line=ADParseSealPath(rawPath);
    }
    if (line) {
        CGContextSetStrokeColorWithColor(ctx,cream.CGColor);
        CGContextSetLineCap(ctx,kCGLineCapSquare);
        CGContextMoveToPoint(ctx,[line[0] doubleValue],[line[1] doubleValue]);
        for (NSUInteger i=2;i+1<line.count;i+=2) CGContextAddLineToPoint(ctx,[line[i] doubleValue],[line[i+1] doubleValue]);
        CGContextStrokePath(ctx);
    }
    [ADTooltipColor(0xF6EFE2,1) setFill];
    [[NSBezierPath bezierPathWithOvalInRect:NSMakeRect(18.5,18.5,3,3)] fill];
    CGContextRestoreGState(ctx);
}
@end

bool agent_desktop_cursor_seal_bitmap(
    const char *seal,
    const char *seal_path,
    const char *state,
    uint8_t *pixels,
    size_t side
) {
    @autoreleasepool {
        if (!pixels || side < 24) return false;
        CGColorSpaceRef space = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
        CGContextRef ctx = CGBitmapContextCreate(
            pixels, side, side, 8, side * 4, space,
            kCGImageAlphaPremultipliedLast | kCGBitmapByteOrder32Big
        );
        CGColorSpaceRelease(space);
        if (!ctx) return false;
        CGContextTranslateCTM(ctx, 0, (CGFloat)side);
        CGContextScaleCTM(ctx, 1, -1);
        NSGraphicsContext *gc = [NSGraphicsContext graphicsContextWithCGContext:ctx flipped:YES];
        [NSGraphicsContext saveGraphicsState];
        [NSGraphicsContext setCurrentContext:gc];
        ADSealView *view = [[ADSealView alloc] initWithFrame:NSMakeRect(0, 0, (CGFloat)side, (CGFloat)side)];
        view.seal = seal ? [NSString stringWithUTF8String:seal] : @"";
        view.sealPath = seal_path ? [NSString stringWithUTF8String:seal_path] : nil;
        view.state = state ? [NSString stringWithUTF8String:state] : @"done";
        [view drawRect:view.bounds];
        [NSGraphicsContext restoreGraphicsState];
        CGContextRelease(ctx);
        return true;
    }
}

static NSTextField *ADTooltipText(NSString *value, NSRect frame, CGFloat size, CGFloat weight, NSColor *color) {
    NSTextField *text=[NSTextField labelWithString:value?:@""];
    text.frame=frame; text.font=[NSFont systemFontOfSize:size weight:weight]; text.textColor=color;
    text.maximumNumberOfLines=1; text.lineBreakMode=NSLineBreakByClipping;
    [ADTooltipWindow.contentView addSubview:text];
    return text;
}

double agent_desktop_cursor_tooltip_capsule_width(const char *name) {
    @autoreleasepool {
        NSString *value=name ? [NSString stringWithUTF8String:name] : @"Agent";
        NSDictionary *attrs=@{NSFontAttributeName:[NSFont systemFontOfSize:13 weight:NSFontWeightBold]};
        return MIN(300,ceil([value sizeWithAttributes:attrs].width)+44);
    }
}

static NSString *ADTooltipFit(NSString *text, CGFloat width, CGFloat size) {
    if (![text isKindOfClass:NSString.class]) return @"";
    NSDictionary *attrs=@{NSFontAttributeName:[NSFont systemFontOfSize:size]};
    if ([text sizeWithAttributes:attrs].width<=width) return text;
    NSMutableArray *words=[[text componentsSeparatedByCharactersInSet:NSCharacterSet.whitespaceAndNewlineCharacterSet] mutableCopy];
    while (words.count) {
        [words removeLastObject];
        NSString *candidate=[[words componentsJoinedByString:@" "] stringByAppendingString:@"…"];
        if ([candidate sizeWithAttributes:attrs].width<=width) return candidate;
    }
    return @"…";
}

static void ADTooltipLayout(void);

@interface ADTooltipStopTarget : NSObject
- (void)stop:(id)sender;
@end
@implementation ADTooltipStopTarget
- (void)stop:(id)sender {
    (void)sender;
    if (ADTooltipStoppedAt>0) return;
    NSString *path=NSProcessInfo.processInfo.environment[@"AGENT_DESKTOP_STOP_SIGNAL_FILE"];
    if (path.length) [@"stopped_by_user\n" writeToFile:path atomically:YES encoding:NSUTF8StringEncoding error:nil];
    ADTooltipStoppedAt=CACurrentMediaTime();
    ADTooltipHovered=NO;
    NSMutableDictionary *stopped=[ADTooltipData mutableCopy];
    stopped[@"state"]=@"stopped"; stopped[@"action"]=@"Stopped by you"; stopped[@"detail"]=NSNull.null;
    ADTooltipData=stopped;
    ADTooltipLayout();
    ADTooltipWindow.ignoresMouseEvents=YES;
}
@end
static ADTooltipStopTarget *ADTooltipStop;

static NSRect ADTooltipStopFrame(NSRect bounds) {
    return NSMakeRect(NSWidth(bounds)-62,NSHeight(bounds)-32,52,24);
}

static void ADTooltipLayout(void) {
    NSView *view=ADTooltipWindow.contentView;
    for (NSView *child in view.subviews.copy) [child removeFromSuperview];
    CGFloat w=view.bounds.size.width,h=view.bounds.size.height;
    NSVisualEffectView *glass=[[NSVisualEffectView alloc] initWithFrame:view.bounds];
    glass.material=NSVisualEffectMaterialHUDWindow; glass.blendingMode=NSVisualEffectBlendingModeBehindWindow; glass.state=NSVisualEffectStateActive;
    glass.wantsLayer=YES; glass.layer.cornerRadius=ADTooltipCollapsed?14:12; glass.layer.masksToBounds=YES;
    [view addSubview:glass];
    view.layer.backgroundColor=ADTooltipColor(0x1E1813,.8).CGColor;
    view.layer.cornerRadius=ADTooltipCollapsed?14:12; view.layer.borderColor=ADTooltipColor(0xFFF4E1,56.0/255).CGColor; view.layer.borderWidth=.5;
    view.layer.shadowColor=NSColor.blackColor.CGColor; view.layer.shadowOpacity=.4; view.layer.shadowRadius=32; view.layer.shadowOffset=CGSizeMake(0,-12);
    NSString *name=ADTooltipData[@"name"]?:@"Agent";
    NSString *state=ADTooltipData[@"state"]?:@"starting";
    CGFloat sealSize=ADTooltipCollapsed?18:20;
    ADSealView *seal=[[ADSealView alloc] initWithFrame:NSMakeRect(ADTooltipCollapsed?6:10,h-(ADTooltipCollapsed?23:30),sealSize,sealSize)];
    seal.seal=ADTooltipData[@"seal"];
    seal.sealPath=[ADTooltipData[@"seal_path"] isKindOfClass:NSString.class] ? ADTooltipData[@"seal_path"] : nil;
    seal.name=name; seal.state=ADTooltipCollapsed?@"done":state; seal.wantsLayer=YES;
    BOOL acting=[@[@"starting",@"moving",@"clicking",@"typing",@"reading"] containsObject:state];
    if (!ADTooltipCollapsed && [state isEqual:@"starting"]) seal.layer.opacity=.55;
    if (acting && !ADTooltipCollapsed && !NSWorkspace.sharedWorkspace.accessibilityDisplayShouldReduceMotion) {
        CAKeyframeAnimation *breath=[CAKeyframeAnimation animationWithKeyPath:@"opacity"];
        breath.values=[state isEqual:@"starting"]?@[@.55,@.3025,@.55]:@[@1,@.55,@1]; breath.duration=1.2; breath.repeatCount=HUGE_VALF;
        breath.timingFunction=[CAMediaTimingFunction functionWithName:kCAMediaTimingFunctionEaseInEaseOut];
        [seal.layer addAnimation:breath forKey:@"breathing"];
    }
    if ([state isEqual:@"waiting_permission"]) {
        seal.layer.anchorPoint=CGPointMake(0.5,0.5);
        seal.layer.position=CGPointMake(NSMidX(seal.frame),NSMidY(seal.frame));
        seal.layer.transform=CATransform3DMakeRotation(-4*M_PI/180,0,0,1);
    }
    [view addSubview:seal];
    ADTooltipText(name,NSMakeRect(ADTooltipCollapsed?32:38,h-(ADTooltipCollapsed?23:30),ADTooltipCollapsed?w-44:w-116,ADTooltipCollapsed?18:20),ADTooltipCollapsed?13:15,NSFontWeightBold,ADTooltipColor(0xF6EFE2,242.0/255));
    if (ADTooltipCollapsed) return;
    BOOL terminal=[@[@"done",@"failed",@"stopped"] containsObject:state];
    if (ADTooltipHovered && !terminal) {
        NSButton *stop=[NSButton buttonWithTitle:@"Stop" target:ADTooltipStop action:@selector(stop:)];
        stop.frame=ADTooltipStopFrame(view.bounds); stop.bordered=NO;
        stop.font=[NSFont systemFontOfSize:12 weight:NSFontWeightSemibold]; stop.contentTintColor=ADTooltipColor(0xF6EFE2,1);
        stop.wantsLayer=YES; stop.layer.backgroundColor=ADTooltipColor(0xF6EFE2,20.0/255).CGColor;
        stop.layer.borderColor=ADTooltipColor(0xF6EFE2,15.0/255).CGColor; stop.layer.borderWidth=.5; stop.layer.cornerRadius=12;
        [view addSubview:stop];
    } else {
        NSNumber *step=ADTooltipData[@"step"],*total=ADTooltipData[@"step_total"];
        if ([step isKindOfClass:NSNumber.class] && [total isKindOfClass:NSNumber.class] && total.intValue>0) {
            NSTextField *counter=ADTooltipText([NSString stringWithFormat:@"%@ of %@",step,total],NSMakeRect(w-68,h-27,58,14),11,NSFontWeightRegular,ADTooltipColor(0xF6EFE2,158.0/255));
            counter.font=[NSFont monospacedDigitSystemFontOfSize:11 weight:NSFontWeightRegular]; counter.alignment=NSTextAlignmentRight;
        }
    }
    NSColor *actionColor=[state isEqual:@"failed"]?ADTooltipColor(0xFF7A61,1):ADTooltipColor(0xF6EFE2,[state isEqual:@"waiting_permission"]?242.0/255:219.0/255);
    ADTooltipText(ADTooltipFit(ADTooltipData[@"action"],w-48,13),NSMakeRect(38,h-53,w-48,18),13,NSFontWeightRegular,actionColor);
    CGFloat y=h-70;
    NSString *detail=ADTooltipData[@"detail"];
    if ([detail isKindOfClass:NSString.class] && detail.length) {
        ADTooltipText(ADTooltipFit(detail,w-48,12),NSMakeRect(38,y,w-48,16),12,NSFontWeightRegular,ADTooltipColor(0xF6EFE2,158.0/255)); y-=18;
    }
    NSString *card=ADTooltipData[@"card_title"];
    if ([card isKindOfClass:NSString.class] && card.length) {
        if (![detail isKindOfClass:NSString.class] || !detail.length) y-=1;
        ADTooltipText(@"▤",NSMakeRect(38,y,11,14),11,NSFontWeightRegular,ADTooltipColor(0xF6EFE2,.4));
        ADTooltipText(ADTooltipFit(card,w-64,11),NSMakeRect(54,y,w-64,14),11,NSFontWeightRegular,ADTooltipColor(0xF6EFE2,158.0/255));
    }
}

void agent_desktop_cursor_tooltip(const char *json, const double *rect, double x, double y) {
    @autoreleasepool {
        if (!json || !rect) return;
        NSData *data=[[@(json) description] dataUsingEncoding:NSUTF8StringEncoding];
        NSDictionary *decoded=[NSJSONSerialization JSONObjectWithData:data options:0 error:nil];
        if (![decoded isKindOfClass:NSDictionary.class]) return;
        if (ADTooltipStoppedAt>0 && ![decoded[@"state"] isEqual:@"stopped"]) return;
        ADTooltipData=decoded; ADTooltipUpdated=CACurrentMediaTime(); ADTooltipCollapsed=[decoded[@"collapsed"] boolValue];
        double mainHeight=CGDisplayBounds(CGMainDisplayID()).size.height;
        NSRect frame=NSMakeRect(rect[0],mainHeight-rect[1]-rect[3],rect[2],rect[3]);
        if (!ADTooltipWindow) {
            ADTooltipWindow=[[ADTooltipPanel alloc] initWithContentRect:frame styleMask:NSWindowStyleMaskBorderless|NSWindowStyleMaskNonactivatingPanel backing:NSBackingStoreBuffered defer:NO];
            ADTooltipWindow.opaque=NO; ADTooltipWindow.backgroundColor=NSColor.clearColor; ADTooltipWindow.hasShadow=NO;
            ADTooltipWindow.hidesOnDeactivate=NO; ADTooltipWindow.releasedWhenClosed=NO;
            ADTooltipWindow.level=NSPopUpMenuWindowLevel+2;
            ADTooltipWindow.collectionBehavior=NSWindowCollectionBehaviorCanJoinAllSpaces|NSWindowCollectionBehaviorFullScreenAuxiliary|NSWindowCollectionBehaviorStationary;
            ADTooltipWindow.contentView.wantsLayer=YES; ADTooltipStop=[ADTooltipStopTarget new];
        }
        BOOL flipped=ADTooltipWindow.isVisible && ((frame.origin.x-x)*(ADTooltipWindow.frame.origin.x-ADTooltipAnchor.x)<0);
        [ADTooltipWindow setFrame:frame display:NO];
        ADTooltipAnchor=CGPointMake(x,y); ADTooltipOffset=CGPointMake(rect[0]-x,rect[1]-y);
        ADTooltipLayout(); ADTooltipWindow.alphaValue=1;
        if (flipped && !NSWorkspace.sharedWorkspace.accessibilityDisplayShouldReduceMotion) {
            ADTooltipWindow.alphaValue=0;
            [NSAnimationContext beginGrouping]; NSAnimationContext.currentContext.duration=.15; ADTooltipWindow.animator.alphaValue=1; [NSAnimationContext endGrouping];
        }
        [ADTooltipWindow orderFrontRegardless];
    }
}

void ADTooltipFollow(double x,double y) {
    if (!ADTooltipWindow || ADTooltipStoppedAt>0) return;
    double mainHeight=CGDisplayBounds(CGMainDisplayID()).size.height;
    [ADTooltipWindow setFrameOrigin:NSMakePoint(x+ADTooltipOffset.x,mainHeight-y-ADTooltipOffset.y-ADTooltipWindow.frame.size.height)];
}

void ADTooltipTick(void) {
    if (!ADTooltipWindow) return;
    BOOL hover=NSPointInRect(NSEvent.mouseLocation,ADTooltipWindow.frame);
    if (hover!=ADTooltipHovered) { ADTooltipHovered=hover; ADTooltipLayout(); }
    NSPoint local=NSMakePoint(NSEvent.mouseLocation.x-ADTooltipWindow.frame.origin.x,NSEvent.mouseLocation.y-ADTooltipWindow.frame.origin.y);
    BOOL canStop=!ADTooltipCollapsed && ![@[@"done",@"failed",@"stopped"] containsObject:ADTooltipData[@"state"]];
    BOOL inStop=NSPointInRect(local,ADTooltipStopFrame(ADTooltipWindow.contentView.bounds));
    ADTooltipWindow.ignoresMouseEvents=!(canStop && hover && inStop);
    if (ADTooltipStoppedAt>0) {
        double age=CACurrentMediaTime()-ADTooltipStoppedAt;
        ADTooltipWindow.alphaValue=age<4?1:MAX(0,1-(age-4)/.2);
    }
}

bool agent_desktop_cursor_tooltip_stopped(void) { return ADTooltipStoppedAt>0; }
void ADTooltipSetAlpha(double alpha) { if (ADTooltipWindow) ADTooltipWindow.alphaValue=alpha; }
void ADTooltipHide(void) { if (ADTooltipWindow) { [ADTooltipWindow orderOut:nil]; ADTooltipWindow.alphaValue=1; } }
void ADTooltipClose(void) { [ADTooltipWindow orderOut:nil]; ADTooltipWindow=nil; }
