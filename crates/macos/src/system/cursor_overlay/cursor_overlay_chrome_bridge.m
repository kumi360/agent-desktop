#import "cursor_overlay_chrome.h"

const CGFloat ADRippleSize = 108.0;
static const NSWindowLevel ADEffectLevel = NSPopUpMenuWindowLevel + 1;
static const NSUInteger ADRippleRings = 1;
// Room around the highlight for its glow and the pop it starts with, both of
// which draw outside the outline and would be clipped at the window's edge.
static const CGFloat ADHighlightBleed = 24.0;

static AgentDesktopCursorStyle ADCurrentStyle = {
    .fill = {1.0, 1.0, 1.0},
    .rim = {0.07, 0.07, 0.09},
    .accent = {1.0, 181.0 / 255.0, 71.0 / 255.0},
    .size = 1.0,
    .look = ADLookCodex,
};

static __strong NSWindow *ADHighlightWindow = nil;
static __strong CALayer *ADHighlightBorder = nil;
static __strong NSView *ADHighlightCodexView = nil;
static __strong NSWindow *ADTrailWindow = nil;
static __strong CAShapeLayer *ADTrailLayer = nil;
static CGMutablePathRef ADTrailPath = NULL;
static NSRect ADTrailDesktop = {{0.0, 0.0}, {0.0, 0.0}};
static NSPoint ADTrailLast = {0.0, 0.0};
static NSUInteger ADTrailPointCount = 0;

static CGColorRef ADAccent(CGFloat alpha);

static void ADTrailRender(void) {
    CGRect bounds = CGPathGetBoundingBox(ADTrailPath);
    NSRect frame = NSIntersectionRect(NSInsetRect(bounds, -10.0, -10.0),
                                      NSInsetRect(ADTrailDesktop, -10.0, -10.0));
    if (NSIsEmptyRect(frame)) {
        return;
    }
    if (ADTrailWindow == nil) {
        ADTrailWindow = ADWindow(frame);
        ADTrailWindow.level = ADEffectLevel;
        ADTrailLayer = [CAShapeLayer layer];
        ADTrailLayer.fillColor = ADAccent(0.9);
        ADTrailLayer.strokeColor = ADAccent(0.9);
        ADTrailLayer.lineWidth = 4.0;
        ADTrailLayer.lineCap = kCALineCapRound;
        ADTrailLayer.lineJoin = kCALineJoinRound;
        ADTrailLayer.shadowColor = ADAccent(1.0);
        ADTrailLayer.shadowOpacity = 0.45;
        ADTrailLayer.shadowRadius = 6.0;
        ADFreezeLayer(ADTrailLayer);
        [ADTrailWindow.contentView.layer addSublayer:ADTrailLayer];
    } else {
        [ADTrailWindow setFrame:frame display:NO];
    }
    ADTrailLayer.frame = ADTrailWindow.contentView.bounds;
    CGAffineTransform translation = CGAffineTransformMakeTranslation(-frame.origin.x,
                                                                      -frame.origin.y);
    CGPathRef localPath = CGPathCreateCopyByTransformingPath(ADTrailPath, &translation);
    ADTrailLayer.path = localPath;
    CGPathRelease(localPath);
    [ADTrailWindow orderFrontRegardless];
}

CGColorRef ADColor(const double *rgb, CGFloat alpha) {
    return [NSColor colorWithSRGBRed:rgb[0] green:rgb[1] blue:rgb[2] alpha:alpha].CGColor;
}

// The effect colour. The codex look is always Paper brass (#FFB547), so a
// caller's --accent cannot turn its highlight, caret or trail back to blue.
static CGColorRef ADAccent(CGFloat alpha) {
    static const double ADCodexBrass[3] = {1.0, 181.0 / 255.0, 71.0 / 255.0};
    if (ADCurrentStyle.look == ADLookCodex) {
        return ADColor(ADCodexBrass, alpha);
    }
    return ADColor(ADCurrentStyle.accent, alpha);
}

const AgentDesktopCursorStyle *ADStyle(void) {
    return &ADCurrentStyle;
}

void agent_desktop_cursor_overlay_style(const AgentDesktopCursorStyle *style) {
    if (style != NULL) {
        ADCurrentStyle = *style;
    }
}

