#import "cursor_overlay_chrome.h"
#import <CoreGraphics/CoreGraphics.h>
#import <stdbool.h>
#import <stddef.h>
#import <stdint.h>

typedef struct {
    double x;
    double y;
    double ripple;
} AgentDesktopCursorFrame;

typedef struct {
    double frameSeconds;
    const char *label;
    double bubble[4];
    double target[4];
    double highlightSeconds;
    double leadSeconds;
    double shortGlideSeconds;
    uint8_t flags;
} AgentDesktopCursorRenderConfig;

static const uint8_t ADAnnounceFirst = 1 << 0;
static const uint8_t ADFadeIn = 1 << 7;
static const uint8_t ADReduceMotion = 1 << 2;
static const uint8_t ADHighlightCue = 1 << 3;
static const uint8_t ADPointOnArrival = 1 << 4;
static const uint8_t ADArrowOnDeparture = 1 << 5;
static const uint8_t ADArrowAfterEffect = 1 << 6;
static const double ADPointerReleaseSeconds = 0.35;
static const CGFloat ADStage = 240.0;
static const CGFloat ADBoxWidth = 32.0;
static const CGFloat ADBoxHeight = 40.0;
static const CGFloat ADTipX = 88.0;
static const CGFloat ADTipY = 172.0;
static const CGFloat ADBubbleMargin = 8.0;
static const CGFloat ADLabelPadding = 10.0;
static const CGFloat ADLabelPoints = 12.5;
static const CGFloat ADTextCellInset = 6.0;
static const float ADLabelShadowOpacity = 0.31f;
static const CGFloat ADLabelShadowOffset = 2.0;
static const CGFloat ADLabelShadowBlur = 2.5;
static const CGFloat ADHighlightPad = 5.0;

static __strong NSWindow *ADCursorWindow = nil;
static CFTimeInterval ADPaintedAt = 0;
static NSPoint ADPaintedTip;
static __strong CALayer *ADPointer = nil;
static __strong NSWindow *ADRipple = nil;
static __strong NSWindow *ADBubbleWindow = nil;
static __strong NSTextField *ADBubbleText = nil;
static __strong CALayer *ADBubblePill = nil;
static bool ADDragArmed = false;
static bool ADDragStarted = false;
static bool ADDragTrail = false;
static CGPoint ADDragLast = {0.0, 0.0};
static CFTimeInterval ADDragArmDeadline = 0.0;
static CFTimeInterval ADDragDeadline = 0.0;

static void ADMoveCursor(const AgentDesktopCursorFrame *frame, double mainHeight);

static void ADDragCancel(void) {
    ADDragArmed = false;
    ADDragStarted = false;
    ADTrailStop();
}

static void ADDragPoll(void) {
    if (!ADDragArmed) {
        return;
    }
    CFTimeInterval now = CACurrentMediaTime();
    bool down = CGEventSourceButtonState(kCGEventSourceStateCombinedSessionState,
                                         kCGMouseButtonLeft);
    if (now >= ADDragDeadline || (!ADDragStarted && now >= ADDragArmDeadline)) {
        ADDragCancel();
        return;
    }
    if (!down) {
        if (ADDragStarted) {
            if (ADDragTrail) {
                ADTrailFinish(0.9);
            }
            ADDragArmed = false;
            ADDragStarted = false;
        }
        return;
    }
    CGEventRef event = CGEventCreate(NULL);
    if (event == NULL) {
        return;
    }
    CGPoint point = CGEventGetLocation(event);
    CFRelease(event);
    if (ADDragStarted && CGPointEqualToPoint(point, ADDragLast)) {
        return;
    }
    double mainHeight = CGDisplayBounds(CGMainDisplayID()).size.height;
    if (!ADDragStarted) {
        ADDragStarted = true;
        ADDragLast = point;
        if (ADDragTrail) {
            ADTrailBegin(NSMakePoint(point.x, mainHeight - point.y));
        }
    } else if (ADBubbleWindow.isVisible) {
        NSPoint origin = ADBubbleWindow.frame.origin;
        [ADBubbleWindow setFrameOrigin:NSMakePoint(origin.x + point.x - ADDragLast.x,
                                                   origin.y - point.y + ADDragLast.y)];
    }
    AgentDesktopCursorFrame frame = {.x = point.x, .y = point.y, .ripple = 0.0};
    ADMoveCursor(&frame, mainHeight);
    if (ADDragTrail) {
        ADTrailAppend(NSMakePoint(point.x, mainHeight - point.y));
    }
    ADDragLast = point;
}

