#import "cursor_overlay_chrome.h"

#import "cursor_overlay_brass_draw.m"

static const double ADCodexRestAngle = -45.0;  // degrees: tip up and to the left
static const double ADCodexSettleSeconds = 0.09;
static const double ADCodexTurnFollow = 0.38;   // per-frame share of the heading gap
static const double ADCodexRestFollow = 0.20;
static const CGFloat ADCodexMinStep = 0.6;
static const CGFloat ADCodexJump = 420.0;

static __strong CALayer *ADCodexRoot = nil;    // positioned on the tip, rotates
static __strong CALayer *ADCodexBody = nil;    // arrow + glow, pressed on click

static double ADCodexAngle = -45.0;
static NSPoint ADCodexLast = {0.0, 0.0};
static bool ADCodexHasLast = false;
static CFTimeInterval ADCodexLastMove = 0.0;

static void ADCodexFreeze(CALayer *layer) {
    layer.actions = @{
        @"transform" : NSNull.null,
        @"opacity" : NSNull.null,
        @"position" : NSNull.null,
        @"bounds" : NSNull.null,
        @"frame" : NSNull.null,
        @"hidden" : NSNull.null,
        @"path" : NSNull.null,
        @"contentsScale" : NSNull.null,
    };
}

bool ADCodexActive(void) {
    return ADStyle()->look == ADLookCodex;
}

static CGFloat ADCodexBacking(void) {
    CGFloat backing = NSScreen.mainScreen.backingScaleFactor;
    for (NSScreen *screen in NSScreen.screens) {
        backing = MAX(backing, screen.backingScaleFactor);
    }
    return MAX(backing, 1.0);
}

static void ADCodexSetScale(CALayer *layer, CGFloat scale) {
    layer.contentsScale = scale;
    for (CALayer *child in layer.sublayers) {
        ADCodexSetScale(child, scale);
    }
}

static void ADCodexApplyAngle(void) {
    double backing = ADCodexBacking();
    CGImageRef image = ADBrassImage(ADCodexAngle, backing);
    ADCodexBody.contents = (__bridge id)image;
    ADCodexBody.contentsScale = backing;
    if (image) CGImageRelease(image);
}

CALayer *ADCodexLayer(CGPoint tip) {
    CALayer *root = [CALayer layer];
    root.bounds = CGRectZero;
    root.anchorPoint = CGPointZero;
    root.position = tip;
    ADCodexFreeze(root);
    CALayer *body = [CALayer layer];
    body.frame = CGRectMake(-64,-64,128,128);
    ADCodexFreeze(body);
    [root addSublayer:body];
    ADCodexRoot=root;
    ADCodexBody=body;
    ADCodexAngle=ADCodexRestAngle;
    ADCodexApplyAngle();
    return root;
}

/// Shows the codex pointer or hands back to the other looks' layers.
void ADCodexApply(CALayer *codex, NSArray<CALayer *> *otherLayers) {
    bool active = ADCodexActive();
    if (active) {
        for (CALayer *layer in otherLayers) {
            layer.hidden = YES;
        }
        ADCodexSetScale(codex, ADCodexBacking() * MAX(ADStyle()->size, 1.0) * 2.0);
    }
    codex.hidden = !active;
}

static double ADCodexWrap(double degrees) {
    while (degrees > 180.0) degrees -= 360.0;
    while (degrees < -180.0) degrees += 360.0;
    return degrees;
}

static void ADCodexTurn(double target, double follow) {
    double gap = ADCodexWrap(target - ADCodexAngle);
    if (fabs(gap) < 0.05) {
        ADCodexAngle = target;
    } else {
        ADCodexAngle = ADCodexWrap(ADCodexAngle + gap * follow);
    }
    [CATransaction begin];
    [CATransaction setDisableActions:YES];
    ADCodexApplyAngle();
    [CATransaction commit];
}

/// Turns the arrow toward its travel direction. `point` is the hotspot in
/// AppKit screen points (y up).
void ADCodexMove(NSPoint point) {
    if (!ADCodexActive() || ADCodexRoot == nil) {
        return;
    }
    CFTimeInterval now = CACurrentMediaTime();
    if (!ADCodexHasLast) {
        ADCodexLast = point;
        ADCodexHasLast = true;
        ADCodexLastMove = now;
        return;
    }
    CGFloat dx = point.x - ADCodexLast.x;
    CGFloat dy = point.y - ADCodexLast.y;
    CGFloat step = hypot(dx, dy);
    if (step > ADCodexJump) {
        ADCodexLast = point;
        ADCodexLastMove = 0.0;
        return;
    }
    if (step < ADCodexMinStep) {
        return;
    }
    // Heading of travel; the arrow points along -x, so add 180 degrees.
    double heading = atan2(dy, dx) * 180.0 / M_PI;
    ADCodexTurn(ADCodexWrap(heading + 180.0), ADCodexTurnFollow);
    ADCodexLast = point;
    ADCodexLastMove = now;
}

/// Idle tick: once the arrow has stopped, ease it back to the up-left pose.
void ADCodexTick(void) {
    if (!ADCodexActive() || ADCodexRoot == nil) {
        return;
    }
    if (CACurrentMediaTime() - ADCodexLastMove < ADCodexSettleSeconds) {
        return;
    }
    if (fabs(ADCodexWrap(ADCodexRestAngle - ADCodexAngle)) < 0.05) {
        return;
    }
    ADCodexTurn(ADCodexRestAngle, ADCodexRestFollow);
}

/// Forgets the last position (on hide/stop) and snaps back to rest.
void ADCodexReset(void) {
    ADCodexHasLast = false;
    ADCodexLastMove = 0.0;
    if (ADCodexRoot != nil) {
        ADCodexAngle = ADCodexRestAngle;
        [CATransaction begin];
        [CATransaction setDisableActions:YES];
        ADCodexApplyAngle();
        [CATransaction commit];
    }
}

void ADCodexPulse(NSWindow *window) {
    (void)window;
}