void ADFreezeLayer(CALayer *layer) {
    layer.actions = @{
        @"transform" : NSNull.null,
        @"opacity" : NSNull.null,
        @"position" : NSNull.null,
        @"bounds" : NSNull.null,
        @"hidden" : NSNull.null,
    };
}

NSWindow *ADWindow(NSRect frame) {
    NSWindow *window = [[NSWindow alloc]
        initWithContentRect:frame
                  styleMask:NSWindowStyleMaskBorderless
                    backing:NSBackingStoreBuffered
                      defer:NO];
    window.opaque = NO;
    window.backgroundColor = NSColor.clearColor;
    window.hasShadow = NO;
    window.ignoresMouseEvents = YES;
    window.releasedWhenClosed = NO;
    window.hidesOnDeactivate = NO;
    window.level = NSPopUpMenuWindowLevel + 3;
    window.collectionBehavior = NSWindowCollectionBehaviorCanJoinAllSpaces |
                                NSWindowCollectionBehaviorFullScreenAuxiliary | NSWindowCollectionBehaviorStationary;
    NSView *view = [[NSView alloc]
        initWithFrame:NSMakeRect(0.0, 0.0, frame.size.width, frame.size.height)];
    view.wantsLayer = YES;
    window.contentView = view;
    ADFreezeLayer(view.layer);
    return window;
}

void ADPump(NSApplication *app) {
    [app updateWindows];
    [[NSRunLoop currentRunLoop]
        runUntilDate:[NSDate dateWithTimeIntervalSinceNow:0.0005]];
}

static CAShapeLayer *ADRing(CGFloat radius, BOOL filled) {
    CAShapeLayer *layer = [CAShapeLayer layer];
    layer.bounds = CGRectMake(0.0, 0.0, ADRippleSize, ADRippleSize);
    layer.position = CGPointMake(ADRippleSize * 0.5, ADRippleSize * 0.5);
    CGPathRef path = CGPathCreateWithEllipseInRect(
        CGRectMake(ADRippleSize * 0.5 - radius,
                   ADRippleSize * 0.5 - radius,
                   radius * 2.0,
                   radius * 2.0),
        NULL);
    layer.path = path;
    CGPathRelease(path);
    layer.fillColor = NSColor.clearColor.CGColor;
    layer.strokeColor = NSColor.clearColor.CGColor;
    layer.opacity = 0.0;
    layer.shouldRasterize = NO;
    if (filled) {
        layer.shadowOffset = CGSizeZero;
        layer.shadowRadius = 14.0;
    }
    ADFreezeLayer(layer);
    return layer;
}

NSWindow *ADRippleWindow(void) {
    NSWindow *window = ADWindow(NSMakeRect(0.0, 0.0, ADRippleSize, ADRippleSize));
    window.level = ADEffectLevel;
    [window.contentView.layer addSublayer:ADRing(19.0, YES)];
    for (NSUInteger index = 0; index < ADRippleRings; index += 1) {
        [window.contentView.layer addSublayer:ADRing(ADRippleSize * 0.5 - 4.0, NO)];
    }
    return window;
}