static CAShapeLayer *ADDartLayer(void) {
    static const CGPoint dart[] = {
        {1.0, 35.0}, {29.6, 17.5}, {12.7, 16.3}, {4.2, 1.6},
    };
    CAShapeLayer *layer = [CAShapeLayer layer];
    CGMutablePathRef path = CGPathCreateMutable();
    CGPathMoveToPoint(path, NULL, dart[0].x, dart[0].y);
    for (size_t index = 1; index < sizeof(dart) / sizeof(dart[0]); index += 1) {
        CGPathAddLineToPoint(path, NULL, dart[index].x, dart[index].y);
    }
    CGPathCloseSubpath(path);
    layer.path = path;
    CGPathRelease(path);
    layer.lineWidth = 3.0;
    layer.lineJoin = kCALineJoinRound;
    layer.shadowColor = NSColor.blackColor.CGColor;
    layer.shadowOpacity = 0.32;
    layer.shadowRadius = 5.0;
    layer.shadowOffset = CGSizeMake(2.5, -3.0);
    ADFreezeLayer(layer);
    return layer;
}

static void ADTintPointer(void) {
    const AgentDesktopCursorStyle *style = ADStyle();
    CAShapeLayer *rim = (CAShapeLayer *)ADPointer.sublayers[0];
    CAShapeLayer *dart = (CAShapeLayer *)ADPointer.sublayers[1];
    rim.fillColor = ADColor(style->rim, 1.0);
    rim.strokeColor = ADColor(style->rim, 1.0);
    dart.fillColor = ADColor(style->fill, 1.0);
    dart.strokeColor = ADColor(style->fill, 1.0);
    ADPointer.transform = CATransform3DMakeScale(style->size, style->size, 1.0);
    ADOrbApply(ADPointer.sublayers[2], @[ rim, dart ]);
    ADCodexApply(ADPointer.sublayers[3], @[ rim, dart, ADPointer.sublayers[2] ]);
    ADOrbStylePill(ADBubblePill);
}

static CALayer *ADPointerLayer(void) {
    CALayer *pointer = [CALayer layer];
    pointer.bounds = CGRectMake(0.0, 0.0, ADBoxWidth, ADBoxHeight);
    pointer.anchorPoint = CGPointMake(1.0 / ADBoxWidth, 35.0 / ADBoxHeight);
    pointer.position = CGPointMake(ADTipX, ADTipY);
    ADFreezeLayer(pointer);
    CAShapeLayer *rim = ADDartLayer();
    rim.lineWidth = 6.5;
    rim.shadowOpacity = 0.34;
    [pointer addSublayer:rim];
    [pointer addSublayer:ADDartLayer()];
    [pointer addSublayer:ADOrbLayer(CGPointMake(1.0, 35.0))];
    [pointer addSublayer:ADCodexLayer(CGPointMake(1.0, 35.0))];
    return pointer;
}

static void ADMoveCursor(const AgentDesktopCursorFrame *frame, double mainHeight) {
    [ADCursorWindow setFrameOrigin:NSMakePoint(frame->x - ADTipX, mainHeight - frame->y - ADTipY)];
    ADOrbTrailPush(NSMakePoint(frame->x, mainHeight - frame->y));
    ADPaintedTip = NSMakePoint(frame->x, mainHeight - frame->y);
    ADCodexMove(ADPaintedTip);
    ADPaintedAt = CACurrentMediaTime();
}

static NSFont *ADLabelFont(void) {
    static NSFont *font = nil;
    if (font == nil) {
        font = [NSFont systemFontOfSize:ADLabelPoints weight:NSFontWeightMedium];
    }
    return font;
}

