#import "cursor_overlay_chrome.h"

static CGPathRef ADBrassPath(CGPoint tip, double angle, double scale) {
    CGFloat half = 26.0 * M_PI / 180.0;
    CGFloat depth = 28.0 * cos(half), spread = 28.0 * sin(half);
    CGMutablePathRef path = CGPathCreateMutable();
    CGPathMoveToPoint(path, NULL, 0.5 * 28.0/22.0, 0);
    CGPathAddLineToPoint(path, NULL, depth, spread);
    CGPathAddLineToPoint(path, NULL, depth * 0.78, 0);
    CGPathAddLineToPoint(path, NULL, depth, -spread);
    CGPathCloseSubpath(path);
    CGAffineTransform t = CGAffineTransformMakeTranslation(tip.x, tip.y);
    t = CGAffineTransformRotate(t, angle * M_PI / 180.0);
    t = CGAffineTransformScale(t, scale, scale);
    CGPathRef transformed = CGPathCreateCopyByTransformingPath(path, &t);
    CGPathRelease(path);
    return transformed;
}

static void ADBrassDraw(CGContextRef ctx, CGPoint tip, double angle, double scale, double backing) {
    CGColorSpaceRef space = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
    CGPathRef dart = ADBrassPath(tip, angle, scale);
    CGRect box = CGPathGetBoundingBox(dart);
    CGPoint centre = CGPointMake(CGRectGetMidX(box), CGRectGetMidY(box));
    CGContextSaveGState(ctx);
    CGContextSetShadowWithColor(ctx, CGSizeMake(0, -1.0*scale), 2.0*scale,
                                [NSColor colorWithSRGBRed:0 green:0 blue:0 alpha:153.0/255].CGColor);
    CGContextAddPath(ctx, dart);
    CGContextSetRGBFillColor(ctx, 0, 0, 0, 0.60);
    CGContextFillPath(ctx);
    CGContextRestoreGState(ctx);
    CGFloat halo[] = {1,170.0/255,60.0/255,.55, 1,170.0/255,60.0/255,.55,
        1,170.0/255,60.0/255,.36, 1,170.0/255,60.0/255,.23,
        1,170.0/255,60.0/255,.14, 1,170.0/255,60.0/255,.08,
        1,170.0/255,60.0/255,.03, 1,170.0/255,60.0/255,0};
    CGFloat radii[] = {0,10.0/33,14.0/33,18.0/33,22.0/33,26.0/33,31.0/33,1};
    CGGradientRef glow = CGGradientCreateWithColorComponents(space, halo, radii, 8);
    CGContextDrawRadialGradient(ctx, glow, centre, 0, centre, 42*scale, 0);
    CGGradientRelease(glow);
    CGContextAddPath(ctx, dart);
    CGContextSetRGBStrokeColor(ctx,0,0,0,1);
    CGContextSetLineJoin(ctx,kCGLineJoinRound);
    CGContextSetLineWidth(ctx,MAX(1.0/backing,1.0*scale)*2);
    CGContextStrokePath(ctx);
    CGContextSaveGState(ctx);
    CGContextAddPath(ctx,dart);
    CGContextClip(ctx);
    CGFloat colors[] = {242.0/255,158.0/255,51.0/255,1, 1,181.0/255,71.0/255,1,
        1,213.0/255,138.0/255,1, 1,231.0/255,184.0/255,1,
        1,213.0/255,138.0/255,1, 1,181.0/255,71.0/255,1, 242.0/255,158.0/255,51.0/255,1};
    CGFloat stops[] = {0,.26,.42,.48,.54,.70,1};
    CGGradientRef fill = CGGradientCreateWithColorComponents(space,colors,stops,7);
    CGFloat dx=cos(105*M_PI/180)*14*scale, dy=sin(105*M_PI/180)*14*scale;
    CGContextDrawLinearGradient(ctx,fill,CGPointMake(tip.x-dx,tip.y-dy),CGPointMake(tip.x+dx,tip.y+dy),
                                kCGGradientDrawsBeforeStartLocation|kCGGradientDrawsAfterEndLocation);
    CGGradientRelease(fill);
    CGFloat shade[] = {160.0/255,85.0/255,10.0/255,.25, 160.0/255,85.0/255,10.0/255,0};
    CGGradientRef lower = CGGradientCreateWithColorComponents(space,shade,NULL,2);
    CGContextDrawLinearGradient(ctx,lower,CGPointMake(tip.x,tip.y-14*scale),CGPointMake(tip.x,tip.y+14*scale),0);
    CGGradientRelease(lower);
    CGContextSetLineWidth(ctx,.6*28.0/22.0*scale);
    CGContextAddPath(ctx,dart);
    CGContextReplacePathWithStrokedPath(ctx);
    CGContextClip(ctx);
    CGFloat light[] = {1,246.0/255,225.0/255,0, 1,246.0/255,225.0/255,.75};
    CGGradientRef upper=CGGradientCreateWithColorComponents(space,light,NULL,2);
    CGContextSetLineWidth(ctx,.3*28.0/22.0*scale);
    CGContextDrawLinearGradient(ctx,upper,CGPointMake(tip.x,tip.y),CGPointMake(tip.x,tip.y+14*scale),0);
    CGGradientRelease(upper);
    CGContextRestoreGState(ctx);
    CGPathRelease(dart);
    CGColorSpaceRelease(space);
}

bool agent_desktop_brass_bitmap(uint8_t *pixels, size_t side, double angle) {
    if (!pixels || side<96) return false;
    CGColorSpaceRef space=CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
    CGContextRef ctx=CGBitmapContextCreate(pixels,side,side,8,side*4,space,
                                           kCGImageAlphaPremultipliedLast|kCGBitmapByteOrder32Big);
    CGColorSpaceRelease(space);
    if (!ctx) return false;
    ADBrassDraw(ctx,CGPointMake(side/2.0,side/2.0),angle,1,1);
    CGContextRelease(ctx);
    return true;
}

static CGImageRef ADBrassImage(double angle, double backing) {
    size_t side=(size_t)(128*backing);
    CGColorSpaceRef space=CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
    CGContextRef ctx=CGBitmapContextCreate(NULL,side,side,8,side*4,space,
                                           kCGImageAlphaPremultipliedLast|kCGBitmapByteOrder32Big);
    CGColorSpaceRelease(space);
    if (!ctx) return NULL;
    CGContextScaleCTM(ctx,backing,backing);
    ADBrassDraw(ctx,CGPointMake(64,64),angle,1,backing);
    CGImageRef image=CGBitmapContextCreateImage(ctx);
    CGContextRelease(ctx);
    return image;
}