void ADRipplePlay(NSWindow *window) {
    if (ADOrbActive()) {
        ADOrbPulse(window);
        return;
    }
    if (ADCodexActive()) {
        CAShapeLayer *ring = (CAShapeLayer *)window.contentView.layer.sublayers.lastObject;
        CGPathRef circle = CGPathCreateWithEllipseInRect(CGRectMake(26,26,56,56),NULL);
        ring.path=circle; CGPathRelease(circle);
        ring.strokeColor=[NSColor colorWithSRGBRed:1 green:213.0/255 blue:138.0/255 alpha:1].CGColor;
        ring.fillColor=NSColor.clearColor.CGColor;
        ring.lineWidth=1.5;
        ring.shadowColor=[NSColor colorWithSRGBRed:1 green:170.0/255 blue:60.0/255 alpha:1].CGColor;
        ring.shadowOpacity=.35; ring.shadowRadius=12; ring.shadowOffset=CGSizeZero;
        CABasicAnimation *spread=[CABasicAnimation animationWithKeyPath:@"transform.scale"];
        spread.fromValue=@0.001; spread.toValue=@1;
        CABasicAnimation *fade=[CABasicAnimation animationWithKeyPath:@"opacity"];
        fade.fromValue=@.7; fade.toValue=@0;
        CAAnimationGroup *effect=[CAAnimationGroup animation];
        effect.animations=@[spread,fade]; effect.duration=.3;
        effect.timingFunction=[CAMediaTimingFunction functionWithName:kCAMediaTimingFunctionEaseOut];
        [ring addAnimation:effect forKey:@"brass-ripple"];
        [window orderFrontRegardless];
        return;
    }
    NSArray<CALayer *> *layers = window.contentView.layer.sublayers;
    [window orderFrontRegardless];
    for (NSUInteger index = 0; index < ADRippleRings + 1 && index < layers.count; index += 1) {
        CAShapeLayer *layer = (CAShapeLayer *)layers[index];
        [layer removeAllAnimations];
        layer.fillColor = index == 0 ? ADAccent(1.0)
                                     : NSColor.clearColor.CGColor;
        layer.strokeColor = ADAccent(1.0);
        CAKeyframeAnimation *opacity =
            [CAKeyframeAnimation animationWithKeyPath:@"opacity"];
        opacity.values = index == 0 ? @[ @0.0, @0.42, @0.0 ] : @[ @0.0, @0.9, @0.0 ];
        opacity.keyTimes = @[ @0.0, @0.18, @1.0 ];
        CABasicAnimation *spread =
            [CABasicAnimation animationWithKeyPath:@"transform.scale"];
        spread.fromValue = index == 0 ? @0.22 : @0.04;
        spread.toValue = index == 0 ? @1.12 : @1.0;
        CAAnimationGroup *effect = [CAAnimationGroup animation];
        effect.animations = @[ opacity, spread ];
        effect.duration = 0.3;
        effect.timingFunction =
            [CAMediaTimingFunction functionWithName:kCAMediaTimingFunctionEaseOut];
        [layer addAnimation:effect forKey:@"agent-ripple"];
    }
}

static CAKeyframeAnimation *ADHold(NSString *path,
                                   NSArray *values,
                                   NSArray *times,
                                   double seconds) {
    CAKeyframeAnimation *animation = [CAKeyframeAnimation animationWithKeyPath:path];
    animation.values = values;
    animation.keyTimes = times;
    animation.duration = seconds;
    animation.removedOnCompletion = NO;
    animation.fillMode = kCAFillModeForwards;
    animation.timingFunction =
        [CAMediaTimingFunction functionWithName:kCAMediaTimingFunctionEaseInEaseOut];
    return animation;
}

static NSRect ADHighlightShown = {{0.0, 0.0}, {0.0, 0.0}};

static CGColorRef ADHighlightSRGB(unsigned rgb, CGFloat alpha) {
    return [NSColor colorWithSRGBRed:((rgb >> 16) & 255) / 255.0
                               green:((rgb >> 8) & 255) / 255.0
                                blue:(rgb & 255) / 255.0
                               alpha:alpha]
        .CGColor;
}

static CGFloat ADClickOutlineRadius(CGRect rect) {
    CGFloat halfMin = MIN(rect.size.width, rect.size.height) * 0.5;
    return MIN(8.0, MAX(2.0, halfMin));
}