/// The label pill: a black, fully rounded tag with a soft shadow, in a window
/// `ADBubbleMargin` larger on every side so the shadow is not clipped. Its
/// size comes from the label's measured width; see `ADLayoutBubble`.
static NSWindow *ADBubble(void) {
    NSWindow *window = ADWindow(NSMakeRect(0.0, 0.0, 1.0, 1.0));
    ADBubblePill = [CALayer layer];
    ADBubblePill.backgroundColor = NSColor.blackColor.CGColor;
    ADBubblePill.shadowColor = NSColor.blackColor.CGColor;
    ADBubblePill.shadowOpacity = ADLabelShadowOpacity;
    ADBubblePill.shadowRadius = ADLabelShadowBlur;
    ADBubblePill.shadowOffset = CGSizeMake(0.0, -ADLabelShadowOffset);
    ADFreezeLayer(ADBubblePill);
    [window.contentView.layer addSublayer:ADBubblePill];
    ADBubbleText = [NSTextField labelWithString:@""];
    ADBubbleText.textColor = NSColor.whiteColor;
    ADBubbleText.font = ADLabelFont();
    ADBubbleText.alignment = NSTextAlignmentCenter;
    ADBubbleText.usesSingleLineMode = NO;
    ADBubbleText.cell.wraps = YES;
    ADBubbleText.lineBreakMode = NSLineBreakByWordWrapping;
    ADBubbleText.maximumNumberOfLines = 0;
    [window.contentView addSubview:ADBubbleText];
    return window;
}

/// Sizes the pill to `pill` and centres the text in it across and down, the
/// way `LabelPill::text_frame` places it. The text field spans the padded
/// interior, widened on each side by more than the cell's own inset so the
/// measured text is never cut short. Long messages wrap at the pill bounds.
static CGFloat ADBubbleTextWidth(CGFloat width) {
    return MAX(width - ADLabelPadding * 2.0, 0.0) + ADTextCellInset * 2.0;
}

static void ADLayoutBubble(NSSize pill, CGFloat line, CGFloat radius) {
    ADBubblePill.frame = CGRectMake(ADBubbleMargin, ADBubbleMargin, pill.width, pill.height);
    ADBubblePill.cornerRadius = radius;
    CGPathRef shadow = CGPathCreateWithRoundedRect(CGRectMake(0.0, 0.0, pill.width, pill.height),
                                                   radius, radius, NULL);
    ADBubblePill.shadowPath = shadow;
    CGPathRelease(shadow);
    ADBubbleText.frame = NSMakeRect(ADBubbleMargin + ADLabelPadding - ADTextCellInset,
                                    ADBubbleMargin + (pill.height - line) / 2.0,
                                    ADBubbleTextWidth(pill.width), line);
    ADOrbStylePill(ADBubblePill);
}

double agent_desktop_cursor_overlay_label_width(const char *label) {
    if (label == NULL) {
        return 0.0;
    }
    @autoreleasepool {
        NSString *text = [NSString stringWithUTF8String:label];
        if (text == nil) {
            return 0.0;
        }
        return ceil([text sizeWithAttributes:@{NSFontAttributeName : ADLabelFont()}].width);
    }
}

// Advance the fade from the existing idle pump. A new command can interrupt
// it on any frame without waiting for a sleep or a completion callback.
static CFTimeInterval ADRestStart = 0;
static double ADRestSeconds = 0;
void agent_desktop_cursor_overlay_hide(void);

static void ADRestTick(void) {
    if (ADRestStart == 0) return;
    double t = (CACurrentMediaTime() - ADRestStart) / ADRestSeconds;
    if (t >= 1.0) {
        agent_desktop_cursor_overlay_hide();
        ADBubbleText.stringValue = @"";
        return;
    }
    double alpha = 1.0 - t * t * (3.0 - 2.0 * t);
    ADCursorWindow.alphaValue = alpha;
    ADBubbleWindow.alphaValue = alpha;
}

void agent_desktop_cursor_overlay_idle(void) {
    @autoreleasepool {
        ADRestTick();
        ADDragPoll();
        ADOrbTrailTick();
        ADCodexTick();
        ADPump(NSApplication.sharedApplication);
    }
}

void agent_desktop_cursor_overlay_stop(void) {
    ADOrbTrailClear();
    ADCodexReset();
    ADDragCancel();
    [ADCursorWindow orderOut:nil];
    [ADBubbleWindow orderOut:nil];
    [ADRipple orderOut:nil];
    ADHighlightStop();
    ADCaretStop();
    ADTrailStop();
    ADCursorWindow = nil;
    ADPointer = nil;
    ADRipple = nil;
    ADBubbleWindow = nil;
    ADBubbleText = nil;
    ADBubblePill = nil;
}