// Paper cursor-spec.md (board 51): click outline directly on the element's own
// frame: 1.5 pt #FFB547 stroke, #FFB547 wash at 12%, glow #FFAA3C 35% blur 12,
// contact shadow #000000 45% offset 0/0.5 blur 1, corner radius following element.
static void ADDrawClickOutline(CGContextRef ctx, CGRect rect, CGFloat radius, CGFloat shadowScale) {
    CGFloat s = shadowScale > 0.0 ? shadowScale : 1.0;
    CGPathRef path = CGPathCreateWithRoundedRect(rect, radius, radius, NULL);

    // Pass 1: #FFB547 12% wash + #FFB547 1.5 pt stroke with #FFAA3C 35% blur 12 glow
    CGContextSaveGState(ctx);
    CGContextSetShadowWithColor(ctx, CGSizeZero, 12.0 * s, ADHighlightSRGB(0xFFAA3C, 0.35));
    CGContextSetFillColorWithColor(ctx, ADHighlightSRGB(0xFFB547, 0.12));
    CGContextAddPath(ctx, path);
    CGContextFillPath(ctx);
    CGContextSetStrokeColorWithColor(ctx, ADHighlightSRGB(0xFFB547, 1.0));
    CGContextSetLineWidth(ctx, 1.5);
    CGContextAddPath(ctx, path);
    CGContextStrokePath(ctx);
    CGContextRestoreGState(ctx);

    // Pass 2: crisp 1.5 pt #FFB547 stroke with #000000 45% offset 0/0.5 blur 1 contact shadow
    CGContextSaveGState(ctx);
    CGContextSetShadowWithColor(ctx, CGSizeMake(0.0, -0.5 * s), 1.0 * s, ADHighlightSRGB(0x000000, 0.45));
    CGContextSetStrokeColorWithColor(ctx, ADHighlightSRGB(0xFFB547, 1.0));
    CGContextSetLineWidth(ctx, 1.5);
    CGContextAddPath(ctx, path);
    CGContextStrokePath(ctx);
    CGContextRestoreGState(ctx);

    CGPathRelease(path);
}

@interface ADClickOutlineView : NSView
@property (nonatomic) NSRect outlineRect;
@end

@implementation ADClickOutlineView
- (void)drawRect:(NSRect)dirtyRect {
    (void)dirtyRect;
    CGContextRef ctx = NSGraphicsContext.currentContext.CGContext;
    if (!ctx) return;
    CGFloat radius = ADClickOutlineRadius(self.outlineRect);
    ADDrawClickOutline(ctx, self.outlineRect, radius, 1.0);
}
@end

bool agent_desktop_click_outline_bitmap(
    double el_w,
    double el_h,
    uint32_t bg_rgb,
    uint8_t *pixels,
    size_t width,
    size_t height,
    double scale
) {
    @autoreleasepool {
        if (!pixels || width == 0 || height == 0 || el_w <= 0.0 || el_h <= 0.0 || scale <= 0.0) {
            return false;
        }
        CGColorSpaceRef space = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
        CGContextRef ctx = CGBitmapContextCreate(
            pixels, width, height, 8, width * 4, space,
            kCGImageAlphaPremultipliedLast | kCGBitmapByteOrder32Big
        );
        CGColorSpaceRelease(space);
        if (!ctx) return false;
        // Fill backdrop in device space
        CGContextSetFillColorWithColor(ctx, ADHighlightSRGB(bg_rgb, 1.0));
        CGContextFillRect(ctx, CGRectMake(0.0, 0.0, (CGFloat)width, (CGFloat)height));
        // Switch to points (bottom-up Cocoa coords so -0.5 shadow goes downward in image)
        CGContextScaleCTM(ctx, (CGFloat)scale, (CGFloat)scale);
        CGFloat ptW = (CGFloat)width / (CGFloat)scale;
        CGFloat ptH = (CGFloat)height / (CGFloat)scale;
        CGRect rect = CGRectMake((ptW - (CGFloat)el_w) * 0.5, (ptH - (CGFloat)el_h) * 0.5,
                                 (CGFloat)el_w, (CGFloat)el_h);
        ADDrawClickOutline(ctx, rect, ADClickOutlineRadius(rect), (CGFloat)scale);
        CGContextRelease(ctx);
        return true;
    }
}

void ADHighlightShow(NSRect frame, double seconds) {
    ADHighlightShown = frame;
    if (ADHighlightWindow == nil) {
        ADHighlightWindow = ADWindow(frame);
        ADHighlightWindow.level = ADEffectLevel;
        ADHighlightBorder = [CALayer layer];
        ADHighlightBorder.borderWidth = 1.5;
        ADHighlightBorder.cornerRadius = 8.0;
        ADHighlightBorder.opacity = 0.0;
        ADFreezeLayer(ADHighlightBorder);
        [ADHighlightWindow.contentView.layer addSublayer:ADHighlightBorder];
    }
    NSRect winFrame = NSInsetRect(frame, -ADHighlightBleed, -ADHighlightBleed);
    [ADHighlightWindow setFrame:winFrame display:NO];
    if (ADCodexActive()) {
        ADHighlightBorder.hidden = YES;
        [ADHighlightBorder removeAllAnimations];
        if (ADHighlightCodexView == nil) {
            ADClickOutlineView *outline =
                [[ADClickOutlineView alloc] initWithFrame:ADHighlightWindow.contentView.bounds];
            outline.wantsLayer = YES;
            ADFreezeLayer(outline.layer);
            [ADHighlightWindow.contentView addSubview:outline];
            ADHighlightCodexView = outline;
        }
        ADClickOutlineView *outline = (ADClickOutlineView *)ADHighlightCodexView;
        outline.frame = ADHighlightWindow.contentView.bounds;
        outline.outlineRect = NSMakeRect(ADHighlightBleed, ADHighlightBleed,
                                         frame.size.width, frame.size.height);
        outline.hidden = NO;
        [outline setNeedsDisplay:YES];
        [outline.layer removeAllAnimations];
        outline.layer.opacity = 1.0;
        [outline.layer addAnimation:ADHold(@"opacity",
                                           @[ @1.0, @1.0, @0.0 ],
                                           @[ @0.0, @0.70, @1.0 ],
                                           seconds)
                             forKey:@"agent-highlight-fade"];
        [ADHighlightWindow orderFrontRegardless];
        return;
    }
    if (ADHighlightCodexView != nil) {
        ADHighlightCodexView.hidden = YES;
        [ADHighlightCodexView.layer removeAllAnimations];
    }
    ADHighlightBorder.hidden = NO;
    // A whole window gets a whisper of tint and a barely-there settle; the
    // strong fill and pop are for small controls that need finding.
    bool broad = frame.size.width * frame.size.height > 200.0 * 200.0;
    ADHighlightBorder.borderColor = ADAccent(1.0);
    ADHighlightBorder.backgroundColor = ADAccent(broad ? 0.12 : 0.12);
    ADHighlightBorder.shadowColor = ADAccent(1.0);
    ADHighlightBorder.shadowOpacity = 0.35;
    ADHighlightBorder.shadowRadius = 12.0;
    ADHighlightBorder.shadowOffset = CGSizeZero;
    ADHighlightBorder.frame =
        CGRectMake(ADHighlightBleed, ADHighlightBleed, frame.size.width, frame.size.height);
    [ADHighlightBorder removeAllAnimations];
    [ADHighlightBorder addAnimation:ADHold(@"opacity",
                                           @[ @0.0, @1.0, @1.0, @0.0 ],
                                           @[ @0.0, @0.04, @0.55, @1.0 ],
                                           seconds)
                             forKey:@"agent-highlight-fade"];
    [ADHighlightBorder addAnimation:ADHold(@"transform.scale",
                                           broad ? @[ @1.012, @0.998, @1.0, @1.0 ]
                                                 : @[ @1.08, @0.99, @1.0, @1.0 ],
                                           @[ @0.0, @0.12, @0.22, @1.0 ],
                                           seconds)
                             forKey:@"agent-highlight-pop"];
    [ADHighlightWindow orderFrontRegardless];
}

static __strong NSWindow *ADCaretWindow = nil;
static __strong CALayer *ADCaretBar = nil;

void ADCaretShow(NSRect frame) {
    if (ADCaretWindow == nil) {
        ADCaretWindow = ADWindow(frame);
        ADCaretWindow.level = ADEffectLevel;
        ADCaretBar = [CALayer layer];
        ADCaretBar.cornerRadius = 1.0;
        ADFreezeLayer(ADCaretBar);
        [ADCaretWindow.contentView.layer addSublayer:ADCaretBar];
    }
    ADCaretBar.backgroundColor = ADAccent(1.0);
    [ADCaretWindow setFrame:frame display:NO];
    ADCaretBar.frame = CGRectMake(0.0, 0.0, frame.size.width, frame.size.height);
    [ADCaretWindow orderFrontRegardless];
    [CATransaction flush];
}

bool ADCaretShowing(void) {
    return ADCaretWindow != nil && ADCaretWindow.isVisible;
}