void agent_desktop_cursor_overlay_caret(double x, double y, double width, double height) {
    if (ADCursorWindow == nil) {
        return;
    }
    @autoreleasepool {
        double mainHeight = CGDisplayBounds(CGMainDisplayID()).size.height;
        ADCaretShow(NSMakeRect(x, mainHeight - y - height, width, height));
        ADPump(NSApplication.sharedApplication);
    }
}

void agent_desktop_cursor_overlay_caret_clear(void) {
    ADCaretStop();
}

void agent_desktop_cursor_overlay_caret_follow(bool present, double x, double y, double width,
                                               double height) {
    if (!ADCaretShowing()) {
        return;
    }
    if (present) {
        agent_desktop_cursor_overlay_caret(x, y, width, height);
        return;
    }
    @autoreleasepool {
        ADCaretStop();
        ADPump(NSApplication.sharedApplication);
    }
}

void agent_desktop_cursor_overlay_rest(double seconds) {
    ADRestStart = CACurrentMediaTime();
    ADRestSeconds = MAX(seconds, 0.016);
    ADHighlightStop();
    ADCaretStop();
    [ADRipple orderOut:nil];
}

void agent_desktop_cursor_overlay_fade_out(double seconds) {
    @autoreleasepool {
        NSApplication *app = NSApplication.sharedApplication;
        NSDate *start = NSDate.date;
        double span = MAX(seconds, 0.016);
        for (;;) {
            double done = -start.timeIntervalSinceNow / span;
            if (done >= 1.0) break;
            double eased = 1.0 - done * done * (3.0 - 2.0 * done);
            ADCursorWindow.alphaValue = eased;
            ADBubbleWindow.alphaValue = eased;
            ADPump(app);
            [NSThread sleepForTimeInterval:0.012];
        }
        [ADCursorWindow orderOut:nil];
        [ADBubbleWindow orderOut:nil];
        ADCaretStop();
        ADOrbTrailClear();
        ADCodexReset();
        ADCursorWindow.alphaValue = 1.0;
        ADBubbleWindow.alphaValue = 1.0;
        ADTrailStop();
    }
}

void agent_desktop_cursor_overlay_hide(void) {
    ADRestStart = 0;
    ADOrbTrailClear();
    ADCodexReset();
    ADDragCancel();
    ADCaretStop();
    [ADCursorWindow orderOut:nil];
    [ADBubbleWindow orderOut:nil];
    [ADRipple orderOut:nil];
    ADHighlightStop();
    ADTrailStop();
}

void agent_desktop_cursor_overlay_drag_begin(double fromX, double fromY, bool trail) {
    @try {
        @autoreleasepool {
            (void)fromX;
            (void)fromY;
            ADDragCancel();
            ADDragArmed = true;
            ADDragTrail = trail;
            CFTimeInterval now = CACurrentMediaTime();
            ADDragArmDeadline = now + 1.0;
            ADDragDeadline = now + 95.0;
        }
    } @catch (NSException *exception) {
        (void)exception;
        ADDragCancel();
    }
}

void agent_desktop_cursor_overlay_drag_end(double toX, double toY, bool completed) {
    @try {
        @autoreleasepool {
            if (!ADDragArmed) {
                return;
            }
            if (!completed) {
                ADDragCancel();
                return;
            }
            double mainHeight = CGDisplayBounds(CGMainDisplayID()).size.height;
            AgentDesktopCursorFrame frame = {.x = toX, .y = toY, .ripple = 0.0};
            ADMoveCursor(&frame, mainHeight);
            if (ADDragTrail) {
                ADTrailAppend(NSMakePoint(toX, mainHeight - toY));
                ADTrailFinish(0.9);
            }
            ADDragArmed = false;
            ADDragStarted = false;
        }
    } @catch (NSException *exception) {
        (void)exception;
        if (ADDragArmed) {
            ADDragCancel();
        }
    }
}

bool agent_desktop_cursor_overlay_drag_active(void) {
    return ADDragArmed;
}

void agent_desktop_cursor_overlay_fade_label(void) {
    @autoreleasepool {
        NSApplication *app = NSApplication.sharedApplication;
        for (double step = 1.0; step > 0.0 && ADBubbleWindow.isVisible; step -= 0.08) {
            ADBubbleWindow.alphaValue = step;
            ADPump(app);
            [NSThread sleepForTimeInterval:0.016];
        }
        [ADBubbleWindow orderOut:nil];
        ADBubbleText.stringValue = @"";
        ADBubbleWindow.alphaValue = 1.0;
    }
}

void agent_desktop_cursor_overlay_show(void) {
    ADPaintedAt = 0;
    if (ADRestStart != 0) {
        [ADBubbleWindow orderOut:nil];
        ADBubbleText.stringValue = @"";
        ADRestStart = 0;
    }
    ADCursorWindow.alphaValue = 1.0;
    ADBubbleWindow.alphaValue = 1.0;
    [ADCursorWindow orderFrontRegardless];
    if (ADBubbleText.stringValue.length > 0) {
        [ADBubbleWindow orderFrontRegardless];
    }
}

// Keeps the screen live for `seconds` while nothing moves: a label being
// read before the step it announces, or a note before the cursor leaves.
static void ADHold(NSApplication *app, double seconds) {
    CFTimeInterval until = CACurrentMediaTime() + seconds;
    while (CACurrentMediaTime() < until) {
        ADOrbTrailTick();
        ADCodexTick();
        ADPump(app);
        [NSThread sleepForTimeInterval:0.012];
    }
}

static void ADFadeCursorIn(NSApplication *app, const AgentDesktopCursorFrame *at,
                           double mainHeight, bool reduceMotion) {
    ADMoveCursor(at, mainHeight);
    ADCursorWindow.alphaValue = reduceMotion ? 1.0 : 0.0;
    [ADCursorWindow orderFrontRegardless];
    for (double step = 0.0; !reduceMotion && step < 1.0; step += 0.06) {
        ADCursorWindow.alphaValue = step;
        ADPump(app);
        [NSThread sleepForTimeInterval:0.016];
    }
    ADCursorWindow.alphaValue = 1.0;
}

void agent_desktop_cursor_overlay_hold(double seconds) {
    @autoreleasepool {
        ADHold(NSApplication.sharedApplication, seconds);
    }
}

static NSRect ADTargetFrame(const AgentDesktopCursorRenderConfig *config, double mainHeight) {
    const double *target = config->target;
    return NSMakeRect(target[0] - ADHighlightPad, mainHeight - target[1] - target[3] - ADHighlightPad,
                      target[2] + ADHighlightPad * 2.0, target[3] + ADHighlightPad * 2.0);
}

// Leave the dart visible even if a wide or wrapped pill reaches a corner.
// Choose one vertical side for the entire glide when there is room.
static const CGFloat ADBubbleGap = 22.0;

static NSRect ADBubbleOnScreen(NSRect frame, NSPoint tip, NSRect area) {
    frame.origin.x = MAX(NSMinX(area), MIN(frame.origin.x, NSMaxX(area) - NSWidth(frame)));
    frame.origin.y = MAX(NSMinY(area), MIN(frame.origin.y, NSMaxY(area) - NSHeight(frame)));
    if (!NSPointInRect(tip, NSInsetRect(frame, -ADBubbleGap, -ADBubbleGap))) return frame;
    if (tip.y + ADBubbleGap + NSHeight(frame) <= NSMaxY(area)) {
        frame.origin.y = tip.y + ADBubbleGap;
    } else if (tip.y - ADBubbleGap - NSHeight(frame) >= NSMinY(area)) {
        frame.origin.y = tip.y - ADBubbleGap - NSHeight(frame);
    } else if (tip.x + ADBubbleGap + NSWidth(frame) <= NSMaxX(area)) {
        frame.origin.x = tip.x + ADBubbleGap;
    } else if (tip.x - ADBubbleGap - NSWidth(frame) >= NSMinX(area)) {
        frame.origin.x = tip.x - ADBubbleGap - NSWidth(frame);
    }
    return frame;
}

static NSRect ADBubbleRoute(NSRect frame, const AgentDesktopCursorFrame *frames,
                            size_t count, double mainHeight) {
    const AgentDesktopCursorFrame *last = &frames[count - 1];
    NSPoint tip = NSMakePoint(last->x, mainHeight - last->y);
    for (NSScreen *screen in NSScreen.screens) {
        NSRect area = screen.frame;
        if (!NSPointInRect(tip, area)) continue;
        CGFloat low = tip.y, high = tip.y;
        for (size_t i = 0; i < count; i++) {
            NSPoint pt = NSMakePoint(frames[i].x, mainHeight - frames[i].y);
            if (!NSPointInRect(pt, area)) return frame;
            low = MIN(low, pt.y);
            high = MAX(high, pt.y);
        }
        CGFloat span = ADBubbleGap + NSHeight(frame);
        BOOL below = low - span >= NSMinY(area);
        BOOL above = high + span <= NSMaxY(area);
        if (below && !above) frame.origin.y = tip.y - span;
        if (above && !below) frame.origin.y = tip.y + ADBubbleGap;
        break;
    }
    return frame;
}