void ADCaretStop(void) {
    [ADCaretWindow orderOut:nil];
    ADCaretWindow = nil;
    ADCaretBar = nil;
}

bool ADHighlightShowing(NSRect frame) {
    return ADHighlightWindow != nil && ADHighlightWindow.isVisible &&
           NSEqualRects(ADHighlightShown, frame);
}

void ADHighlightStop(void) {
    ADHighlightShown = NSZeroRect;
    [ADHighlightBorder removeAllAnimations];
    [ADHighlightCodexView.layer removeAllAnimations];
    [ADHighlightWindow orderOut:nil];
    ADHighlightWindow = nil;
    ADHighlightBorder = nil;
    ADHighlightCodexView = nil;
}

static void ADTrailBeginInFrame(NSPoint point, NSRect desktop) {
    ADTrailStop();
    ADTrailDesktop = desktop;
    if (NSEqualRects(ADTrailDesktop, NSZeroRect)) {
        return;
    }
    ADTrailPath = CGPathCreateMutable();
    ADTrailLast = point;
    ADTrailPointCount = 1;
    CGPathAddEllipseInRect(ADTrailPath, NULL, CGRectMake(point.x - 4.0, point.y - 4.0, 8.0, 8.0));
    ADTrailRender();
}

void ADTrailBegin(NSPoint point) {
    NSRect desktop = NSZeroRect;
    for (NSScreen *screen in NSScreen.screens) {
        desktop = NSEqualRects(desktop, NSZeroRect) ? screen.frame
                                                     : NSUnionRect(desktop, screen.frame);
    }
    ADTrailBeginInFrame(point, desktop);
}

void ADTrailAppend(NSPoint point) {
    if (ADTrailPath == NULL || hypot(point.x - ADTrailLast.x, point.y - ADTrailLast.y) < 2.0) {
        return;
    }
    if (ADTrailPointCount >= 4096) {
        ADTrailLast = point;
        return;
    }
    CGPathMoveToPoint(ADTrailPath, NULL, ADTrailLast.x, ADTrailLast.y);
    CGPathAddLineToPoint(ADTrailPath, NULL, point.x, point.y);
    ADTrailLast = point;
    ADTrailPointCount += 1;
    ADTrailRender();
}

void ADTrailFinish(double seconds) {
    if (ADTrailLayer == nil) {
        return;
    }
    CGPathAddEllipseInRect(ADTrailPath,
                           NULL,
                           CGRectMake(ADTrailLast.x - 4.0, ADTrailLast.y - 4.0, 8.0, 8.0));
    ADTrailRender();
    [ADTrailLayer removeAllAnimations];
    [ADTrailLayer addAnimation:ADHold(@"opacity",
                                      @[ @1.0, @1.0, @0.0 ],
                                      @[ @0.0, @0.55, @1.0 ],
                                      seconds)
                            forKey:@"agent-drag-trail-fade"];
}

void ADTrailStop(void) {
    [ADTrailLayer removeAllAnimations];
    [ADTrailWindow orderOut:nil];
    ADTrailLayer = nil;
    ADTrailWindow = nil;
    if (ADTrailPath != NULL) {
        CGPathRelease(ADTrailPath);
        ADTrailPath = NULL;
    }
    ADTrailDesktop = NSZeroRect;
    ADTrailPointCount = 0;
}

void ADShowBubble(NSTextField *text, NSRect frame, bool changed) {
    NSWindow *bubble = text.window;
    CALayer *surface = bubble.contentView.layer;
    bubble.alphaValue = 1.0;
    text.alphaValue = 1.0;
    [bubble setFrame:frame display:NO];
    if (changed) {
        [surface removeAllAnimations];
        CABasicAnimation *fade = [CABasicAnimation animationWithKeyPath:@"opacity"];
        fade.fromValue = @0.0;
        fade.toValue = @1.0;
        fade.duration = 0.18;
        CABasicAnimation *pop = [CABasicAnimation animationWithKeyPath:@"transform.scale"];
        pop.fromValue = @0.94;
        pop.toValue = @1.0;
        pop.duration = 0.18;
        pop.timingFunction =
            [CAMediaTimingFunction functionWithName:kCAMediaTimingFunctionEaseOut];
        [surface addAnimation:fade forKey:@"agent-bubble-fade"];
        [surface addAnimation:pop forKey:@"agent-bubble-pop"];
    }
    [bubble orderFrontRegardless];
}