static NSRect ADVisibleBubble(NSRect frame, const AgentDesktopCursorFrame *pose, double mainHeight) {
    NSPoint tip = NSMakePoint(pose->x, mainHeight - pose->y);
    for (NSScreen *screen in NSScreen.screens) {
        if (NSPointInRect(tip, screen.frame)) return ADBubbleOnScreen(frame, tip, screen.frame);
    }
    return frame;
}

static void ADHighlightTarget(const AgentDesktopCursorRenderConfig *config, double mainHeight) {
    ADHighlightShow(ADTargetFrame(config, mainHeight), config->highlightSeconds);
}

bool agent_desktop_cursor_overlay_run(const AgentDesktopCursorFrame *frames,
                                      size_t frameCount,
                                      const AgentDesktopCursorRenderConfig *config) {
    if (frames == NULL || frameCount == 0 || config == NULL || config->frameSeconds <= 0.0) {
        return false;
    }
    @try {
        @autoreleasepool {
            NSApplication *app = NSApplication.sharedApplication;
            [app setActivationPolicy:NSApplicationActivationPolicyAccessory];
            [app finishLaunching];
            double mainHeight = CGDisplayBounds(CGMainDisplayID()).size.height;
            bool reduceMotion = (config->flags & ADReduceMotion) != 0;
            const AgentDesktopCursorFrame *last = &frames[frameCount - 1];

            if (ADCursorWindow == nil) {
                ADCursorWindow = ADWindow(NSMakeRect(0.0, 0.0, ADStage, ADStage));
                ADPointer = ADPointerLayer();
                [ADCursorWindow.contentView.layer addSublayer:ADPointer];
                ADBubbleWindow = ADBubble();
                ADRipple = ADRippleWindow();
            }
            ADTintPointer();
            if ((config->flags & ADArrowOnDeparture) != 0) {
                ADPointerImageSelect(ADCursorWindow, ADPointer, false);
            }
            ADPointerImageApply(ADCursorWindow, ADPointer);
            bool pointsOnArrival = (config->flags & ADPointOnArrival) != 0;
            if ((config->flags & ADFadeIn) != 0 || !ADCursorWindow.isVisible) {
                ADFadeCursorIn(app, &frames[0], mainHeight, reduceMotion);
            }
            [ADCursorWindow orderFrontRegardless];

            bool showsBubble =
                config->label != NULL && config->label[0] != '\0' && config->bubble[2] > 0.0;
            NSString *nextLabel = showsBubble ? @(config->label) : @"";
            bool changedLabel = ![ADBubbleText.stringValue isEqualToString:nextLabel];
            ADBubbleText.stringValue = nextLabel;
            if (!showsBubble || changedLabel) {
                [ADBubbleWindow orderOut:nil];
            }
            bool keepsOutline = (config->flags & ADHighlightCue) != 0 &&
                                ADHighlightShowing(ADTargetFrame(config, mainHeight));
            if (showsBubble && changedLabel && !keepsOutline) {
                ADHighlightStop();
            }
            NSRect pillFrame = NSMakeRect(config->bubble[0],
                                          mainHeight - config->bubble[1] - config->bubble[3],
                                          config->bubble[2], config->bubble[3]);
            if (showsBubble) {
                CGFloat radius = pillFrame.size.height / 2.0;
                NSRect bounds = NSMakeRect(0, 0, ADBubbleTextWidth(pillFrame.size.width), CGFLOAT_MAX);
                CGFloat line = ceil([ADBubbleText.cell cellSizeForBounds:bounds].height);
                CGFloat growth = MAX(0, line + 8.0 - pillFrame.size.height);
                if (NSMinY(pillFrame) < mainHeight - last->y) pillFrame.origin.y -= growth;
                pillFrame.size.height += growth;
                ADLayoutBubble(pillFrame.size, line, radius);
            }
            NSRect bubbleFrame = NSInsetRect(pillFrame, -ADBubbleMargin, -ADBubbleMargin);
            bool followsBubble = showsBubble && !changedLabel && ADBubbleWindow.isVisible;
            if (showsBubble) {
                if (followsBubble && (config->flags & ADAnnounceFirst) == 0 &&
                    NSEqualPoints(ADPaintedTip, NSMakePoint(last->x, mainHeight - last->y))) {
                    bubbleFrame = ADBubbleWindow.frame;
                } else {
                    bubbleFrame = ADBubbleRoute(bubbleFrame, frames, frameCount, mainHeight);
                }
            }
            [ADRipple setFrameOrigin:NSMakePoint(last->x - ADRippleSize * 0.5,
                                                 mainHeight - last->y - ADRippleSize * 0.5)];
            size_t movementFrameCount = frameCount;
            bool playsRipple = false;
            for (size_t index = 0; index < frameCount; index += 1) {
                if (frames[index].ripple > 0.0) {
                    movementFrameCount = index;
                    playsRipple = true;
                    break;
                }
            }
            bool highlighted = (config->flags & ADHighlightCue) == 0 || reduceMotion;
            bool announced = showsBubble &&
                             (config->flags & ADAnnounceFirst) != 0 && config->leadSeconds > 0.0;
            if (announced) {
                ADMoveCursor(&frames[0], mainHeight);
                NSRect startFrame = NSOffsetRect(bubbleFrame, frames[0].x - last->x,
                                                 last->y - frames[0].y);
                ADShowBubble(ADBubbleText, ADVisibleBubble(startFrame, &frames[0], mainHeight),
                             changedLabel && !reduceMotion);
                ADHold(app, config->leadSeconds);
                followsBubble = movementFrameCount > 1;
            }

            // A short glide can use the last displayed landing as its first
            // frame. Keep every intermediate pose, and always draw a fresh
            // start when waking, changing images or carrying a label.
            CFTimeInterval departure = CACurrentMediaTime();
            bool continuing = movementFrameCount >= 3 &&
                movementFrameCount - 1 <= ceil(config->shortGlideSeconds / config->frameSeconds) &&
                !showsBubble && !pointsOnArrival && !playsRipple && !reduceMotion &&
                (config->flags & ADArrowOnDeparture) != 0 && ADPaintedAt > 0 &&
                departure - ADPaintedAt >= config->frameSeconds &&
                (frames[0].x != last->x || frames[0].y != last->y) &&
                NSEqualPoints(ADPaintedTip, NSMakePoint(frames[0].x, mainHeight - frames[0].y));
            size_t first = continuing ? 1 : 0;
            for (size_t index = first; index < movementFrameCount; index += 1) {
                ADMoveCursor(&frames[index], mainHeight);
                if (pointsOnArrival && frames[index].x == last->x && frames[index].y == last->y) {
                    ADPointerImageSelect(ADCursorWindow, ADPointer, true);
                    pointsOnArrival = false;
                }
                if (followsBubble) {
                    NSRect along = NSOffsetRect(bubbleFrame, frames[index].x - last->x,
                                                last->y - frames[index].y);
                    [ADBubbleWindow setFrameOrigin:ADVisibleBubble(along, &frames[index], mainHeight).origin];
                }
                ADPump(app);
                if (index + 1 < movementFrameCount) {
                    double next = departure + (index + 1 - first) * config->frameSeconds;
                    double remaining = next - CACurrentMediaTime();
                    if (remaining > 0.0) [NSThread sleepForTimeInterval:remaining];
                }
            }
            if (playsRipple) {
                ADRipplePlay(ADRipple);
                if (!highlighted) {
                    ADHighlightTarget(config, mainHeight);
                    highlighted = true;
                }
            }
            if (!highlighted) {
                ADHighlightTarget(config, mainHeight);
            }

            if (showsBubble) {
                ADShowBubble(ADBubbleText, ADVisibleBubble(bubbleFrame, last, mainHeight),
                             changedLabel && !announced && !reduceMotion);
            } else {
                [ADBubbleWindow orderOut:nil];
            }
            if ((config->flags & ADArrowAfterEffect) != 0) {
                ADPointerImageRelease(ADCursorWindow, ADPointer, ADPointerReleaseSeconds);
            }
            return true;
        }
    } @catch (NSException *exception) {
        (void)exception;
        return false;
    }
}