static __strong NSWindow *ADThinkWindow = nil;
static const CGFloat ADThinkMargin = 8.0;

// The thinking cue: a small black pill in the label's spot holding a soft
// accent arc that turns slowly. Under Reduce Motion the ring stays still and
// breathes instead of turning.
void ADThinkShow(NSRect pill, bool reduceMotion) {
    if (ADThinkWindow == nil) {
        ADThinkWindow = ADWindow(NSMakeRect(0.0, 0.0, 1.0, 1.0));
    }
    if (ADThinkWindow.isVisible) {
        return;
    }
    CALayer *surface = ADThinkWindow.contentView.layer;
    surface.sublayers = nil;
    [ADThinkWindow setFrame:NSInsetRect(pill, -ADThinkMargin, -ADThinkMargin) display:NO];
    CGFloat width = pill.size.width;
    CGFloat height = pill.size.height;
    CALayer *background = [CALayer layer];
    background.frame = CGRectMake(ADThinkMargin, ADThinkMargin, width, height);
    background.backgroundColor = NSColor.blackColor.CGColor;
    background.cornerRadius = height / 2.0;
    background.shadowColor = NSColor.blackColor.CGColor;
    background.shadowOpacity = 0.31f;
    background.shadowRadius = 2.5;
    background.shadowOffset = CGSizeMake(0.0, -2.0);
    ADFreezeLayer(background);
    [surface addSublayer:background];
    CGFloat diameter = height - 10.0;
    CGRect ring = CGRectMake(ADThinkMargin + (width - diameter) / 2.0,
                             ADThinkMargin + (height - diameter) / 2.0, diameter, diameter);
    CGPathRef circle =
        CGPathCreateWithEllipseInRect(CGRectMake(1.0, 1.0, diameter - 2.0, diameter - 2.0), NULL);
    CAShapeLayer *track = [CAShapeLayer layer];
    track.frame = ring;
    track.path = circle;
    track.fillColor = NSColor.clearColor.CGColor;
    track.strokeColor = [NSColor colorWithWhite:1.0 alpha:0.16].CGColor;
    track.lineWidth = 2.0;
    ADFreezeLayer(track);
    [surface addSublayer:track];
    CAShapeLayer *arc = [CAShapeLayer layer];
    arc.frame = ring;
    arc.path = circle;
    arc.fillColor = NSColor.clearColor.CGColor;
    arc.strokeColor = ADAccent(1.0);
    arc.lineWidth = 2.0;
    arc.lineCap = kCALineCapRound;
    arc.strokeEnd = reduceMotion ? 1.0 : 0.3;
    ADFreezeLayer(arc);
    [surface addSublayer:arc];
    CGPathRelease(circle);
    if (reduceMotion) {
        CABasicAnimation *breathe = [CABasicAnimation animationWithKeyPath:@"opacity"];
        breathe.fromValue = @0.45;
        breathe.toValue = @1.0;
        breathe.duration = 1.2;
        breathe.autoreverses = YES;
        breathe.repeatCount = HUGE_VALF;
        [arc addAnimation:breathe forKey:@"agent-think-breathe"];
    } else {
        CABasicAnimation *turn = [CABasicAnimation animationWithKeyPath:@"transform.rotation.z"];
        turn.fromValue = @0.0;
        turn.toValue = @(-2.0 * M_PI);
        turn.duration = 1.1;
        turn.repeatCount = HUGE_VALF;
        [arc addAnimation:turn forKey:@"agent-think-turn"];
        CABasicAnimation *fade = [CABasicAnimation animationWithKeyPath:@"opacity"];
        fade.fromValue = @0.0;
        fade.toValue = @1.0;
        fade.duration = 0.2;
        [surface addAnimation:fade forKey:@"agent-think-fade"];
    }
    [ADThinkWindow orderFrontRegardless];
}

void ADThinkStop(void) {
    if (ADThinkWindow == nil) {
        return;
    }
    [ADThinkWindow orderOut:nil];
    ADThinkWindow.contentView.layer.sublayers = nil;
}
